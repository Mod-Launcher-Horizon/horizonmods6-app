//! Staff review: creator applications and versions waiting for review. The server enforces the role; these calls just carry it.
use super::api::ApiRequest;
use super::dto::ReviewCopy;
use super::{Backend, Res, browser};
use crate::error::invalid;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;

/// A pack is far smaller than this; the cap only stops a server that never ends.
const MAX_COPY: u64 = 1_000_000_000;

/// Ids are UUIDs and go into a URL path, so nothing else may pass.
/// An id the server gave us, used as one segment of a request path. UUIDs in production; seeded data also uses ids like
/// `v-neon-pavement-2.1.0`. Dots are fine, but never a `..` or a leading dot, which could step out of the path.
fn check_id(id: &str) -> Res<()> {
    let chars_ok = id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if id.is_empty() || id.len() > 64 || !chars_ok || id.starts_with('.') || id.contains("..") {
        return Err(invalid("That item id is not valid."));
    }
    Ok(())
}

#[cfg(test)]
mod id_tests {
    use super::check_id;

    #[test]
    fn server_ids_pass_and_path_tricks_do_not() {
        for ok in ["747034e7-f8ca-4fb3-9337-ed6bf5c7aa01", "v-neon-pavement-2.1.0", "rep_12"] {
            assert!(check_id(ok).is_ok(), "{ok}");
        }
        for bad in ["", "..", "../x", ".hidden", "a..b", "a/b", "a b", "a%2e", &"x".repeat(65)] {
            assert!(check_id(bad).is_err(), "{bad}");
        }
    }
}

