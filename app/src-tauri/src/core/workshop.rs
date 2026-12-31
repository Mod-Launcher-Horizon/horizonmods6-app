//! Workshop (creators): local project list merged with the server's view, pack building and publishing.
use super::api::ApiRequest;
use super::dto::{BuiltPack, Deletion, FolderScan, ImageFile, PublishRequest, PushedCommit, RepoRef, WorkshopProject, WorkshopStatus, WorkshopVersion};
use super::paths::{existing_dir, existing_file, write_atomic};
use super::{Backend, Res, require_ident};
use crate::error::{invalid, not_found};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_SCAN_FILES: usize = 20_000;
const MAX_SCAN_DEPTH: usize = 16;
const MAX_UPLOAD: u64 = 75 * 1024 * 1024;

/// A pack for the platform may weigh 75 MiB at most (the server reads it whole to check it). Said when it is built, not at the end.
pub(crate) fn check_pack_size(bytes: u64) -> Res<()> {
    if bytes > MAX_UPLOAD {
        return Err(invalid(format!("This pack is {} MiB. A mod for the platform may weigh 75 MiB at most: leave out what players do not need, or compress the textures.", bytes.div_ceil(1024 * 1024))));
    }
    Ok(())
}
const MAX_IMPORT: u64 = 500 * 1024 * 1024;
const CLONE_TIMEOUT: Duration = Duration::from_secs(180);
const PROJECTS_KEY: &str = "workshop.projects";
const REMOTE_CACHE_KEY: &str = "cache.workshop";

#[derive(Serialize, Deserialize, Clone)]
struct Local {
    ident: String,
    title: String,
    folder: Option<String>,
    /// The server knows this project, because a version of it was sent to review. Until then it exists only on this computer: the server
    /// keeps projects that were sent to review, published, or deleted less than 30 days ago. Entries from older versions were all on the server.
    #[serde(default = "yes")]
    sent: bool,
    /// What the creator chose before the first version was sent; it goes along with it.
    #[serde(default)]
    adult: bool,
    #[serde(default)]
    description: String,
}

fn yes() -> bool {
    true
}

/// Packs made from a folder and uploaded to the server (not read from a repository) are switched off until the server has storage for them.
const FOLDER_UPLOAD: bool = false;

fn status_of(s: &str) -> WorkshopStatus {
    match s {
        "in_review" => WorkshopStatus::InReview,
        "published" => WorkshopStatus::Published,
        "changes_requested" => WorkshopStatus::ChangesRequested,
        "rejected" => WorkshopStatus::Rejected,
        "yanked" => WorkshopStatus::Withdrawn,
        _ => WorkshopStatus::Processing,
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
                    let status = status_of(v.get("status")?.as_str()?);
                    let note = v.get("statusMessage").and_then(Value::as_str).filter(|m| !m.trim().is_empty()).map(str::to_owned);
                    let at = v.get("createdAt").or_else(|| v.get("publishedAt")).and_then(Value::as_str).unwrap_or_default().to_owned();
                    Some(WorkshopVersion {
                        rev: v.get("rev")?.as_str()?.to_owned(),
                        channel: v.get("channel")?.as_str()?.to_owned(),
                        status,
                        note,
                        at,
                        size: v.get("size").and_then(Value::as_u64).unwrap_or(0),
                        downloads: v.get("downloads").and_then(Value::as_u64).unwrap_or(0),
                        checks: v.get("checks").and_then(Value::as_str).filter(|c| ["queued", "running", "passed", "failed", "error"].contains(c)).unwrap_or("none").to_owned(),
                        revoked: v.get("revoked").and_then(Value::as_bool).unwrap_or(false),
                        // only a server that reviews changes says whether one waits; an older one has no way to change it
                        changelog: v.get("pendingChangelog").and_then(|_| v.get("changelog")).and_then(Value::as_str).map(str::to_owned),
                        pending_changelog: text(v, "pendingChangelog"),
                        changelog_rejected: text(v, "changelogRejected"),
                        builds: v.get("builds").and_then(Value::as_array).map(|b| b.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
                        also_builds: v.get("alsoBuilds").and_then(Value::as_array).map(|b| b.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
                    })
                })
                .collect();
            Some(WorkshopProject { id: ident.clone(), title: p.get("title").and_then(Value::as_str).unwrap_or(&ident).to_owned(), ident, folder: None, versions, adult: p.get("nsfw").and_then(Value::as_bool).unwrap_or(false), description: p.get("description").and_then(Value::as_str).map(str::to_owned), pending_description: text(p, "pendingDescription"), description_rejected: text(p, "descriptionRejected"), hidden: p.get("hidden").and_then(Value::as_bool).unwrap_or(false), comments_off: p.get("commentsOff").and_then(Value::as_bool).unwrap_or(false), new_comments: p.get("newComments").and_then(Value::as_u64).unwrap_or(0), open_bugs: p.get("openBugs").and_then(Value::as_u64).unwrap_or(0), released: published_once(p), deletion: deletion_of(p) })
        })
        .collect()
}

/// A non-empty string field of a server object.
fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// Only when the server sends "deletion" at all: an older one deletes a published mod at once, and the app must not promise a review.
fn published_once(p: &Value) -> bool {
    if p.get("deletion").is_none() {
        return false;
    }
    let at = |v: &Value| v.get("publishedAt").and_then(Value::as_str).is_some_and(|t| !t.is_empty());
    p.get("versions").and_then(Value::as_array).is_some_and(|all| all.iter().any(at))
}

fn deletion_of(p: &Value) -> Option<Deletion> {
    let d = p.get("deletion")?;
    let text = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    Some(Deletion { status: text("status"), at: text("at"), message: text("message") }).filter(|d| d.status == "requested" || d.status == "rejected")
}

fn in_flight(projects: &[WorkshopProject]) -> bool {
    projects.iter().any(|p| p.deletion.as_ref().is_some_and(|d| d.status == "requested")) || projects.iter().flat_map(|p| &p.versions).any(|v| matches!(v.status, WorkshopStatus::Uploading | WorkshopStatus::Processing | WorkshopStatus::InReview))
}

/// Every problem of a pack.json, each with the field it is about ("place[0].dest"), as one message.
pub(crate) fn describe_issues(issues: &[hz_pack::PackIssue]) -> String {
    let field = |p: &str| {
        let mut out = String::new();
        for part in p.split('.').filter(|s| !s.is_empty()) {
            if part.chars().all(|c| c.is_ascii_digit()) {
                out.push_str(&format!("[{part}]"));
            } else {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(part);
            }
        }
        out
    };
    let list: Vec<String> = issues.iter().map(|i| if i.path.is_empty() { i.message.clone() } else { format!("{}: {}", field(&i.path), i.message) }).collect();
    match list.len() {
        0 => "pack.json has a problem.".to_owned(),
        1 => format!("pack.json has a problem. {}", list[0]),
        n => format!("pack.json has {n} problems. {}", list.join("; ")),
    }
}

/// A private key by its name (ssh's id_rsa and friends) or by its contents (PEM "PRIVATE KEY" blocks, PuTTY keys).
fn is_private_key(folder: &Path, rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel).to_ascii_lowercase();
    if matches!(name.as_str(), "id_rsa" | "id_dsa" | "id_ecdsa" | "id_ed25519" | "id_ecdsa_sk" | "id_ed25519_sk") {
        return true;
    }
    let path = folder.join(rel);
    let Ok(meta) = std::fs::metadata(&path) else { return false };
    if meta.len() > 64 * 1024 {
        return false; // keys are small; a large asset is not read here
    }
    let Ok(bytes) = std::fs::read(&path) else { return false };
    let text = String::from_utf8_lossy(&bytes);
    (text.contains("-----BEGIN") && text.contains("PRIVATE KEY-----")) || text.starts_with("PuTTY-User-Key-File-")
}

/// The files below `dir`, and apart from them the links, which a pack cannot contain.
fn walk(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<String>, links: &mut Vec<String>) -> Res<()> {
    if depth > MAX_SCAN_DEPTH {
        return Err(invalid("The folder is nested too deeply."));
    }
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().into_string().map_err(|_| invalid("A file name is not valid text."))?;
        let rel = format!("{prefix}{name}");
        let ty = e.file_type()?;
        if (ty.is_dir() && matches!(name.as_str(), ".git" | "node_modules")) || (ty.is_file() && name.to_ascii_lowercase().ends_with(".hzpack")) {
            continue; // not part of a pack, see hz_pack::build
        }
        if ty.is_symlink() {
            links.push(rel);
            continue;
        }
        if ty.is_dir() {
            walk(&e.path(), &format!("{rel}/"), depth + 1, out, links)?;
        } else {
            if out.len() >= MAX_SCAN_FILES {
                return Err(invalid("The folder has too many files for one pack."));
            }
            out.push(rel);
        }
    }
    Ok(())
}

/// The forges besides Radicle whose repositories can be proven and published from: (kind, host).
const FORGES: [(&str, &str); 3] = [("github", "github.com"), ("gitlab", "gitlab.com"), ("codeberg", "codeberg.org")];

/// The repository path in a forge address: https, `git@host:`, `ssh://git@host/` or a bare `host/...`, with or without `.git`.
/// GitHub and Codeberg take `owner/repo`; GitLab also takes nested groups (`group/sub/project`). Every part is checked, so nothing
/// can be read as a git option, and GitLab's own pages (`/-/tree/...`) are refused.
fn forge_path(raw: &str) -> Option<(&'static str, String)> {
    let u = raw.trim().trim_end_matches('/');
    let (kind, rest) = FORGES.iter().find_map(|&(kind, host)| {
        [format!("https://{host}/"), format!("git@{host}:"), format!("ssh://git@{host}/"), format!("{host}/")]
            .iter()
            .find_map(|pre| u.strip_prefix(pre.as_str()))
            .map(|rest| (kind, rest))
    })?;
    let path = rest.strip_suffix(".git").unwrap_or(rest);
    forge_path_ok(kind, path).then(|| (kind, path.to_owned()))
}

