//! Workshop (creators): local project list merged with the server's view, pack building and publishing.
use super::api::ApiRequest;
use super::dto::{BuiltPack, FolderScan, PublishRequest, WorkshopProject, WorkshopStatus, WorkshopVersion};
use super::paths::{existing_dir, existing_file, write_atomic};
use super::{Backend, Res, require_ident};
use crate::error::{invalid, not_found};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

const MAX_SCAN_FILES: usize = 20_000;
const MAX_SCAN_DEPTH: usize = 16;
const MAX_UPLOAD: u64 = 100 * 1024 * 1024;
const PROJECTS_KEY: &str = "workshop.projects";
const REMOTE_CACHE_KEY: &str = "cache.workshop";

#[derive(Serialize, Deserialize, Clone)]
struct Local {
    ident: String,
    title: String,
    folder: Option<String>,
}

fn status_of(s: &str) -> (WorkshopStatus, Option<&'static str>) {
    match s {
        "in_review" => (WorkshopStatus::InReview, None),
        "published" => (WorkshopStatus::Published, None),
        "changes_requested" => (WorkshopStatus::ChangesRequested, None),
        "rejected" => (WorkshopStatus::Rejected, None),
        // The UI has no "yanked" state; it is the closest honest one.
        "yanked" => (WorkshopStatus::Rejected, Some("Withdrawn by you.")),
        _ => (WorkshopStatus::Processing, None),
    }
}

fn parse_remote(v: &Value) -> Vec<WorkshopProject> {
    let items = v.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    items
        .iter()
        .filter_map(|p| {
            let ident = p.get("ident")?.as_str()?.to_owned();
            let versions = p
                .get("versions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| {
                    let (status, forced_note) = status_of(v.get("status")?.as_str()?);
                    let note = forced_note.map(str::to_owned).or_else(|| v.get("statusMessage").and_then(Value::as_str).map(str::to_owned));
                    let at = v.get("createdAt").or_else(|| v.get("publishedAt")).and_then(Value::as_str).unwrap_or_default().to_owned();
                    Some(WorkshopVersion { rev: v.get("rev")?.as_str()?.to_owned(), channel: v.get("channel")?.as_str()?.to_owned(), status, note, at })
                })
                .collect();
            Some(WorkshopProject { id: ident.clone(), title: p.get("title").and_then(Value::as_str).unwrap_or(&ident).to_owned(), ident, folder: None, versions })
        })
        .collect()
}

fn in_flight(projects: &[WorkshopProject]) -> bool {
    projects.iter().flat_map(|p| &p.versions).any(|v| matches!(v.status, WorkshopStatus::Uploading | WorkshopStatus::Processing | WorkshopStatus::InReview))
}

fn walk(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<String>) -> Res<()> {
    if depth > MAX_SCAN_DEPTH {
        return Err(invalid("The folder is nested too deeply."));
    }
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().into_string().map_err(|_| invalid("A file name is not valid text."))?;
        let rel = format!("{prefix}{name}");
        let ty = e.file_type()?;
        if ty.is_symlink() {
            return Err(invalid(format!("{rel} is a link; packs cannot contain links.")));
        }
        if ty.is_dir() {
            walk(&e.path(), &format!("{rel}/"), depth + 1, out)?;
        } else {
            if out.len() >= MAX_SCAN_FILES {
                return Err(invalid("The folder has too many files for one pack."));
            }
            out.push(rel);
        }
    }
    Ok(())
}

impl Backend {
    fn local_projects(&self) -> Vec<Local> {
        self.kv_json(PROJECTS_KEY).unwrap_or_default()
    }