impl Backend {
    fn staff_get(&self, token: &str, path: &str) -> Res<Value> {
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token.to_owned())), path)?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    pub fn staff_overview(&self) -> Res<Value> {
        let (token, _) = self.require_member()?;
        let items = |v: Value| v.get("items").cloned().unwrap_or_else(|| json!([]));
        // Modders may only review versions; asking for applications would be a 403 for them.
        let status = self.staff_get(&token, "creator/request")?;
        let decides = matches!(status.get("level").and_then(Value::as_str), Some("admin" | "owner"));
        let applications = if decides { items(self.staff_get(&token, "staff/creator-requests")?) } else { json!([]) };
        Ok(json!({
            "applications": applications,
            "versions": items(self.staff_get(&token, "staff/queue")?),
            "reports": items(self.staff_get(&token, "staff/reports")?),
            // Older gateways have no revocation queue or alerts: an empty list rather than a broken screen.
            "revocations": self.staff_get(&token, "staff/revocations").map(items).unwrap_or_else(|_| json!([])),
            "alerts": self.staff_get(&token, "staff/alerts").map(items).unwrap_or_else(|_| json!([])),
        }))
    }

    /// Sends a version in review back to its creator with what to change. Returns the refreshed overview.
    pub fn staff_request_changes(&self, id: &str, message: &str) -> Res<Value> {
        let (token, _) = self.require_member()?;
        check_id(id)?;
        let message = message.trim();
        if !(3..=1000).contains(&message.chars().count()) {
            return Err(invalid("Say what the creator should change (3 to 1000 characters)."));
        }
        self.gateway(ApiRequest::json("POST", String::new(), &json!({ "message": message })).with_token(Some(token)), &format!("staff/versions/{id}/changes"))?;
        self.staff_overview()
    }

    /// Takes a staff alert ("I am on it"): it leaves every moderator's list. Returns the refreshed overview.
    pub fn staff_alert_seen(&self, id: &str) -> Res<Value> {
        let (token, _) = self.require_member()?;
        check_id(id)?;
        self.gateway(ApiRequest::json("POST", String::new(), &json!({})).with_token(Some(token)), &format!("staff/alerts/{id}/seen"))?;
        self.staff_overview()
    }

    /// Runs a version's automatic release checks again (e.g. after a crashed run). Returns the refreshed overview.
    pub fn staff_recheck(&self, id: &str) -> Res<Value> {
        let (token, _) = self.require_member()?;
        check_id(id)?;
        self.gateway(ApiRequest::json("POST", String::new(), &json!({})).with_token(Some(token)), &format!("staff/versions/{id}/checks"))?;
        self.staff_overview()
    }

    /// Decides a revocation: "approve" or "reject" a request (rejecting needs a message), or "confirm" an emergency revocation.
    pub fn staff_revocation_decide(&self, id: &str, action: &str, message: &str) -> Res<Value> {
        let (token, _) = self.require_member()?;
        check_id(id)?;
        if !matches!(action, "approve" | "reject" | "confirm") {
            return Err(invalid("Unknown revocation action."));
        }
        let message = message.trim();
        if action == "reject" && message.chars().count() < 3 {
            return Err(invalid("Say why the revocation is rejected."));
        }
        if message.chars().count() > 500 {
            return Err(invalid("Keep the note under 500 characters."));
        }
        self.gateway(ApiRequest::json("POST", String::new(), &json!({ "message": message })).with_token(Some(token)), &format!("staff/revocations/{id}/{action}"))?;
        self.staff_overview()
    }

    /// Asks for a revocation of a version (`rev` given) or of a whole mod. With `emergency` (admins, malware only) it takes
    /// effect at once and `detail` is the evidence. Returns the refreshed overview.
    pub fn staff_revoke(&self, ident: &str, rev: Option<&str>, reason: &str, detail: &str, emergency: bool) -> Res<Value> {
        let (token, _) = self.require_member()?;
        crate::core::require_ident(ident)?;
        if let Some(rev) = rev {
            super::workshop::check_rev(rev)?;
        }
        const REASONS: [&str; 6] = ["malware", "stolen", "licence", "broken", "withdrawn", "other"];
        if !REASONS.contains(&reason) {
            return Err(invalid("Pick a reason."));
        }
        let detail = detail.trim();
        if detail.chars().count() > 1000 {
            return Err(invalid("Keep the details under 1000 characters."));
        }
        let kind = if rev.is_some() { "version" } else { "mod" };
        let (path, body) = if emergency {
            if reason != "malware" {
                return Err(invalid("Emergency revocation is for confirmed malware only."));
            }
            if detail.chars().count() < 10 {
                return Err(invalid("Describe the evidence (at least 10 characters)."));
            }
            ("staff/revocations/emergency", json!({ "kind": kind, "ident": ident, "rev": rev, "reason": "malware", "evidence": detail }))
        } else {
            ("staff/revocations", json!({ "kind": kind, "ident": ident, "rev": rev, "reason": reason, "detail": detail }))
        };
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), path)?;
        self.staff_overview()
    }

    /// `kind` is "application" or "version". Returns the refreshed overview.
    /// `scan`: for publishing a version, the reviewer's malware scan of their copy ({tool, verdict, detail}); the server refuses to publish without one.
    pub fn staff_decide(&self, kind: &str, id: &str, approve: bool, message: &str, scan: Option<&Value>) -> Res<Value> {
        let (token, _) = self.require_member()?;
        check_id(id)?;
        if kind == "report" {
            // A report is closed, not approved: "handled" or "dismissed", always with a note (what was done, or why it is fine).
            if message.trim().chars().count() < 3 {
                return Err(invalid(if approve { "Say what was done about the report." } else { "Say why the report is fine." }));
            }
            let body = json!({ "action": if approve { "actioned" } else { "dismissed" }, "note": message.trim() });
            self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), &format!("staff/reports/{id}/resolve"))?;
            return self.staff_overview();
        }
        let base = match kind {
            "application" => "staff/creator-requests",
            "version" => "staff/versions",
            _ => return Err(invalid("Unknown kind of item.")),
        };
        let action = if approve { "approve" } else { "reject" };
        let mut body = json!({ "message": message.trim() });
        if kind == "version" && approve {
            body["scan"] = scan.cloned().ok_or_else(|| invalid("Scan your copy of the pack first (Windows Defender or VirusTotal)."))?;
        }
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), &format!("{base}/{id}/{action}"))?;
        self.staff_overview()
    }

    /// Takes an open report (`take`), so other moderators see who handles it, or hands back one you took.
    pub fn staff_assign_report(&self, id: &str, take: bool) -> Res<Value> {
        let (token, _) = self.require_member()?;
        check_id(id)?;
        self.gateway(ApiRequest::json("POST", String::new(), &json!({ "take": take })).with_token(Some(token)), &format!("staff/reports/{id}/assign"))?;
        self.staff_overview()
    }

    /// Pulls a published version of anyone's mod (admin and up): it stops downloading at once and the creator sees the reason.
    pub fn staff_yank_version(&self, ident: &str, rev: &str, reason: &str) -> Res<()> {
        let (token, _) = self.require_member()?;
        crate::core::require_ident(ident)?;
        super::workshop::check_rev(rev)?;
        let body = json!({ "message": super::workshop::withdraw_reason(reason)? });
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), &format!("staff/mods/{ident}/versions/{rev}/yank"))?;
        Ok(())
    }

    /// Brings back a mod its creator deleted. Logged with the reason.
    pub fn staff_restore_mod(&self, ident: &str, reason: &str) -> Res<()> {
        let (token, _) = self.require_member()?;
        crate::core::require_ident(ident)?;
        let body = json!({ "ident": ident, "reason": super::workshop::withdraw_reason(reason)? });
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), "staff/mods/restore")?;
        Ok(())
    }

    /// Manifest and file list of a version, for the reviewer.
    pub fn staff_version_files(&self, id: &str) -> Res<Value> {
        let (token, _) = self.require_member()?;
        check_id(id)?;
        self.staff_get(&token, &format!("staff/versions/{id}/files"))
    }

    pub fn staff_team(&self) -> Res<Value> {
        let (token, _) = self.require_member()?;
        Ok(self.staff_get(&token, "staff/team")?.get("items").cloned().unwrap_or_else(|| json!([])))
    }

    /// `role` is creator, modder, admin or none. The server decides who may grant what.
    pub fn staff_set_role(&self, handle: &str, role: &str, reason: &str) -> Res<Value> {
        let (token, _) = self.require_member()?;
        let body = json!({ "handle": handle.trim(), "as": role, "reason": reason.trim() });
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), "staff/team")?;
        self.staff_team()
    }

    /// Suspends (or lifts the suspension of) an account. The reason is kept in the audit log.
    pub fn staff_suspend(&self, handle: &str, reason: &str, lift: bool) -> Res<()> {
        let (token, _) = self.require_member()?;
        let body = json!({ "handle": handle.trim(), "reason": reason.trim() });
        let path = if lift { "staff/users/unsuspend" } else { "staff/users/suspend" };
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), path)?;
        Ok(())
    }

    /// Screenshot sets waiting for review, with the repository and commit they were read from.
    pub fn staff_galleries(&self) -> Res<Value> {
        let (token, _) = self.require_member()?;
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), "staff/galleries")?;
        let v: Value = serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))?;
        // The server wraps the list in {items}; the UI wants the list itself.
        Ok(v.get("items").cloned().unwrap_or_else(|| json!([])))
    }

    /// One waiting screenshot as a data address (the reviewer's token is needed, so an <img> could not load it itself).
    pub fn staff_gallery_image(&self, id: &str) -> Res<String> {
        let (token, _) = self.require_member()?;
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(invalid("That is not an image id."));
        }
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), &format!("staff/images/{id}/data"))?;
        super::data_url(&serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))?)
    }

    pub fn staff_gallery_decide(&self, ident: &str, action: &str, message: &str) -> Res<()> {
        let (token, _) = self.require_member()?;
        super::require_ident(ident)?;
        if !matches!(action, "approve" | "reject" | "remove") {
            return Err(invalid("Unknown action."));
        }
        let body = json!({ "ident": ident, "action": action, "message": message.trim() });
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), "staff/galleries/decide")?;
        Ok(())
    }

    /// Marks a mod 18+ or takes the mark off (a reviewer's call, with a reason that goes into the log).
    pub fn staff_mark_adult(&self, ident: &str, adult: bool, reason: &str) -> Res<()> {
        let (token, _) = self.require_member()?;
        super::require_ident(ident)?;
        let body = json!({ "ident": ident, "adult": adult, "reason": reason.trim() });
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), "staff/mods/adult")?;
        Ok(())
    }

    /// Corrects a wrong date of birth. The log records that it happened and why, never the date.
    pub fn staff_fix_birth(&self, handle: &str, year: i32, month: u32, reason: &str) -> Res<()> {
        let (token, _) = self.require_member()?;
        if !(1900..=3000).contains(&year) || !(1..=12).contains(&month) {
            return Err(invalid("Choose the month and the year."));
        }
        let body = json!({ "handle": handle.trim(), "year": year, "month": month, "reason": reason.trim() });
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), "staff/users/birth")?;
        Ok(())
    }

    /// The audit log, newest first. The server shows it to admins and the owner only.
    pub fn staff_log(&self, actor: &str, action: &str, before: &str) -> Res<Value> {
        let (token, _) = self.require_member()?;
        let mut q = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in [("actor", actor), ("action", action), ("before", before)] {
            if !v.trim().is_empty() {
                q.append_pair(k, v.trim());
            }
        }
        let path = format!("staff/log?{}", q.finish());
        Ok(self.staff_get(&token, &path)?.get("items").cloned().unwrap_or_else(|| json!([])))
    }

    /// Where reviewers' copies go.
    fn review_dir(&self) -> PathBuf {
        self.dirs.root.join("review")
    }

    /// Takes a copy of a version's pack (any status) for the reviewer to open, scan and compare. It is saved as a ZIP so any file manager opens it,
    /// checked against the size and SHA-256 the server holds, and never installed or run.
    pub fn staff_download_version(&self, id: &str) -> Res<ReviewCopy> {
        let (token, _) = self.require_member()?;
        check_id(id)?;
        let t = self.staff_get(&token, &format!("staff/versions/{id}/download"))?;
        let (url, want, size) = (t["url"].as_str().unwrap_or_default(), t["sha256"].as_str().unwrap_or_default().to_ascii_lowercase(), t["size"].as_u64().unwrap_or(0));
        // The address is only followed when it is the gateway's own download address.
        let depot = format!("{}/depot/", self.gateway_base()?.as_str().trim_end_matches('/'));
        if !url.starts_with(&depot) || want.len() != 64 || size == 0 || size > MAX_COPY {
            return Err(invalid("The server sent something unexpected."));
        }
        let name: String = format!("{}-{}", t["ident"].as_str().unwrap_or("pack").replace('/', "_"), t["rev"].as_str().unwrap_or("0"))
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' })
            .collect();
        let dir = self.review_dir();
        std::fs::create_dir_all(&dir)?;
        let (part, dest) = (dir.join(format!("{name}.part")), dir.join(format!("{name}.zip")));
        let got = (|| -> Res<(String, u64)> {
            let mut resp = self.deps.http.get(url, 0)?;
            let mut file = std::fs::File::create(&part)?;
            let (mut h, mut buf, mut n) = (Sha256::new(), vec![0u8; 256 * 1024], 0u64);
            loop {
                let k = resp.body.read(&mut buf)?;
                if k == 0 {
                    break;
                }
                n += k as u64;
                if n > MAX_COPY.min(size) {
                    return Err(invalid("The download is larger than the server said."));
                }
                h.update(&buf[..k]);
                file.write_all(&buf[..k])?;
            }
            Ok((hex::encode(h.finalize()), n))
        })();
        let (sum, n) = match got {
            Ok(g) => g,
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                return Err(e);
            }
        };
        if n != size || sum != want {
            let _ = std::fs::remove_file(&part);
            return Err(invalid("The copy does not match the size and checksum the server holds for it, so it was thrown away."));
        }
        let _ = std::fs::remove_file(&dest);
        std::fs::rename(&part, &dest)?;
        Ok(ReviewCopy { path: dest.display().to_string(), sha256: sum, size: n })
    }

    /// Shows a reviewer's copy in the file manager. Only files in the review folder.
    pub fn staff_reveal_copy(&self, raw: &str) -> Res<()> {
        let path = std::path::Path::new(raw.trim()).canonicalize().map_err(|_| invalid("That copy is not there any more."))?;
        let dir = self.review_dir().canonicalize().map_err(|_| invalid("There are no copies yet."))?;
        if !path.starts_with(&dir) || !path.is_file() {
            return Err(invalid("Only copies taken for review can be shown."));
        }
        if cfg!(test) {
            return Ok(());
        }
        #[cfg(windows)]
        let shown = std::process::Command::new("explorer.exe").arg(format!("/select,{}", path.display().to_string().trim_start_matches(r"\\?\"))).spawn();
        #[cfg(not(windows))]
        let shown = std::process::Command::new("xdg-open").arg(&dir).spawn();
        shown.map(|_| ()).map_err(|_| invalid("The file manager could not be opened."))
    }

    /// Opens a web address in the default browser (only https or localhost, see `browser::open`).
    pub fn open_url(&self, url: &str) -> Res<()> {
        browser::open(url)
    }
}

#[cfg(test)]
mod tests {
    use super::check_id;

    #[test]
    fn only_uuid_like_ids_reach_the_url() {
        assert!(check_id("00d3ad1b-c7c2-4453-917b-08b652045e36").is_ok());
        for bad in ["", "../x", "a/b", "a?b=1", "a b", &"a".repeat(65)] {
            assert!(check_id(bad).is_err(), "{bad}");
        }
    }
}