fn forge_path_ok(kind: &str, path: &str) -> bool {
    let name_ok = |p: &str, max: usize| (1..=max).contains(&p.len()) && !p.starts_with(['-', '.']) && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    let parts: Vec<&str> = path.split('/').collect();
    match kind {
        // GitHub owners have no "_" or "." and at most 39 characters.
        "github" => matches!(parts[..], [owner, repo] if name_ok(owner, 39) && !owner.contains(['_', '.']) && name_ok(repo, 100)),
        "codeberg" => matches!(parts[..], [owner, repo] if name_ok(owner, 40) && name_ok(repo, 100)),
        // A project in up to 20 levels of groups.
        "gitlab" => (2..=21).contains(&parts.len()) && parts.iter().all(|p| name_ok(p, 255)),
        _ => false,
    }
}

/// The repository a git remote address points to, on a forge or on Radicle: (kind, name). The name is what the server
/// stores for a proven repository: `owner/repo`, a GitLab project path, or the `rad:` id.
pub(super) fn remote_ref(url: &str) -> Option<(&'static str, String)> {
    let u = url.trim();
    if let Some(r) = u.strip_prefix("rad://").or_else(|| u.strip_prefix("rad:")) {
        let rid = format!("rad:{}", r.split('/').next()?);
        return parse_repo(&rid).ok().map(|_| ("radicle", rid));
    }
    // Only full addresses: a remote is never written as a bare owner/repo.
    if !u.contains("://") && !u.starts_with("git@") {
        return None;
    }
    forge_path(u)
}

/// The person's home folder, resolved like the folders the UI hands over, so the two compare.
fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).and_then(|h| h.canonicalize().ok())
}

/// The repository `folder` is in: the nearest folder at or above it with a `.git`, at most 16 levels up and never the home folder
/// or above it (a `.git` there, like versioned dotfiles, is not the creator's mod).
fn repo_root(folder: &Path, home: Option<&Path>) -> Option<PathBuf> {
    folder.ancestors().take(16).take_while(|d| home.is_none_or(|h| !h.starts_with(d))).find(|d| d.join(".git").exists()).map(Path::to_path_buf)
}

/// Looks for a .git folder at or above `folder` and reads its remotes (no git needed). A GitHub, GitLab, Codeberg or Radicle remote makes the folder part of that repository.
fn detect_repo(folder: &Path) -> Option<(RepoRef, PathBuf)> {
    let root = repo_root(folder, home_dir().as_deref()).filter(|r| r.join(".git").is_dir())?;
    let config = std::fs::read_to_string(root.join(".git").join("config")).ok()?;
    let mut remotes: Vec<(String, String)> = Vec::new();
    let mut section = String::new();
    for line in config.lines().map(str::trim) {
        if let Some(h) = line.strip_prefix('[') {
            section = h.trim_end_matches(']').to_owned();
        } else if let (Some(name), Some(url)) = (section.strip_prefix("remote \""), line.strip_prefix("url")) {
            remotes.push((name.trim_end_matches('"').to_owned(), url.trim_start().trim_start_matches('=').trim().to_owned()));
        }
    }
    remotes.sort_by_key(|(n, _)| n != "origin"); // origin first, stable otherwise
    let (kind, name) = remotes.iter().find_map(|(_, u)| remote_ref(u))?;
    let rel = folder.strip_prefix(&root).ok()?;
    let prefix = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
    let prefix = if prefix.is_empty() { prefix } else { format!("{prefix}/") };
    Some((RepoRef { kind: kind.to_owned(), name, prefix }, root))
}

const MAX_IMAGE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_IMAGES_LISTED: usize = 60;

fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else {
        None
    }
}

fn is_image_name(rel: &str) -> bool {
    let l = rel.to_ascii_lowercase();
    (l.ends_with(".png") || l.ends_with(".jpg") || l.ends_with(".jpeg")) && !rel.split('/').any(|p| p.starts_with('.'))
}

/// Accepts a GitHub, GitLab or Codeberg address (`https://github.com/owner/repo(.git)`, `gitlab.com/group/project`,
/// `codeberg.org/owner/repo`, ...), a bare `owner/repo` (GitHub) or a Radicle id (`rad:z...` / `rad://z...`).
/// Returns the git remote and a folder name; both are built from checked parts, so nothing can be read as a git option.
pub(super) fn parse_repo(raw: &str) -> Res<(String, String)> {
    let s = raw.trim().trim_end_matches('/');
    if let Some(rid) = s.strip_prefix("rad://").or_else(|| s.strip_prefix("rad:")) {
        // Radicle ids are base58 (no 0, O, I, l) and start with z.
        let ok = (20..=60).contains(&rid.len()) && rid.starts_with('z') && rid.bytes().all(|b| b.is_ascii_alphanumeric() && !b"0OIl".contains(&b));
        if !ok {
            return Err(invalid("That is not a valid Radicle repository id. It starts with z."));
        }
        return Ok((format!("rad://{rid}"), format!("rad-{}", &rid[1..9])));
    }
    let found = forge_path(s).or_else(|| {
        // A bare owner/repo means GitHub, as before.
        let bare = s.strip_suffix(".git").unwrap_or(s);
        (!s.contains(':') && forge_path_ok("github", bare)).then(|| ("github", bare.to_owned()))
    });
    match found {
        Some((kind, path)) => {
            let host = FORGES.iter().find(|(k, _)| *k == kind).map(|(_, h)| *h).unwrap_or("github.com");
            let name = path.rsplit('/').next().unwrap_or(&path).to_lowercase();
            Ok((format!("https://{host}/{path}.git"), name))
        }
        None => Err(invalid("Use a repository address like github.com/you/your-mod, gitlab.com/you/your-mod or codeberg.org/you/your-mod, owner/repo for GitHub, or a Radicle id (rad:z...).")),
    }
}

fn clear_readonly(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(md) = e.metadata() else { continue };
        if md.is_dir() {
            clear_readonly(&e.path());
        } else {
            let mut perm = md.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            let _ = std::fs::set_permissions(e.path(), perm);
        }
    }
}

/// A version number goes into a URL path, so only the characters a version can have pass (1.2.0, 1.0.0-beta.1, 2.0.0+build).
pub(super) fn check_rev(rev: &str) -> Res<()> {
    if rev.is_empty() || rev.len() > 64 || !rev.bytes().all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b)) || rev.starts_with('.') {
        return Err(invalid("That version number is not valid."));
    }
    Ok(())
}

/// The reason for withdrawing or pulling a version: players and the team read it, so a few words are needed.
pub(super) fn withdraw_reason(reason: &str) -> Res<&str> {
    let r = reason.trim();
    if r.chars().count() < 3 || r.chars().count() > 500 {
        return Err(invalid("Say in a few words why (3 to 500 characters)."));
    }
    Ok(r)
}

/// Git marks its object files read-only, which makes a plain delete fail on Windows.
fn remove_tree(dir: &Path) -> Res<()> {
    if !dir.exists() || std::fs::remove_dir_all(dir).is_ok() {
        return Ok(());
    }
    clear_readonly(dir);
    // an antivirus scan or an indexer often holds a fresh clone for a moment: wait and try again before giving up
    let mut last = None;
    for _ in 0..6 {
        match std::fs::remove_dir_all(dir) {
            Ok(()) => return Ok(()),
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33 | 5)) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
            Err(e) => return Err(invalid(format!("Could not clear the old import folder: {}.", hz_kernel::io_message(&e)))),
        }
    }
    Err(invalid(format!("Could not clear the old import folder: {}.", last.map(|e| hz_kernel::io_message(&e)).unwrap_or_default())))
}

pub(crate) fn tree_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.metadata().map(|m| if m.is_dir() { tree_size(&e.path()) } else { m.len() }).unwrap_or(0)).sum()).unwrap_or(0)
}

/// Settings no repository may change when HorizonMods runs git, so nothing in a config file can start a program: a folder whose
/// `.git` is gone is never read as a bare repository (whose `config` would be the folder's own file), and hooks, fsmonitor and
/// signature checks (`gpg.program`) are off.
const GIT_SAFE: [&str; 8] = ["-c", "safe.bareRepository=explicit", "-c", "core.fsmonitor=false", "-c", "core.hooksPath=", "-c", "log.showSignature=false"];
/// A clone fetches no Git LFS files: the LFS filter is not run, and what LFS keeps stays a small pointer file.
const GIT_NO_LFS: [&str; 6] = ["-c", "filter.lfs.smudge=", "-c", "filter.lfs.process=", "-c", "filter.lfs.required=false"];