    /// Server view when reachable (and remembered for offline), merged with projects only known locally.
    pub fn workshop_projects(&self) -> Res<Vec<WorkshopProject>> {
        let local = self.local_projects();
        let mut remote = Vec::new();
        if let Some(token) = self.token() {
            let fetched = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), "creator/projects").ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
            match fetched {
                Some(v) => {
                    remote = parse_remote(&v);
                    self.set_kv(REMOTE_CACHE_KEY, &v.to_string())?;
                }
                None => remote = self.kv_json::<Value>(REMOTE_CACHE_KEY).map(|v| parse_remote(&v)).unwrap_or_default(),
            }
        }
        let mut out: Vec<WorkshopProject> = local
            .iter()
            .map(|l| {
                let versions = remote.iter().find(|r| r.ident == l.ident).map(|r| r.versions.clone()).unwrap_or_default();
                WorkshopProject { id: l.ident.clone(), ident: l.ident.clone(), title: l.title.clone(), folder: l.folder.clone(), versions }
            })
            .collect();
        out.extend(remote.into_iter().filter(|r| !local.iter().any(|l| l.ident == r.ident)));
        Ok(out)
    }

    /// Called by the background ticker: refreshes the UI while a version is still moving through review.
    pub(crate) fn poll_workshop(&self) {
        if self.token().is_none() {
            return;
        }
        let pending = self.kv_json::<Value>(REMOTE_CACHE_KEY).map(|v| in_flight(&parse_remote(&v))).unwrap_or(false);
        if pending && let Ok(p) = self.workshop_projects() {
            self.emit("workshop", &p);
        }
    }

    pub fn workshop_create_project(&self, title: &str, ident: &str) -> Res<WorkshopProject> {
        let (token, handle) = self.require_member()?;
        require_ident(ident)?;
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 60 {
            return Err(invalid("Give the project a title (up to 60 characters)."));
        }
        let (owner, slug) = ident.split_once('/').ok_or_else(|| invalid("The id must be owner/name."))?;
        if owner != handle {
            return Err(invalid(format!("Project ids start with your handle: {handle}/...")));
        }
        // The server refills title, blurb and class from the first uploaded pack; these only satisfy its form.
        let body = json!({ "slug": slug, "title": title, "blurb": title, "class": "asset" });
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), "creator/projects")?;
        let mut all = self.local_projects();
        all.push(Local { ident: ident.to_owned(), title: title.to_owned(), folder: None });
        self.set_kv_json(PROJECTS_KEY, &all)?;
        let p = WorkshopProject { id: ident.to_owned(), ident: ident.to_owned(), title: title.to_owned(), folder: None, versions: vec![] };
        self.emit("workshop", &self.workshop_projects()?);
        Ok(p)
    }

    pub fn workshop_scan_folder(&self, raw: &str) -> Res<FolderScan> {
        let folder = existing_dir(raw)?;
        let mut files = Vec::new();
        walk(&folder, "", 0, &mut files)?;
        files.sort();
        let existing = std::fs::read(folder.join("pack.json")).ok().filter(|b| b.len() < 1024 * 1024).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or("my-mod").to_lowercase();
        let build = self.active_install().ok().and_then(|i| i.dto.build);
        let draft = existing.unwrap_or_else(|| {
            json!({
                "ident": "", "title": name, "rev": "0.1.0", "blurb": "", "credits": [], "licence": "", "class": "asset",
                "topics": [], "target": { "game": "gta6", "builds": build.into_iter().collect::<Vec<_>>() }, "place": [], "entry": []
            })
        });
        Ok(FolderScan { folder: folder.display().to_string(), files, draft })
    }

    /// Validates the manifest with the same rules the server applies, writes it into the folder as
    /// `pack.json`, and builds a reproducible `.hzpack` in the app's builds folder.
    pub fn workshop_build_pack(&self, raw: &str, manifest: &Value) -> Res<BuiltPack> {
        let folder = existing_dir(raw)?;
        let m = hz_pack::validate(manifest).map_err(|issues| {
            let first = issues.first().map(|i| i.message.clone()).unwrap_or_default();
            invalid(format!("pack.json has {} problem(s). First: {first}", issues.len()))
        })?;
        let text = serde_json::to_vec_pretty(manifest).map_err(|e| invalid(e.to_string()))?;
        write_atomic(&folder.join("pack.json"), &text)?;
        let bytes = hz_pack::build_pack(&folder)?;
        let slug = m.ident.rsplit('/').next().unwrap_or("pack");
        let out = self.dirs.builds.join(format!("{slug}-{}.hzpack", m.rev));
        write_atomic(&out, &bytes)?;
        let mut files = Vec::new();
        walk(&folder, "", 0, &mut files)?;
        Ok(BuiltPack { path: out.display().to_string(), size: bytes.len() as u64, sha256: hz_pack::hash::sha256_hex(&bytes), file_count: files.len() })
    }

    pub fn workshop_publish(&self, req: &PublishRequest) -> Res<WorkshopProject> {
        let (token, _) = self.require_member()?;
        let project = self.workshop_projects()?.into_iter().find(|p| p.id == req.project_id).ok_or_else(|| not_found("No such project."))?;
        if !["release", "beta", "alpha"].contains(&req.channel.as_str()) {
            return Err(invalid("Choose release, beta or alpha."));
        }
        if req.changelog.chars().count() > 2000 {
            return Err(invalid("The changelog is too long (2000 characters at most)."));
        }
        let path = existing_file(&req.pack_path, "hzpack")?;
        if std::fs::metadata(&path)?.len() > MAX_UPLOAD {
            return Err(invalid("The pack is larger than the 100 MiB upload limit."));
        }
        let manifest = super::transfers::read_pack_manifest(&path)?;
        if manifest.ident != project.ident {
            return Err(invalid(format!("This pack is {}, not {}.", manifest.ident, project.ident)));
        }
        let slug = project.ident.rsplit('/').next().unwrap_or_default();
        let query = url::form_urlencoded::Serializer::new(String::new()).append_pair("channel", &req.channel).append_pair("changelog", &req.changelog).finish();
        let body = std::fs::read(&path)?;
        self.gateway(ApiRequest::bytes(String::new(), body).with_token(Some(token)), &format!("creator/projects/{slug}/versions?{query}"))?;
        let all = self.workshop_projects()?;
        self.emit("workshop", &all);
        all.into_iter().find(|p| p.id == project.id).ok_or_else(|| not_found("The project disappeared after publishing."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_map_to_the_ui_set() {
        assert_eq!(status_of("in_review").0, WorkshopStatus::InReview);
        assert_eq!(status_of("yanked").1, Some("Withdrawn by you."));
        assert_eq!(status_of("whatever").0, WorkshopStatus::Processing);
    }

    #[test]
    fn remote_projects_parse_and_flag_pending_review() {
        let v = json!({"items":[{"ident":"a/b","title":"B","versions":[{"rev":"1.0.0","channel":"release","status":"in_review","createdAt":"2026-01-01T00:00:00Z"}]}]});
        let p = parse_remote(&v);
        assert_eq!(p[0].versions[0].status, WorkshopStatus::InReview);
        assert!(in_flight(&p));
    }
}