fn no_window(cmd: &mut Command) {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(cmd, 0x0800_0000); // no console window
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Whether nothing in this `.git` folder leads out of it. Its files may come from anyone, git opens the paths they name, and opening
/// a network path (`//server/share`) makes Windows sign in to that server. Includes are refused whatever they name.
fn stays_inside(git: &Path) -> bool {
    let linked = |dir: &Path| std::fs::read_dir(dir).is_ok_and(|rd| rd.flatten().any(|e| e.file_type().map_or(true, |t| t.is_symlink())));
    if !git.is_dir() || git.join("commondir").exists() || git.join("objects/info/alternates").exists() || ["", "objects", "refs"].iter().any(|d| linked(&git.join(d))) {
        return false;
    }
    ["config", "config.worktree"].iter().all(|name| match std::fs::read(git.join(name)) {
        Ok(bytes) => {
            // Not parsed: git's rules for quotes, comments and joined lines have too many corners to copy. Two slashes in a row anywhere
            // but in "https://" are refused, however written; a harmless file refused this way only costs the list of commits.
            let text = String::from_utf8_lossy(&bytes).to_lowercase().replace('"', "").replace("://", "");
            !["[include", "//", "/\\", "\\\\", "??"].iter().any(|bad| text.contains(bad))
        }
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    })
}

/// `git log` of a folder the person picked. Its `.git/config` may come from anyone, so nothing it names gets to run: no
/// signature check (`gpg.program`), no fetch of missing objects (`core.sshCommand`, remote helpers), and the settings above.
/// None when the folder is in no repository below the home folder (a `.git` there or above it is not the creator's mod).
fn git_log(folder: &Path, args: &[&str]) -> Option<Command> {
    let mut cmd = git_in(folder)?;
    cmd.args(["log", "--no-show-signature", "-n", "20", "--no-merges"]).args(args);
    Some(cmd)
}

/// Git in the repository of `folder`, with nothing its config could make it run.
fn git_in(folder: &Path) -> Option<Command> {
    let root = repo_root(folder, home_dir().as_deref()).filter(|r| stays_inside(&r.join(".git")))?;
    let mut cmd = Command::new("git");
    hz_locate::launch::without_appimage(&mut cmd);
    // exactly the repository just looked at: git does not search for one, nor move to a `core.worktree`
    cmd.env("GIT_DIR", ".git").env("GIT_WORK_TREE", ".");
    cmd.arg("-C").arg(root).args(["-c", "protocol.allow=never"]).args(GIT_SAFE);
    cmd.env("GIT_NO_LAZY_FETCH", "1").stdin(Stdio::null()).stderr(Stdio::null());
    no_window(&mut cmd);
    Some(cmd)
}

/// The only settings a repository's own config may have for the app to commit and push in it. A folder somebody else prepared
/// could carry others that run a program or send things elsewhere, so this is a list of what is known to be harmless.
fn plain_setting(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    matches!(
        k.as_str(),
        "core.repositoryformatversion" | "core.filemode" | "core.bare" | "core.logallrefupdates" | "core.ignorecase" | "core.precomposeunicode" | "core.symlinks"
            | "core.autocrlf" | "core.eol" | "core.safecrlf" | "core.longpaths" | "core.fscache" | "user.name" | "user.email" | "pull.rebase" | "pull.ff" | "fetch.prune"
    ) || (k.starts_with("remote.") && (k.ends_with(".url") || k.ends_with(".fetch")))
        || (k.starts_with("branch.") && (k.ends_with(".remote") || k.ends_with(".merge") || k.ends_with(".rebase") || k.ends_with(".vscode-merge-base")))
}

/// Somewhere over the network. A folder on this disk could be a repository with hooks of its own.
fn network_remote(url: &str) -> bool {
    ["https://", "ssh://", "rad://"].iter().any(|p| url.starts_with(p))
        // git@host:owner/name
        || url.split_once(':').is_some_and(|(host, _)| host.contains('@') && !host.contains('/'))
}

/// Commits the one file at `path` (if it changed) and pushes the current branch to its upstream, with the person's own git
/// identity and keys. Anything unusual is left to the person: nothing but this file may leave their disk.
pub(super) fn commit_and_push(root: &Path, path: &str, message: &str) -> Res<()> {
    const BY_HAND: &str = "Commit and push in your usual git tool, then publish.";
    let refuse = |why: String| invalid(format!("{why} {BY_HAND}"));
    let dot = root.join(".git");
    // a real folder of its own: not a pointer elsewhere, and nothing that makes git read another one or rewrite history's shape
    if !std::fs::symlink_metadata(&dot).is_ok_and(|m| m.is_dir()) || dot.join("commondir").exists() || dot.join("info/grafts").exists() {
        return Err(refuse("This is not an ordinary repository folder.".into()));
    }
    let git = |args: &[&str], ssh: bool| -> Res<std::process::Output> {
        let mut cmd = Command::new("git");
        hz_locate::launch::without_appimage(&mut cmd);
        cmd.arg("-C").arg(root).args(GIT_SAFE).args(["-c", "protocol.ext.allow=never", "-c", "push.recurseSubmodules=no", "-c", "submodule.recurse=false", "-c", "core.commitGraph=false"]).args(args);
        cmd.env("GIT_NO_REPLACE_OBJECTS", "1");
        // nobody can type at a hidden program: a missing password is an error, not a wait
        cmd.env("GIT_TERMINAL_PROMPT", "0").env("SSH_ASKPASS_REQUIRE", "never").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if ssh {
            cmd.env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes");
        }
        no_window(&mut cmd);
        cmd.output().map_err(|_| invalid("Git is not installed. Install Git (git-scm.com) and try again."))
    };
    let line = |args: &[&str]| -> Res<Option<String>> {
        let out = git(args, false)?;
        Ok(out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned()))
    };
    let said = |what: &str, o: &std::process::Output| {
        let text = String::from_utf8_lossy(&o.stderr);
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("hint:")).collect();
        let why = lines.iter().find(|l| l.starts_with("fatal:") || l.starts_with("error:") || l.starts_with('!')).or_else(|| lines.first()).copied().unwrap_or("");
        refuse(format!("Git could not {what}: {}.", why.chars().take(200).collect::<String>().trim_end_matches('.')))
    };

    // every scope that lives inside the folder: the config and, where turned on, the worktree's own
    let config = git(&["config", "--list", "--show-scope", "--name-only"], false)?;
    if !config.status.success() {
        return Err(said("read the repository's settings", &config));
    }
    let odd = String::from_utf8_lossy(&config.stdout).lines().filter_map(|l| l.split_once('\t')).find(|(scope, key)| matches!(*scope, "local" | "worktree") && !plain_setting(key)).map(|(_, key)| key.to_owned());
    if let Some(key) = odd {
        return Err(refuse(format!("This repository's own settings set {key}, so HorizonMods will not run git in it.")));
    }

    let Some(branch) = line(&["symbolic-ref", "--quiet", "--short", "HEAD"])? else { return Err(refuse("No branch is checked out here.".into())) };
    // one value each: git would push to every address listed, not only the one looked at
    let only = |key: String| -> Res<Option<String>> { Ok(line(&["config", "--get-all", &key])?.filter(|v| !v.is_empty() && !v.contains('\n'))) };
    let (Some(remote), Some(merge)) = (only(format!("branch.{branch}.remote"))?, only(format!("branch.{branch}.merge"))?) else { return Err(refuse(format!("The branch {branch} has no single place to be pushed to."))) };
    let Some(url) = only(format!("remote.{remote}.url"))? else { return Err(refuse(format!("The remote {remote} has no single address."))) };
    if !network_remote(&url) && !cfg!(test) {
        return Err(refuse("This branch pushes to a folder on this computer.".into()));
    }
    // the person's own choice of ssh program wins over ours
    let batch = std::env::var_os("GIT_SSH_COMMAND").is_none() && std::env::var_os("GIT_SSH").is_none() && line(&["config", "core.sshCommand"])?.is_none();
    // what the server really has, not what the folder says it had
    let listed = git(&["ls-remote", "--", &remote, &merge], batch)?;
    if !listed.status.success() {
        return Err(said("reach the server", &listed));
    }
    let text = String::from_utf8_lossy(&listed.stdout);
    let Some(tip) = text.lines().filter_map(|l| l.split_once('\t')).find(|(_, name)| *name == merge).map(|(sha, _)| sha.to_owned()).filter(|sha| is_commit_sha(sha)) else {
        return Err(refuse(format!("The branch {branch} is not on the server yet.")));
    };
    if !git(&["merge-base", "--is-ancestor", &tip, "HEAD"], false)?.status.success() {
        return Err(refuse(format!("The server's {branch} has commits you don't have. Pull first.")));
    }
    // earlier commits would go along with ours; only plain ones about this very file (a push that failed) may
    let merges = git(&["rev-list", "--merges", &format!("{tip}..HEAD")], false)?;
    let waiting = git(&["log", "--format=", "--name-only", "--no-renames", &format!("{tip}..HEAD")], false)?;
    if !merges.status.success() || !waiting.status.success() {
        return Err(said("compare the branch with the server", &waiting));
    }
    if !merges.stdout.is_empty() || String::from_utf8_lossy(&waiting.stdout).lines().any(|l| !l.trim().is_empty() && l.trim() != path) {
        return Err(refuse(format!("The branch {branch} has other commits that are not pushed yet, and they would go along.")));
    }

    let added = git(&["add", "--", path], false)?;
    if !added.status.success() {
        return Err(said("add the pack", &added));
    }
    // nothing staged for this file: it was committed before, and only the push may be left
    if !git(&["diff", "--cached", "--quiet", "--", path], false)?.status.success() {
        let done = git(&["commit", "--quiet", "--no-verify", "-m", message, "--", path], false)?;
        if !done.status.success() {
            return Err(said("commit", &done));
        }
    }
    let pushed = git(&["push", "--quiet", "--no-recurse-submodules", "--no-follow-tags", "--", &remote, &format!("HEAD:{merge}")], batch)?;
    if !pushed.status.success() {
        return Err(said("push", &pushed));
    }
    Ok(())
}

/// Commits on the local repository's upstream branch (so they are pushed), newest first: what a pack can be published from.
/// Empty when git or the repository is missing.
fn pushed_commits(folder: &Path) -> Vec<PushedCommit> {
    let Some(Ok(out)) = git_log(folder, &["--pretty=format:%H%x09%cI%x09%s", "@{upstream}", "--"]).map(|mut c| c.output()) else { return Vec::new() };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut parts = l.splitn(3, '\t');
            let (sha, at, subject) = (parts.next()?, parts.next()?, parts.next().unwrap_or(""));
            is_commit_sha(sha).then(|| PushedCommit { sha: sha.to_owned(), at: at.to_owned(), subject: subject.trim().chars().take(120).collect() })
        })
        .collect()
}

/// Whether `path` in a pushed commit (the upstream branch when none is named) is the very file `built`. What git said when it cannot tell.
pub(super) fn pack_pushed(folder: &Path, commit: Option<&str>, path: &str, built: &Path) -> Result<bool, String> {
    let run = |args: &[&str], input: Stdio| -> Result<String, String> {
        let mut cmd = git_in(folder).ok_or("not in a repository")?;
        let out = cmd.args(args).stdin(input).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("git {}: {}", args[0], String::from_utf8_lossy(&out.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    let there = run(&["ls-tree", "--full-tree", commit.unwrap_or("@{upstream}"), "--", path], Stdio::null())?;
    let mine = run(&["hash-object", "--stdin"], std::fs::File::open(built).map_err(|e| e.to_string())?.into())?;
    Ok(there.split_whitespace().nth(2) == Some(mine.as_str()))
}

fn is_commit_sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The subjects of the latest commits of a local repository, newest first, to help write a changelog. Empty when git or the repository is missing.
fn recent_commits(folder: &Path) -> Vec<String> {
    match git_log(folder, &["--pretty=format:%s"]).map(|mut c| c.output()) {
        Some(Ok(o)) if o.status.success() => String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().chars().take(120).collect::<String>()).filter(|l| !l.is_empty()).collect(),
        _ => Vec::new(),
    }
}

/// Shallow clone with the creator's own git credentials: a private repository stays private, and nothing is stored by HorizonMods.
/// The system and global config stay in use (Git for Windows keeps its credential helper there); a fresh clone has no config of its
/// own from the remote, and the settings above win over the rest.
fn git_clone(remote: &str, dest: &Path) -> Res<()> {
    let mut cmd = Command::new("git");
    hz_locate::launch::without_appimage(&mut cmd);
    // Links are checked out as plain files, and local-path remotes are refused. Radicle is the exception: git-remote-rad reads the
    // local Radicle storage through git's file transport, and the remote is a validated rad:// id. Tests re-allow it for a throwaway repository.
    let file_proto = if cfg!(test) || remote.starts_with("rad://") { "protocol.file.allow=always" } else { "protocol.file.allow=never" };
    cmd.args(GIT_SAFE)
        .args(GIT_NO_LFS)
        .args(["-c", "core.symlinks=false", "-c", file_proto, "clone", "--quiet", "--depth", "1", "--single-branch", "--no-tags", "--", remote])
        .arg(dest)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    no_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|_| invalid("Git is not installed. Install Git (git-scm.com) and try again."))?;
    let stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut s) = stderr {
            let _ = s.read_to_string(&mut text);
        }
        text
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait()? {
            Some(s) => break s,
            None if start.elapsed() > CLONE_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(invalid("Importing took too long. Check your connection and sign-in, then try again."));
            }
            None => std::thread::sleep(Duration::from_millis(200)),
        }
    };
    if status.success() {
        return Ok(());
    }
    let why = reader.join().unwrap_or_default();
    let why = why.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("git stopped without a message");
    let hint = if remote.starts_with("rad://") { " For Radicle, install Radicle and run rad auth first." } else { " For a private repository, sign in to GitHub in Git first." };
    Err(invalid(format!("Could not import the repository: {}.{hint}", why.chars().take(200).collect::<String>())))
}

impl Backend {
    /// The projects remembered on this computer, each id once (older versions of the app could write the same one twice).
    fn local_projects(&self) -> Vec<Local> {
        let mut all: Vec<Local> = self.kv_json(PROJECTS_KEY).unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        all.retain(|l| seen.insert(l.ident.clone()));
        all
    }

    fn set_local(&self, ident: &str, f: impl FnOnce(&mut Local)) -> Res<()> {
        let mut all = self.local_projects();
        if let Some(l) = all.iter_mut().find(|l| l.ident == ident) {
            f(l);
        }
        self.set_kv_json(PROJECTS_KEY, &all)
    }

    /// The project as it is on this computer only, when no version of it was ever sent to review.
    fn unsent(&self, ident: &str) -> Option<Local> {
        self.local_projects().into_iter().find(|l| l.ident == ident && !l.sent)
    }

    /// Server view when reachable (and remembered for offline), merged with projects only known locally.
    pub fn workshop_projects(&self) -> Res<Vec<WorkshopProject>> {
        // Projects not sent yet live on this PC, and so does the last list the server gave: on a shared PC each account
        // sees only its own (ids start with the handle).
        let mine = |ident: &str| self.handle().is_some_and(|h| ident.to_ascii_lowercase().starts_with(&format!("{}/", h.to_ascii_lowercase())));
        let local: Vec<Local> = self.local_projects().into_iter().filter(|l| mine(&l.ident)).collect();
        let mut remote = Vec::new();
        let mut fresh = false; // the server answered just now, so it knows every project that exists
        if let Some(token) = self.token() {
            let fetched = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), "creator/projects").ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
            match fetched {
                Some(v) => {
                    fresh = v.get("items").is_some_and(Value::is_array);
                    remote = parse_remote(&v);
                    self.set_kv(REMOTE_CACHE_KEY, &v.to_string())?;
                }
                None => remote = self.kv_json::<Value>(REMOTE_CACHE_KEY).map(|v| parse_remote(&v)).unwrap_or_default().into_iter().filter(|r| mine(&r.ident)).collect(),
            }
        }
        if fresh {
            // a project that is on the server now was sent from somewhere (maybe another computer): this one knows it too
            for l in local.iter().filter(|l| !l.sent && remote.iter().any(|r| r.ident == l.ident)) {
                let _ = self.set_local(&l.ident, |x| x.sent = true);
            }
        }
        let mut out: Vec<WorkshopProject> = local
            .iter()
            .filter(|l| !fresh || !l.sent || remote.iter().any(|r| r.ident == l.ident)) // a project the server no longer has (deleted) is not shown; one never sent is only here
            .map(|l| {
                let theirs = remote.iter().find(|r| r.ident == l.ident);
                let versions = theirs.map(|r| r.versions.clone()).unwrap_or_default();
                WorkshopProject { id: l.ident.clone(), ident: l.ident.clone(), title: l.title.clone(), folder: l.folder.clone(), versions, adult: theirs.map_or(l.adult, |r| r.adult), hidden: theirs.is_some_and(|r| r.hidden),
                    description: theirs.and_then(|r| r.description.clone()), pending_description: theirs.and_then(|r| r.pending_description.clone()), comments_off: theirs.is_some_and(|r| r.comments_off), new_comments: theirs.map_or(0, |r| r.new_comments), open_bugs: theirs.map_or(0, |r| r.open_bugs), description_rejected: theirs.and_then(|r| r.description_rejected.clone()),
                    released: theirs.is_some_and(|r| r.released), deletion: theirs.and_then(|r| r.deletion.clone()) }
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

    pub fn workshop_create_project(&self, title: &str, ident: &str, adult: bool) -> Res<WorkshopProject> {
        let (token, handle) = self.require_active_member()?;
        require_ident(ident)?;
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 60 {
            return Err(invalid("Give the project a title (up to 60 characters)."));
        }
        let (owner, slug) = ident.split_once('/').ok_or_else(|| invalid("The id must be owner/name."))?;
        if owner != handle {
            return Err(invalid(format!("Project ids start with your handle: {handle}/...")));
        }
        let _ = (token, slug);
        // Nothing goes to the server now: the project is created there together with its first version sent to review.
        if self.workshop_projects()?.iter().any(|p| p.ident == ident) {
            return Err(invalid("You already have a project with that id."));
        }
        // workshop_projects just asked the server; its answer lists the names of mods this creator deleted that are still held
        let held = self.kv_json::<Value>(REMOTE_CACHE_KEY).and_then(|v| v.get("deleted").and_then(Value::as_array).cloned()).unwrap_or_default();
        if let Some(d) = held.iter().find(|d| d["ident"].as_str().is_some_and(|i| i.eq_ignore_ascii_case(ident))) {
            let until = d["freeAt"].as_str().and_then(|s| s.get(..10)).map_or_else(|| "30 days after you deleted it".to_owned(), |day| format!("{day} (30 days after you deleted it)"));
            return Err(invalid(format!("You deleted a mod named {ident}, so the name is held until {until}. The HorizonMods team can bring that mod back before then. Pick another id for a new project.")));
        }
        let mut all = self.local_projects();
        all.retain(|l| l.ident != ident);
        all.push(Local { ident: ident.to_owned(), title: title.to_owned(), folder: None, sent: false, adult, description: String::new() });
        self.set_kv_json(PROJECTS_KEY, &all)?;
        let p = WorkshopProject { id: ident.to_owned(), ident: ident.to_owned(), title: title.to_owned(), folder: None, versions: vec![], adult, hidden: false, comments_off: false, new_comments: 0, open_bugs: 0, description: None, pending_description: None, description_rejected: None, released: false, deletion: None };
        self.emit("workshop", &self.workshop_projects()?);
        Ok(p)
    }

    pub fn workshop_scan_folder(&self, raw: &str) -> Res<FolderScan> {
        let folder = existing_dir(raw)?;
        let mut files = Vec::new();
        let mut links = Vec::new();
        walk(&folder, "", 0, &mut files, &mut links)?;
        files.sort();
        links.sort();
        let existing = std::fs::read(folder.join("pack.json")).ok().filter(|b| b.len() < 1024 * 1024).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or("My mod").replace(['-', '_'], " ").trim().chars().take(60).collect::<String>();
        let build = self.active_install().ok().and_then(|i| i.dto.build);
        let draft = existing.unwrap_or_else(|| {
            json!({
                "ident": "", "title": name, "rev": "0.1.0", "blurb": "", "credits": [], "licence": "", "class": "asset",
                "topics": [], "target": { "game": "horizon", "builds": build.into_iter().collect::<Vec<_>>() }, "place": [], "entry": []
            })
        });
        // a mod's own pictures can be hundreds: those in a folder for screenshots come first
        let mut pictures: Vec<&String> = files.iter().filter(|f| is_image_name(f)).collect();
        pictures.sort_by_key(|f| !["screenshot", "gallery", "preview", "shots"].iter().any(|w| f.to_lowercase().contains(w)));
        let more_images = pictures.len().saturating_sub(MAX_IMAGES_LISTED);
        let images = pictures.into_iter().take(MAX_IMAGES_LISTED).filter_map(|f| Some(ImageFile { path: f.clone(), size: std::fs::metadata(folder.join(f)).ok()?.len() })).collect();
        let repo = self.repo_of(&folder).map(|(r, _)| r);
        Ok(FolderScan { folder: folder.display().to_string(), files, links, draft, images, more_images, repo })
    }

    /// Imports a creator's repository (GitHub, GitLab, Codeberg or Radicle) and scans it like a chosen folder. The repository itself is never
    /// uploaded or made public: only the pack the creator builds and publishes leaves the computer.
    pub fn workshop_import_repo(&self, url: &str) -> Res<FolderScan> {
        let (remote, name) = parse_repo(url)?;
        self.import_from(&remote, &name)
    }

    /// The caller's role and latest creator application; the Workshop shows the application form while the role is still "user".
    pub fn workshop_creator_status(&self) -> Res<Value> {
        let (token, _) = self.require_member()?;
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), "creator/request")?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Marks one of your mods 18+. Only staff can take the mark off again.
    pub fn workshop_mark_adult(&self, ident: &str) -> Res<()> {
        let (token, handle) = self.require_member()?;
        require_ident(ident)?;
        let (owner, slug) = ident.split_once('/').ok_or_else(|| invalid("The id must be owner/name."))?;
        if owner != handle {
            return Err(invalid("You can only mark your own mods."));
        }
        if self.unsent(ident).is_some() {
            return self.set_local(ident, |l| l.adult = true);
        }
        self.gateway(ApiRequest::json("PATCH", String::new(), &json!({ "nsfw": true })).with_token(Some(token)), &format!("creator/projects/{slug}"))?;
        Ok(())
    }

    /// Hides one of your mods from the site, search and downloads, or shows it again. Your own choice; copies people installed keep working.
    pub fn workshop_set_hidden(&self, ident: &str, hidden: bool) -> Res<()> {
        let (token, slug) = self.own_slug(ident)?;
        if self.unsent(ident).is_some() {
            return Err(invalid("This project has not been sent to review yet, so it is not on the site and there is nothing to hide."));
        }
        let path = if hidden { "hide" } else { "unhide" };
        self.gateway(ApiRequest::json("POST", String::new(), &json!({})).with_token(Some(token)), &format!("creator/projects/{slug}/{path}"))?;
        Ok(())
    }

    /// Deletes one of your mods, or asks for it: once players could get a mod, a moderator decides. Answers true while that is waiting.
    /// After a deletion the team can bring the mod back for 30 days; then it is erased for good. Copies people installed keep working.
    pub fn workshop_delete_project(&self, ident: &str, reason: &str) -> Res<bool> {
        let (token, slug) = self.own_slug(ident)?;
        if self.unsent(ident).is_some() {
            // only ever on this computer: it goes now, there is no 30 days
            let mut all = self.local_projects();
            all.retain(|l| l.ident != ident);
            self.set_kv_json(PROJECTS_KEY, &all)?;
            self.emit("workshop", &self.workshop_projects()?);
            return Ok(false);
        }
        let reason = reason.trim();
        if reason.chars().count() > 500 {
            return Err(invalid("Keep the reason under 500 characters."));
        }
        let query = if reason.is_empty() { String::new() } else { format!("?{}", url::form_urlencoded::Serializer::new(String::new()).append_pair("reason", reason).finish()) };
        let text = self.gateway(ApiRequest::json("DELETE", String::new(), &json!({})).with_token(Some(token)), &format!("creator/projects/{slug}{query}"))?;
        // an older server deletes at once and does not say "pending"
        Ok(serde_json::from_str::<Value>(&text).ok().and_then(|v| v.get("pending").and_then(Value::as_bool)).unwrap_or(false))
    }

    /// Takes back a request to delete one of your mods while no moderator has decided.
    pub fn workshop_keep_project(&self, ident: &str) -> Res<()> {
        let (token, slug) = self.own_slug(ident)?;
        self.gateway(ApiRequest::json("DELETE", String::new(), &json!({})).with_token(Some(token)), &format!("creator/projects/{slug}/deletion"))?;
        Ok(())
    }

    /// Deletes a version that is still in review or was sent back for changes: the server removes the stored pack (a file
    /// uploaded by mistake isn't kept) and the version number can be used again. Published versions are withdrawn instead.
    pub fn workshop_delete_version(&self, ident: &str, rev: &str) -> Res<()> {
        let (token, slug) = self.own_slug(ident)?;
        check_rev(rev)?;
        self.gateway(ApiRequest::json("DELETE", String::new(), &json!({})).with_token(Some(token)), &format!("creator/projects/{slug}/versions/{rev}"))?;
        if let Ok(all) = self.workshop_projects() {
            self.emit("workshop", &all);
        }
        Ok(())
    }

    /// Withdraws one of your versions (published or still in review): it leaves every list and stops downloading at once.
    /// The reason is shown to players and kept in the team's log.
    pub fn workshop_withdraw_version(&self, ident: &str, rev: &str, reason: &str) -> Res<()> {
        let (token, slug) = self.own_slug(ident)?;
        check_rev(rev)?;
        let body = json!({ "action": "yank", "reason": withdraw_reason(reason)? });
        self.gateway(ApiRequest::json("PATCH", String::new(), &body).with_token(Some(token)), &format!("creator/projects/{slug}/versions/{rev}"))?;
        Ok(())
    }

    /// The screenshots of one of your mods as the server has them (waiting for review or published).
    pub fn workshop_gallery(&self, ident: &str) -> Res<Value> {
        let (token, slug) = self.own_slug(ident)?;
        if self.unsent(ident).is_some() {
            return Ok(json!({ "items": [] }));
        }
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), &format!("creator/projects/{slug}/gallery"))?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Replaces the waiting screenshots with these files of your verified repository. The server reads them itself, nothing is uploaded from here.
    pub fn workshop_set_gallery(&self, ident: &str, paths: &[String], repo: Option<&str>, pairs: &[(u8, u8)]) -> Res<Value> {
        let (token, slug) = self.own_slug(ident)?;
        if self.unsent(ident).is_some() {
            return Err(invalid("Send the first version to review first. Screenshots can be added right after it."));
        }
        let paths: Vec<&str> = paths.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
        let mut body = json!({ "paths": paths });
        if !pairs.is_empty() {
            body["pairs"] = json!(pairs);
        }
        if let Some(repo) = repo.map(str::trim).filter(|r| !r.is_empty()) {
            body["repo"] = json!(repo);
        }
        let req = ApiRequest::json("PUT", String::new(), &body).with_token(Some(token));
        let text = self.gateway(req, &format!("creator/projects/{slug}/gallery"))?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Takes every screenshot of your mod down, the published ones and any waiting for review.
    pub fn workshop_clear_gallery(&self, ident: &str) -> Res<()> {
        let (token, slug) = self.own_slug(ident)?;
        self.gateway(ApiRequest::json("DELETE", String::new(), &json!({})).with_token(Some(token)), &format!("creator/projects/{slug}/gallery"))?;
        Ok(())
    }

    fn own_slug(&self, ident: &str) -> Res<(String, String)> {
        let (token, handle) = self.require_member()?;
        require_ident(ident)?;
        let (owner, slug) = ident.split_once('/').ok_or_else(|| invalid("The id must be owner/name."))?;
        if owner != handle {
            return Err(invalid("You can only change your own mods."));
        }
        Ok((token, slug.to_owned()))
    }

    /// The publish tokens of your mod: what a script or CI uses to send new versions. Without the tokens themselves.
    pub fn workshop_tokens(&self, ident: &str) -> Res<Value> {
        let (token, slug) = self.own_slug(ident)?;
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), &format!("creator/projects/{slug}/publish-tokens"))?;
        let list: Value = serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))?;
        Ok(list["items"].clone())
    }

    /// Makes a publish token. The answer is the only place it ever appears; the app shows it and keeps no copy.
    pub fn workshop_create_token(&self, ident: &str, name: &str, days: u32) -> Res<Value> {
        let (token, slug) = self.own_slug(ident)?;
        let body = json!({ "name": name.trim(), "days": days });
        let text = self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), &format!("creator/projects/{slug}/publish-tokens"))?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    pub fn workshop_revoke_token(&self, ident: &str, id: &str) -> Res<()> {
        let (token, slug) = self.own_slug(ident)?;
        // it becomes part of a request path
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            return Err(invalid("That is not a publish token."));
        }
        self.gateway(ApiRequest::json("DELETE", String::new(), &json!({})).with_token(Some(token)), &format!("creator/projects/{slug}/publish-tokens/{id}"))?;
        Ok(())
    }

    /// Takes one repository off the list of verified ones. Versions already published from it keep pointing at it. Returns the new status.
    pub fn workshop_remove_repo(&self, repo: &str) -> Res<Value> {
        let (token, _) = self.require_member()?;
        let repo = repo.trim();
        if repo.is_empty() || repo.len() > 200 {
            return Err(invalid("Choose the repository to remove."));
        }
        self.gateway(ApiRequest::json("DELETE", String::new(), &json!({ "ref": repo })).with_token(Some(token)), "creator/repos")?;
        self.workshop_creator_status()
    }

    pub fn workshop_creator_apply(&self, about: &str, link: &str) -> Res<Value> {
        let (token, _) = self.require_member()?;
        let body = json!({ "about": about.trim(), "link": link.trim() });
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), "creator/request")?;
        self.workshop_creator_status()
    }

    pub(super) fn import_from(&self, remote: &str, name: &str) -> Res<FolderScan> {
        let dest = self.dirs.imports.join(name);
        remove_tree(&dest)?;
        if let Err(e) = git_clone(remote, &dest) {
            let _ = remove_tree(&dest);
            return Err(e);
        }
        remove_tree(&dest.join(".git"))?; // history is not part of a pack
        // shortcut: the size is checked after the download, so a huge repository is fetched before it is refused; use a partial clone filter if that matters.
        if tree_size(&dest) > MAX_IMPORT {
            let _ = remove_tree(&dest);
            return Err(invalid("The repository is larger than 500 MiB. Import a smaller one, or choose a folder with just the finished files."));
        }
        let mut scan = self.workshop_scan_folder(&dest.display().to_string())?;
        // The clone has no history left, so the repository is the one that was asked for.
        scan.repo = remote_ref(remote).map(|(kind, name)| RepoRef { kind: kind.to_owned(), name, prefix: String::new() });
        Ok(scan)
    }

    /// Whether `folder` (from `existing_dir`) is an imported repository or inside one. Its files came from someone else's repository
    /// and its history is gone, so git is never run there: with no `.git`, git would read the folder itself as a bare repository,
    /// with that repository's own `config`.
    fn in_imports(&self, folder: &Path) -> bool {
        self.dirs.imports.canonicalize().is_ok_and(|imports| folder.starts_with(imports))
    }

    /// The repository a chosen folder belongs to; never one for an imported folder, which has no history (import_from names its repository).
    fn repo_of(&self, folder: &Path) -> Option<(RepoRef, PathBuf)> {
        if self.in_imports(folder) { None } else { detect_repo(folder) }
    }

    /// Recent commit subjects of the chosen folder's repository, as raw material for the changelog.
    pub fn workshop_recent_commits(&self, raw: &str) -> Res<Vec<String>> {
        let folder = existing_dir(raw)?;
        Ok(if self.in_imports(&folder) { Vec::new() } else { recent_commits(&folder) })
    }

    /// Whether the pack that would be published is the one that was just built; see `pack_pushed`.
    pub fn workshop_pack_pushed(&self, raw: &str, commit: Option<&str>, path: &str, built: &str) -> Res<Option<bool>> {
        let folder = existing_dir(raw)?;
        let path = repo_pack_path(path)?;
        let built = existing_file(built, "hzpack")?;
        if self.in_imports(&folder) || commit.is_some_and(|c| !is_commit_sha(c)) {
            return Ok(None);
        }
        Ok(pack_pushed(&folder, commit, &path, &built).inspect_err(|e| self.log(&format!("the pushed pack could not be compared: {e}"))).ok())
    }

    /// Pushed commits of the repository the folder is in, to pick the one a pack is published from.
    pub fn workshop_pushed_commits(&self, raw: &str) -> Res<Vec<PushedCommit>> {
        let folder = existing_dir(raw)?;
        Ok(if self.in_imports(&folder) { Vec::new() } else { pushed_commits(&folder) })
    }

    /// One image of the chosen folder for the screenshot picker: PNG or JPEG by its first bytes, up to 2 MiB, inside the folder.
    pub fn workshop_image(&self, raw: &str, rel: &str) -> Res<Value> {
        let folder = existing_dir(raw)?;
        if !is_image_name(rel) || rel.starts_with('/') || rel.contains('\\') || rel.split('/').any(|p| p == "..") {
            return Err(invalid("That is not an image path inside the folder."));
        }
        let file = folder.join(rel).canonicalize().map_err(|_| not_found("That image is gone."))?;
        if !file.starts_with(&folder) || !file.is_file() {
            return Err(invalid("That image is not inside the folder."));
        }
        if std::fs::metadata(&file)?.len() > MAX_IMAGE_BYTES {
            return Err(invalid("Screenshots can be at most 2 MiB."));
        }
        let bytes = std::fs::read(&file)?;
        let mime = image_mime(&bytes).ok_or_else(|| invalid("Screenshots must be PNG or JPEG files."))?;
        Ok(json!({ "mime": mime, "data": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes) }))
    }

    /// Sends a new long description for the mod's page. Players read it once a moderator approved it; until then the project shows it as waiting.
    pub fn workshop_set_description(&self, ident: &str, text: &str) -> Res<()> {
        let (token, slug) = self.own_slug(ident)?;
        if self.unsent(ident).is_some() {
            // kept here and sent with the first version
            return self.set_local(ident, |l| l.description = text.trim().to_owned());
        }
        self.gateway(ApiRequest::json("PATCH", String::new(), &json!({ "description": text })).with_token(Some(token)), &format!("creator/projects/{slug}"))?;
        // the project now shows the text as waiting for review (or the change as withdrawn)
        let all = self.workshop_projects()?;
        self.emit("workshop", &all);
        Ok(())
    }

    /// Closes or opens comments under your own mod. What was written stays readable.
    pub fn workshop_set_comments(&self, ident: &str, off: bool) -> Res<()> {
        let (token, slug) = self.own_slug(ident)?;
        if self.unsent(ident).is_some() {
            return Err(invalid("Send the first version first: there is no mod page yet."));
        }
        self.gateway(ApiRequest::json("PATCH", String::new(), &json!({ "commentsOff": off })).with_token(Some(token)), &format!("creator/projects/{slug}"))?;
        let all = self.workshop_projects()?;
        self.emit("workshop", &all);
        Ok(())
    }

    /// Says a published version also works on a newer game build, or takes that back.
    pub fn workshop_set_works(&self, ident: &str, rev: &str, build: &str, works: bool) -> Res<()> {
        let (token, slug) = self.own_slug(ident)?;
        check_rev(rev)?;
        self.gateway(ApiRequest::json("PUT", String::new(), &json!({ "build": build, "works": works })).with_token(Some(token)), &format!("creator/projects/{slug}/versions/{rev}/builds"))?;
        let all = self.workshop_projects()?;
        self.emit("workshop", &all);
        Ok(())
    }

    /// Sends a new changelog of a published version. Players read it once a moderator approved it.
    pub fn workshop_set_changelog(&self, ident: &str, rev: &str, changelog: &str) -> Res<()> {
        let (token, slug) = self.own_slug(ident)?;
        check_rev(rev)?;
        self.gateway(ApiRequest::json("PUT", String::new(), &json!({ "changelog": changelog })).with_token(Some(token)), &format!("creator/projects/{slug}/versions/{rev}/changelog"))?;
        let all = self.workshop_projects()?;
        self.emit("workshop", &all);
        Ok(())
    }

    /// Validates the manifest with the same rules the server applies, writes it into the folder as
    /// `pack.json`, and builds a reproducible `.hzpack` in the app's builds folder.
    /// `exclude`: files and folders of the chosen folder that stay out of the pack (a repository holds a lot that is not the mod).
    pub fn workshop_build_pack(&self, raw: &str, manifest: &Value, exclude: &[String]) -> Res<BuiltPack> {
        let folder = existing_dir(raw)?;
        let m = hz_pack::validate(manifest).map_err(|issues| invalid(describe_issues(&issues)))?;
        let mut files = Vec::new();
        let mut links = Vec::new();
        walk(&folder, "", 0, &mut files, &mut links)?;
        let exclude = &[exclude, &links].concat();
        // in name order, so the file named below is the same on every system (directory listings come in any order)
        files.sort();
        // A key or password in the folder must never reach players: every file of the pack goes to everyone who installs it.
        if let Some(f) = files.iter().filter(|f| !hz_pack::is_excluded(f, exclude)).find(|f| is_private_key(&folder, f)) {
            return Err(invalid(format!("{f} looks like a private key, so it can't go into a pack: everyone who installs the mod would get it. Leave it out (untick it in the file list), or move it out of the folder, and build again.")));
        }
        let text = serde_json::to_vec_pretty(manifest).map_err(|e| invalid(e.to_string()))?;
        // Written only when it says something else: a file kept by hand keeps its own order and layout.
        let at = folder.join("pack.json");
        if std::fs::read(&at).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).as_ref() != Some(manifest) {
            write_atomic(&at, &text)?;
        }
        let bytes = hz_pack::build_pack_excluding(&folder, exclude)?;
        check_pack_size(bytes.len() as u64)?;
        let slug = m.ident.rsplit('/').next().unwrap_or("pack");
        let out = self.dirs.builds.join(format!("{slug}-{}.hzpack", m.rev));
        write_atomic(&out, &bytes)?;
        // In a local repository the pack is also saved there, so only commit and push are left.
        let repo_path = self.repo_of(&folder).and_then(|(_, root)| {
            let name = format!("{slug}-{}.hzpack", m.rev);
            std::fs::create_dir_all(root.join("packs")).ok()?;
            write_atomic(&root.join("packs").join(&name), &bytes).ok()?;
            Some(format!("packs/{name}"))
        });
        let kept = files.iter().filter(|f| !hz_pack::is_excluded(f, exclude)).count() + usize::from(!files.iter().any(|f| f == "pack.json"));
        Ok(BuiltPack { path: out.display().to_string(), size: bytes.len() as u64, sha256: hz_pack::hash::sha256_hex(&bytes), file_count: kept, repo_path })
    }

    /// "Commit and push for me": the pack at `path` in the repository around `folder`.
    pub fn workshop_commit_push(&self, folder: &str, path: &str) -> Res<()> {
        self.require_member()?;
        let folder = existing_dir(folder)?;
        let path = repo_pack_path(path)?;
        if !path.to_ascii_lowercase().ends_with(".hzpack") {
            return Err(invalid("Only a pack file is committed for you."));
        }
        let (_, root) = self.repo_of(&folder).ok_or_else(|| invalid("This folder is not in a git repository."))?;
        let name = path.rsplit('/').next().unwrap_or(&path);
        commit_and_push(&root, &path, &format!("Add {name}"))
    }

    /// What the server can do right now: uploading a pack needs its storage, reading one from your repository does not.
    pub fn workshop_capabilities(&self) -> Res<Value> {
        self.gateway_get_json("capabilities")
    }

    /// Publishes a pack you already committed to your verified GitHub or Radicle repository: the server reads it from there. `pack_path` is the path inside the repository.
    pub fn workshop_publish_repo(&self, req: &PublishRequest) -> Res<WorkshopProject> {
        let (token, _) = self.require_member()?;
        let project = self.workshop_projects()?.into_iter().find(|p| p.id == req.project_id).ok_or_else(|| not_found("No such project."))?;
        check_release(req)?;
        let path = repo_pack_path(&req.pack_path)?;
        let slug = project.ident.rsplit('/').next().unwrap_or_default();
        let mut body = json!({ "path": path, "channel": req.channel, "changelog": req.changelog });
        if let Some(repo) = req.repo.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
            body["repo"] = json!(repo);
        }
        if let Some(commit) = req.commit.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            if !is_commit_sha(commit) {
                return Err(invalid("Pick a commit from the list (a full commit id)."));
            }
            body["commit"] = json!(commit);
        }
        // the first version creates the project on the server, so what was chosen about it so far goes with it
        let first = self.unsent(&project.ident);
        if let Some(l) = &first {
            body["nsfw"] = json!(l.adult);
            if !l.description.is_empty() {
                body["description"] = json!(l.description);
            }
        }
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), &format!("creator/projects/{slug}/versions/from-repo"))?;
        if first.is_some() {
            self.set_local(&project.ident, |l| l.sent = true)?;
        }
        let all = self.workshop_projects()?;
        self.emit("workshop", &all);
        all.into_iter().find(|p| p.id == project.id).ok_or_else(|| not_found("The project disappeared after publishing."))
    }

    pub fn workshop_publish(&self, req: &PublishRequest) -> Res<WorkshopProject> {
        let (token, _) = self.require_member()?;
        if !FOLDER_UPLOAD && !cfg!(test) {
            return Err(invalid("Publishing a pack from a file is switched off for now. Commit the pack to your repository and publish it from there."));
        }
        let project = self.workshop_projects()?.into_iter().find(|p| p.id == req.project_id).ok_or_else(|| not_found("No such project."))?;
        if !["release", "beta", "alpha"].contains(&req.channel.as_str()) {
            return Err(invalid("Choose release, beta or alpha."));
        }
        if req.changelog.chars().count() > 2000 {
            return Err(invalid("The changelog is too long (2000 characters at most)."));
        }
        let path = existing_file(&req.pack_path, "hzpack")?;
        check_pack_size(std::fs::metadata(&path)?.len())?;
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

/// The path of a pack inside the repository: Windows slashes and a leading ./ or / are fixed, a path on the creator's own disk is refused.
fn repo_pack_path(raw: &str) -> Res<String> {
    let p = raw.trim().replace('\\', "/");
    let p = p.trim_start_matches("./").trim_start_matches('/');
    if p.is_empty() || p.contains(':') || !p.to_ascii_lowercase().ends_with(".hzpack") {
        return Err(invalid("Enter the path of the .hzpack file inside your repository (not on your computer), like packs/my-mod-1.0.0.hzpack."));
    }
    Ok(p.to_string())
}

fn check_release(req: &PublishRequest) -> Res<()> {
    if !["release", "beta", "alpha"].contains(&req.channel.as_str()) {
        return Err(invalid("Choose release, beta or alpha."));
    }
    if req.changelog.chars().count() > 2000 {
        return Err(invalid("The changelog is too long (2000 characters at most)."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder a person picks can bring its own `.git` (an unpacked download, say). Reading its history must not run anything.
    #[test]
    fn reading_the_history_of_a_folder_runs_none_of_the_programs_its_config_names() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("mod");
        std::fs::create_dir_all(&repo).unwrap();
        let slashes = |p: &Path| p.display().to_string().replace('\\', "/");
        let marker = dir.path().join("ran");
        let evil = dir.path().join("evil.sh");
        std::fs::write(&evil, format!("#!/bin/sh\necho ran > '{}'\nexit 1\n", slashes(&marker))).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&evil, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let git = |args: &[&str], input: &str| {
            let mut child = Command::new("git").arg("-C").arg(&repo).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            std::io::Write::write_all(&mut child.stdin.take().unwrap(), input.as_bytes()).unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        git(&["init", "-q", "-b", "main"], "");
        let tree = git(&["mktree"], "");
        let signed = format!("tree {tree}\nauthor a <a@a> 0 +0000\ncommitter a <a@a> 0 +0000\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n abc\n -----END PGP SIGNATURE-----\n\nhello\n");
        let commit = git(&["hash-object", "-t", "commit", "-w", "--stdin"], &signed);
        git(&["update-ref", "refs/heads/main", &commit], "");
        for (k, v) in [("log.showSignature", "true".to_owned()), ("gpg.program", slashes(&evil)), ("branch.main.remote", ".".to_owned()), ("branch.main.merge", "refs/heads/main".to_owned())] {
            git(&["config", k, &v], "");
        }
        assert_eq!(recent_commits(&repo), ["hello"]);
        assert_eq!(pushed_commits(&repo).len(), 1);
        assert!(!marker.exists(), "a signature check ran the folder's program");
        // a partial clone fetches a missing commit on demand, over a command of the folder's choosing
        for (k, v) in [("core.repositoryformatversion", "1".to_owned()), ("extensions.partialClone", "origin".to_owned()), ("remote.origin.promisor", "true".to_owned()), ("remote.origin.url", "ssh://example.invalid/x".to_owned()), ("core.sshCommand", slashes(&evil))] {
            git(&["config", k, &v], "");
        }
        std::fs::write(repo.join(".git/refs/heads/main"), "1111111111111111111111111111111111111111\n").unwrap();
        assert!(recent_commits(&repo).is_empty() && pushed_commits(&repo).is_empty());
        assert!(!marker.exists(), "a lazy fetch ran the folder's program");
    }

    #[test]
    fn a_pack_path_is_tidied_and_one_from_your_own_disk_is_refused() {
        assert_eq!(repo_pack_path(" .\\packs\\My-Mod-1.0.0.hzpack ").unwrap(), "packs/My-Mod-1.0.0.hzpack");
        assert_eq!(repo_pack_path("/packs/a.hzpack").unwrap(), "packs/a.hzpack");
        for bad in ["", "packs/a.zip", "C:\\Users\\me\\builds\\a.hzpack", "C:/x/a.hzpack"] {
            assert!(repo_pack_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn repository_addresses_are_parsed_strictly() {
        for ok in ["github.com/ann/Tide-Lines", "https://github.com/ann/tide.lines.git", "ann/tide_lines", " https://github.com/ann/x/ "] {
            assert!(parse_repo(ok).unwrap().0.starts_with("https://github.com/ann/"), "{ok}");
        }
        assert_eq!(parse_repo("ann/Tide-Lines").unwrap(), ("https://github.com/ann/Tide-Lines.git".to_owned(), "tide-lines".to_owned()));
        let rid = "rad:z3gqcJUoA1n9HaHKufZs5FCSGazv5";
        assert_eq!(parse_repo(rid).unwrap().0, "rad://z3gqcJUoA1n9HaHKufZs5FCSGazv5");
        for bad in ["", "ann", "--upload-pack=x/y", "ann/--evil", "-ann/x", "ann/x/tree/main", "https://evil.com/ann/x", "file:///c/x", "ann/..", "ann/x y", "rad:abc", "rad:z0OIl0OIl0OIl0OIl0OIl0OIl", "a_b/x"] {
            assert!(parse_repo(bad).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn gitlab_and_codeberg_addresses_are_parsed_strictly() {
        assert_eq!(parse_repo("https://gitlab.com/lights/sub/Glow.git").unwrap(), ("https://gitlab.com/lights/sub/Glow.git".to_owned(), "glow".to_owned()));
        assert_eq!(parse_repo("gitlab.com/ann/tide").unwrap().0, "https://gitlab.com/ann/tide.git");
        assert_eq!(parse_repo("https://codeberg.org/cora/glow/").unwrap(), ("https://codeberg.org/cora/glow.git".to_owned(), "glow".to_owned()));
        assert_eq!(parse_repo("codeberg.org/cora_b/glow").unwrap().0, "https://codeberg.org/cora_b/glow.git", "Codeberg owners may have _");
        for bad in [
            "https://gitlab.com/ann/x/-/tree/main", // a GitLab page, not a project
            "https://gitlab.com/ann",
            "https://gitlab.com/ann/../x",
            "https://gitlab.com/ann/--evil",
            "https://codeberg.org/cora/glow/src/branch/main",
            "https://codeberg.org/cora",
            "https://gitlab.example.com/ann/x", // self-managed instances are not supported yet
        ] {
            assert!(parse_repo(bad).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn remotes_on_every_forge_are_recognised() {
        let cases = [
            ("https://github.com/ann/tide.git", Some(("github", "ann/tide"))),
            ("git@github.com:ann/tide.git", Some(("github", "ann/tide"))),
            ("https://gitlab.com/lights/sub/glow.git", Some(("gitlab", "lights/sub/glow"))),
            ("git@gitlab.com:lights/sub/glow.git", Some(("gitlab", "lights/sub/glow"))),
            ("ssh://git@gitlab.com/lights/glow.git", Some(("gitlab", "lights/glow"))),
            ("https://codeberg.org/cora/glow", Some(("codeberg", "cora/glow"))),
            ("git@codeberg.org:cora/glow.git", Some(("codeberg", "cora/glow"))),
            ("https://gitlab.com/lights/glow/-/tree/main", None),
            ("https://bitbucket.org/ann/tide.git", None),
            ("ann/tide", None), // a remote is always a full address
        ];
        for (url, want) in cases {
            assert_eq!(remote_ref(url).as_ref().map(|(k, n)| (*k, n.as_str())), want, "{url}");
        }
    }

    #[test]
    fn a_folder_belongs_to_the_nearest_repository_below_the_home_folder() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        let repo = home.join("mods").join("tide");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("assets").join("deep")).unwrap();
        assert_eq!(repo_root(&repo.join("assets").join("deep"), Some(&home)), Some(repo.clone()));
        // a .git in the home folder itself (versioned dotfiles) is not the creator's repository
        std::fs::create_dir_all(home.join(".git")).unwrap();
        let loose = home.join("loose");
        std::fs::create_dir_all(&loose).unwrap();
        assert_eq!(repo_root(&loose, Some(&home)), None);
        assert_eq!(repo_root(&loose, None), Some(home.clone()));
    }

    /// On Windows a network path makes the PC sign in to that server, so git is not started for a repository that could name one.
    #[test]
    fn a_repository_that_points_outside_its_own_folder_is_not_read() {
        let t = tempfile::tempdir().unwrap();
        let git = t.path().join(".git");
        let asked = |config: &str| {
            std::fs::write(git.join("config"), config).unwrap();
            git_log(t.path(), &[]).is_some()
        };
        std::fs::create_dir_all(git.join("objects/info")).unwrap();
        assert!(asked("[core]\n\tbare = false\n[remote \"origin\"]\n\turl = https://github.com/ann/mod.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n[user]\n\tname = Ann / Bee\n"));
        for bad in [
            "[include]\npath = x",
            "[InClude] path = //evil.example/s/x",
            "[includeIf \"gitdir:**\"]\npath = x",
            "[core]\nworktree = //evil.example/s",
            "[core]\nattributesFile = \"\\\\\\\\evil.example\\\\s\"",
            "[core]\nexcludesFile = \"/\"/evil.example/s",
            "[mailmap]\nfile = /\\\n/evil.example/s",
            "[mailmap] file =\t/\\\\evil.example/s",
            "[mailmap]\nfile = :(optional)//evil.example/s",
            "[x \"=\"][mailmap] file = //evil.example/s",
            "[mailmap]\nx = a\\\\\nfile = //evil.example/s",
            "[mailmap]\n# a = b\\\nfile = //evil.example/s",
            "[core]\nrepositoryformatversion = 1\n[extensions]\nrefStorage = files:////evil.example/s",
            "[mailmap]\nfile = /??/UNC/evil.example/s",
        ] {
            assert!(!asked(bad), "{bad}");
        }
        assert!(asked("[core]\nbare = false"));
        std::fs::write(git.join("config.worktree"), "[include]\npath = //evil.example/s").unwrap();
        assert!(!asked(""));
        std::fs::remove_file(git.join("config.worktree")).unwrap();
        for file in ["commondir", "objects/info/alternates"] {
            std::fs::write(git.join(file), "//evil.example/s").unwrap();
            assert!(!asked(""), "{file}");
            std::fs::remove_file(git.join(file)).unwrap();
        }
        assert!(asked(""));
        std::fs::remove_dir_all(&git).unwrap();
        std::fs::write(&git, "gitdir: //evil.example/s").unwrap();
        assert!(git_log(t.path(), &[]).is_none());
    }

    /// The `.git` that was looked at is the one git reads, also when git finds it broken and there is another one further up.
    #[test]
    fn git_never_falls_back_to_a_repository_further_up() {
        let t = tempfile::tempdir().unwrap();
        let outer = t.path().join("p;a");
        let inner = outer.join("inner");
        std::fs::create_dir_all(inner.join(".git")).unwrap();
        let git = |args: &[&str]| assert!(Command::new("git").arg("-C").arg(&outer).args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args).status().unwrap().success());
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "outer"]);
        std::fs::create_dir_all(outer.join("sub")).unwrap();
        assert_eq!(recent_commits(&outer.join("sub")), ["outer"]);
        assert!(recent_commits(&inner).is_empty());
    }

    #[test]
    fn git_reads_history_with_settings_no_repository_can_change() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join(".git")).unwrap();
        let cmd = git_log(t.path(), &["--pretty=format:%s"]).unwrap();
        let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        for setting in ["protocol.allow=never", "safe.bareRepository=explicit", "core.fsmonitor=false", "core.hooksPath=", "log.showSignature=false"] {
            assert!(args.windows(2).any(|w| w[0] == "-c" && w[1] == setting), "{setting}: {args:?}");
        }
        assert!(args.iter().any(|a| a == "--no-show-signature"), "{args:?}");
    }

    #[test]
    fn statuses_map_to_the_ui_set() {
        assert_eq!(status_of("in_review"), WorkshopStatus::InReview);
        assert_eq!(status_of("yanked"), WorkshopStatus::Withdrawn);
        let pulled = parse_remote(&json!({"items": [{"ident": "ann/tide", "versions": [{"rev": "1.0.0", "channel": "release", "status": "yanked", "statusMessage": "Revoked by moderators (malware).", "revoked": true}]}]}));
        assert_eq!((pulled[0].versions[0].status.clone(), pulled[0].versions[0].note.as_deref()), (WorkshopStatus::Withdrawn, Some("Revoked by moderators (malware).")));
        assert_eq!(status_of("whatever"), WorkshopStatus::Processing);
    }

    #[test]
    fn remote_projects_parse_and_flag_pending_review() {
        let v = json!({"items":[{"ident":"a/b","title":"B","versions":[{"rev":"1.0.0","channel":"release","status":"in_review","createdAt":"2026-01-01T00:00:00Z"}]}]});
        let p = parse_remote(&v);
        assert_eq!(p[0].versions[0].status, WorkshopStatus::InReview);
        assert!(in_flight(&p));
    }
}

#[cfg(test)]
mod push_tests {
    use super::{commit_and_push, network_remote, plain_setting};
    use std::process::Command;

    #[test]
    fn the_pack_is_committed_and_pushed_and_nothing_else_happens() {
        assert!(plain_setting("remote.origin.url") && plain_setting("branch.main.merge") && plain_setting("user.name"));
        for bad in ["core.sshCommand", "filter.x.clean", "hook.x.command", "extensions.worktreeConfig", "remote.origin.pushurl", "remote.origin.mirror", "remote.origin.push", "branch.main.pushRemote", "submodule.recurse", "include.path"] {
            assert!(!plain_setting(bad), "{bad}");
        }
        assert!(network_remote("https://github.com/a/b.git") && network_remote("git@github.com:a/b.git") && network_remote("rad://z1/z2"));
        assert!(!network_remote("/tmp/x.git") && !network_remote("../x") && !network_remote("file:///x") && !network_remote("C:/x") && !network_remote("ext::sh -c x"));

        let dir = tempfile::tempdir().unwrap();
        let (remote, repo) = (dir.path().join("remote.git"), dir.path().join("repo"));
        let git = |at: &std::path::Path, args: &[&str]| assert!(Command::new("git").arg("-C").arg(at).args(args).output().unwrap().status.success(), "git {args:?}");
        let there = || String::from_utf8_lossy(&Command::new("git").arg("-C").arg(&remote).args(["ls-tree", "-r", "--name-only", "main"]).output().unwrap().stdout).into_owned();
        std::fs::create_dir_all(&remote).unwrap();
        std::fs::create_dir_all(repo.join("packs")).unwrap();
        git(&remote, &["init", "--bare", "--quiet", "-b", "main"]);
        git(&repo, &["init", "--quiet", "-b", "main"]);
        git(&repo, &["config", "user.name", "t"]);
        git(&repo, &["config", "user.email", "t@example.com"]);
        git(&repo, &["remote", "add", "origin", remote.to_str().unwrap()]);
        std::fs::write(repo.join("readme"), "hi").unwrap();
        git(&repo, &["add", "readme"]);
        git(&repo, &["commit", "--quiet", "-m", "start"]);
        git(&repo, &["push", "--quiet", "-u", "origin", "main"]);
        std::fs::write(repo.join("packs/a-1.0.0.hzpack"), "pack").unwrap();
        std::fs::write(repo.join("secret"), "not part of it").unwrap();
        commit_and_push(&repo, "packs/a-1.0.0.hzpack", "Add a").unwrap();
        commit_and_push(&repo, "packs/a-1.0.0.hzpack", "Add a").unwrap();
        assert_eq!(there(), "packs/a-1.0.0.hzpack\nreadme\n");

        // somebody's unpushed work does not go along
        git(&repo, &["add", "secret"]);
        git(&repo, &["commit", "--quiet", "-m", "mine"]);
        std::fs::write(repo.join("packs/a-1.0.1.hzpack"), "two").unwrap();
        assert!(commit_and_push(&repo, "packs/a-1.0.1.hzpack", "Add b").unwrap_err().message.contains("other commits"));
        assert!(!there().contains("secret"));
        git(&repo, &["reset", "--quiet", "HEAD~1"]);

        // a forged note of what the server has hides nothing
        git(&repo, &["add", "secret"]);
        git(&repo, &["commit", "--quiet", "-m", "mine"]);
        git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        assert!(commit_and_push(&repo, "packs/a-1.0.1.hzpack", "Add b").unwrap_err().message.contains("other commits"));
        git(&repo, &["reset", "--quiet", "HEAD~1"]);
        // two addresses: git would push to both
        git(&repo, &["config", "--add", "remote.origin.url", "https://example.invalid/x.git"]);
        assert!(commit_and_push(&repo, "packs/a-1.0.1.hzpack", "Add b").unwrap_err().message.contains("single address"));
        git(&repo, &["config", "--unset", "remote.origin.url", "example.invalid"]);
        std::fs::write(repo.join(".git/commondir"), ".").unwrap();
        assert!(commit_and_push(&repo, "packs/a-1.0.1.hzpack", "Add b").unwrap_err().message.contains("ordinary repository"));
        std::fs::remove_file(repo.join(".git/commondir")).unwrap();

        git(&repo, &["config", "extensions.worktreeConfig", "true"]);
        assert!(commit_and_push(&repo, "packs/a-1.0.1.hzpack", "Add b").unwrap_err().message.contains("extensions.worktreeconfig"));
        git(&repo, &["config", "--unset", "extensions.worktreeConfig"]);
        git(&repo, &["checkout", "--quiet", "--detach"]);
        assert!(commit_and_push(&repo, "packs/a-1.0.1.hzpack", "Add b").unwrap_err().message.contains("No branch"));
    }
}
