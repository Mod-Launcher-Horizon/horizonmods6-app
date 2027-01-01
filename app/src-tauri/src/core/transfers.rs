//! Downloads: the hz-wire queue, its event stream turned into UI transfers, and unpacking a finished download.
use super::dto::{Transfer, TransferState as Ui};
use super::{Backend, Res, lock};
use crate::error::{invalid, not_found};
use hz_kernel::AppError;
use hz_vault::{Source, TransferState as Db};
use hz_wire::{Event, Spec, TransferId, TransferState as Wire};
use std::fs::File;
use std::sync::Arc;
use std::time::{Duration, Instant};

const EMIT_EVERY: Duration = Duration::from_millis(150);

/// Prefix of a stored copy set aside while its replacement is unpacked.
const REPLACED: &str = ".old-";

/// Marks the row of an interrupted download that a new one took over.
const CONTINUED: &str = "continued";
/// A download gets another new link only after this time.
const RENEW_AFTER: Duration = Duration::from_secs(5 * 60);

/// Takes what an earlier try at the same version left in the list out of it: one row says what happened to it last.
fn drop_earlier(book: &mut Book, ident: &str, rev: &str) -> Vec<i64> {
    let (gone, kept) = std::mem::take(&mut book.items).into_iter().partition::<Vec<_>, _>(|x| x.ident == ident && x.rev == rev);
    book.items = kept;
    gone.into_iter().map(|x| x.vault_id).collect()
}

fn replaced_path(dir: &std::path::Path) -> std::path::PathBuf {
    dir.with_file_name(format!("{REPLACED}{}", dir.file_name().unwrap_or_default().to_string_lossy()))
}

#[cfg(test)]
thread_local! {
    /// How long `queue_download` waits after submitting, so a test can let the download finish first.
    pub(crate) static AFTER_SUBMIT: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::ZERO) };
}

pub struct Xfer {
    vault_id: i64,
    wire: Option<TransferId>,
    ident: String,
    rev: String,
    sha256: String,
    state: Ui,
    done: u64,
    total: u64,
    speed: u64,
    error: Option<String>,
    sample: Option<(u64, Instant)>,
    /// The person cancelled it, and the worker has not let go of the file yet: that can take as long as a silent server is waited for.
    cancelled: bool,
    /// Asked for again in that time: started as soon as the worker has let go.
    again: Option<Spec>,
}

#[derive(Default)]
pub struct Book {
    items: Vec<Xfer>,
    /// Downloads whose link ran out, while the server is asked for another.
    asking: std::collections::HashSet<i64>,
    /// When a download got its last new link.
    renewed: std::collections::HashMap<i64, Instant>,
    last_emit: Option<Instant>,
}

impl Xfer {
    fn dto(&self) -> Transfer {
        let state = match (self.cancelled, &self.again) {
            (true, None) => Ui::Cancelled,
            (true, Some(_)) => Ui::Queued,
            _ => self.state,
        };
        Transfer {
            id: self.vault_id.to_string(),
            ident: self.ident.clone(),
            rev: self.rev.clone(),
            state,
            bytes_done: self.done,
            bytes_total: self.total,
            bytes_per_sec: if state == Ui::Active { self.speed } else { 0 },
            error: self.error.clone(),
        }
    }

    fn is_open(&self) -> bool {
        matches!(self.state, Ui::Queued | Ui::Active | Ui::Paused | Ui::Verifying)
    }
}

fn db_state(s: Ui) -> Db {
    match s {
        Ui::Queued => Db::Queued,
        Ui::Active | Ui::Verifying => Db::Running,
        Ui::Paused => Db::Paused,
        Ui::Done => Db::Done,
        Ui::Failed => Db::Failed,
        Ui::Cancelled => Db::Cancelled,
    }
}

fn ui_state(s: Db) -> Ui {
    match s {
        Db::Queued => Ui::Queued,
        Db::Running => Ui::Active,
        Db::Paused => Ui::Paused,
        Db::Done => Ui::Done,
        Db::Failed => Ui::Failed,
        Db::Cancelled => Ui::Cancelled,
    }
}

impl Backend {
    /// Earlier sessions: finished ones stay visible; unfinished ones cannot continue (their ticket expired).
    pub(crate) fn load_transfer_history(&self) {
        let rows = self.vault().transfers().unwrap_or_default();
        let mut book = lock(&self.book);
        for r in rows {
            if r.error.as_deref() == Some(CONTINUED) {
                continue; // the download that took over has a row of its own
            }
            let rev = std::path::Path::new(&r.dest).file_stem().and_then(|s| s.to_str()).and_then(|s| s.rsplit_once('@')).map(|(_, rev)| rev.to_owned()).unwrap_or_default();
            drop_earlier(&mut book, r.ident.as_deref().unwrap_or_default(), &rev);
            let mut state = ui_state(r.state);
            let mut error = r.error.clone();
            if matches!(state, Ui::Queued | Ui::Active)
                && let Some(ident) = &r.ident
            {
                lock(&self.unfinished).push((r.id, ident.clone(), rev.clone()));
            }
            if matches!(state, Ui::Queued | Ui::Active | Ui::Paused) {
                state = Ui::Failed;
                error = Some("Interrupted when the app closed. Try again to continue the download.".into());
                let _ = self.vault().update_transfer(r.id, Db::Failed, r.bytes_done, r.bytes_total, error.as_deref());
            }
            book.items.push(Xfer {
                vault_id: r.id,
                wire: None,
                ident: r.ident.unwrap_or_default(),
                rev,
                sha256: String::new(),
                state,
                done: r.bytes_done,
                total: r.bytes_total.unwrap_or(r.bytes_done),
                speed: 0,
                error,
                sample: None,
                cancelled: false,
                again: None,
            });
        }
        self.tidy_downloads(&book);
    }

    fn pack_file(&self, ident: &str, rev: &str) -> std::path::PathBuf {
        self.dirs.downloads.join(format!("{}@{rev}.hzpack", ident.replace('/', "__")))
    }

    /// At start: of the files in the downloads folder only those stay that "Try again" goes on from. One that had arrived whole
    /// when the app closed is among them, and is not downloaded a second time.
    fn tidy_downloads(&self, book: &Book) {
        let wanted: Vec<_> = book.items.iter().filter(|x| x.state == Ui::Failed).map(|x| self.pack_file(&x.ident, &x.rev)).collect();
        for file in std::fs::read_dir(&self.dirs.downloads).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()) {
            let whole = file.extension().is_some_and(|e| e == "hzpack");
            let pack = if whole { file.clone() } else { file.with_extension("") };
            if pack.extension().is_none_or(|e| e != "hzpack") {
                continue; // not one of ours
            }
            let kept = wanted.contains(&pack) && (!whole || std::fs::rename(&file, format!("{}.part", file.display())).is_ok());
            if !kept {
                let _ = std::fs::remove_file(&file);
            }
        }
    }

    /// Goes on with what was downloading when the app closed; the part that is here already is used. What was paused stays
    /// stopped, and one that cannot start keeps its "Try again".
    pub(crate) fn continue_downloads(&self) {
        for (row, ident, rev) in std::mem::take(&mut *lock(&self.unfinished)) {
            // the person may have tried again already
            if lock(&self.book).items.iter().any(|x| x.vault_id != row && x.ident == ident && x.rev == rev) {
                continue;
            }
            if let Err(e) = self.install_from_server(&ident, Some(&rev), false) {
                // a full disk is worth saying instead of "interrupted": trying again will not help by itself
                if e.message.starts_with(NO_SPACE) {
                    let mut book = lock(&self.book);
                    if let Some(x) = book.items.iter_mut().find(|x| x.vault_id == row) {
                        x.error = Some(e.message.clone());
                        let _ = self.vault().update_transfer(row, Db::Failed, x.done, Some(x.total), x.error.as_deref());
                        self.emit_transfers(&mut book, true);
                    }
                }
                continue;
            }
            let mut book = lock(&self.book);
            book.items.retain(|x| x.vault_id != row);
            let _ = self.vault().update_transfer(row, Db::Cancelled, 0, None, Some(CONTINUED));
            self.emit_transfers(&mut book, true);
        }
    }

    pub fn transfers_list(&self) -> Vec<Transfer> {
        lock(&self.book).items.iter().map(Xfer::dto).collect()
    }

    fn emit_transfers(&self, book: &mut Book, force: bool) {
        if !force && book.last_emit.is_some_and(|t| t.elapsed() < EMIT_EVERY) {
            return;
        }
        book.last_emit = Some(Instant::now());
        let all: Vec<Transfer> = book.items.iter().map(Xfer::dto).collect();
        self.emit("transfers", &all);
    }

    /// An automatic update that could not start for lack of room: nobody clicked, so it shows in Transfers. Once per version.
    pub(crate) fn note_no_space(&self, ident: &str, rev: &str, why: &str) {
        let mut book = lock(&self.book);
        if !why.starts_with(NO_SPACE) || book.items.iter().any(|x| x.ident == ident && x.rev == rev) {
            return;
        }
        // the same file name a download would have: the version is read back from it at the next start
        let dest = self.pack_file(ident, rev);
        let Ok(row) = self.vault().add_transfer("", &dest.display().to_string(), Some(ident), self.now()) else { return };
        let _ = self.vault().update_transfer(row.id, Db::Failed, 0, Some(0), Some(why));
        book.items.push(Xfer {
            vault_id: row.id,
            wire: None,
            ident: ident.to_owned(),
            rev: rev.to_owned(),
            sha256: String::new(),
            state: Ui::Failed,
            done: 0,
            total: 0,
            speed: 0,
            error: Some(why.to_owned()),
            sample: None,
            cancelled: false,
            again: None,
        });
        self.emit_transfers(&mut book, true);
    }

    pub(crate) fn queue_download(&self, ident: &str, rev: &str, url: &str, size: u64, sha256: &str) -> Res<Transfer> {
        // Held until the transfer is in the book: two clicks at once must not download to one file, and a worker starts at once
        // while on_wire_event drops an event whose transfer is not in the book yet.
        let mut book = lock(&self.book);
        let dest = self.pack_file(ident, rev);
        let spec = Spec { url: url.to_owned(), dest: dest.clone(), size, sha256: sha256.to_owned() };
        if let Some(open) = book.items.iter_mut().find(|x| x.ident == ident && x.rev == rev && x.is_open()) {
            if open.cancelled {
                open.again = Some(spec);
                let _ = self.vault().update_transfer(open.vault_id, Db::Queued, 0, Some(size), None);
            }
            let dto = open.dto();
            self.emit_transfers(&mut book, true);
            return Ok(dto);
        }
        // said before the download rather than in the middle of it; a disk that can't be asked is not held against anyone
        let have = std::fs::metadata(format!("{}.part", dest.display())).map_or(0, |m| m.len());
        // what the downloads already queued will still take is not free for this one
        let owed: u64 = book.items.iter().filter(|x| x.is_open()).map(|x| x.total.saturating_sub(x.done).saturating_add(x.total.saturating_mul(2))).fold(0, u64::saturating_add);
        if let Some(why) = fs4::available_space(&self.dirs.downloads).ok().and_then(|free| short_of_space(free, size, have, owed)) {
            return Err(invalid(why));
        }
        let row = self.vault().add_transfer(url, &dest.display().to_string(), Some(ident), self.now())?;
        for earlier in drop_earlier(&mut book, ident, rev) {
            let _ = self.vault().update_transfer(earlier, Db::Cancelled, 0, None, Some(CONTINUED));
        }
        let wire = self.queue.submit(spec);
        #[cfg(test)]
        std::thread::sleep(AFTER_SUBMIT.get());
        let x = Xfer {
            vault_id: row.id,
            wire: Some(wire),
            ident: ident.to_owned(),
            rev: rev.to_owned(),
            sha256: sha256.to_owned(),
            state: Ui::Queued,
            done: 0,
            total: size,
            speed: 0,
            error: None,
            sample: None,
            cancelled: false,
            again: None,
        };
        let dto = x.dto();
        book.items.push(x);
        self.emit_transfers(&mut book, true);
        Ok(dto)
    }

    /// Runs on the pump thread for every queue event; unpacking happens on its own thread.
    pub(crate) fn on_wire_event(self: &Arc<Self>, ev: Event) {
        let (mut finish, mut renew) = (None, None);
        {
            let mut guard = lock(&self.book);
            let book = &mut *guard;
            let Some(x) = book.items.iter_mut().find(|x| x.wire == Some(ev.id)) else { return };
            let before = x.state;
            let st = &ev.status;
            x.done = st.done;
            x.total = st.total.max(x.total);
            x.state = match st.state {
                Wire::Queued => Ui::Queued,
                Wire::Running => Ui::Active,
                Wire::Paused => Ui::Paused,
                Wire::Done => Ui::Verifying,
                Wire::Failed => Ui::Failed,
                Wire::Cancelled => Ui::Cancelled,
            };
            x.error = st.error.clone();
            // A link lasts ten minutes; a pause, a PC asleep or a long list of downloads before this one takes longer. One that is
            // refused soon after it was made is a real no.
            if x.state == Ui::Failed && !x.cancelled && x.error.as_deref() == Some(hz_wire::LINK_RAN_OUT) && book.renewed.get(&x.vault_id).is_none_or(|t| t.elapsed() > RENEW_AFTER) {
                (x.state, x.error) = (Ui::Queued, None);
                book.asking.insert(x.vault_id);
                renew = Some((x.vault_id, x.ident.clone(), x.rev.clone()));
            }
            if x.cancelled && x.again.is_none() && x.state == Ui::Failed {
                (x.state, x.error) = (Ui::Cancelled, None);
            }
            if x.cancelled && x.again.is_none() && x.state == Ui::Verifying {
                // finished before it could stop: the person does not want it all the same
                let _ = std::fs::remove_file(self.pack_file(&x.ident, &x.rev));
                x.state = Ui::Cancelled;
            }
            if !x.is_open() || x.state == Ui::Verifying {
                x.cancelled = false; // it stopped, or is wanted again
                if let Some(spec) = x.again.take().filter(|_| !x.is_open()) {
                    (x.state, x.done, x.total, x.error, x.sample) = (Ui::Queued, 0, spec.size, None, None);
                    x.sha256 = spec.sha256.clone();
                    x.wire = Some(self.queue.submit(spec));
                }
            }
            let now = Instant::now();
            if let Some((d0, t0)) = x.sample {
                let dt = now.duration_since(t0).as_secs_f64();
                if dt >= 0.25 {
                    let inst = (x.done.saturating_sub(d0) as f64 / dt) as u64;
                    x.speed = (x.speed + inst) / 2;
                    x.sample = Some((x.done, now));
                }
            } else {
                x.sample = Some((x.done, now));
            }
            let changed = before != x.state;
            if changed && !x.cancelled {
                let _ = self.vault().update_transfer(x.vault_id, db_state(x.state), x.done, Some(x.total), x.error.as_deref());
            }
            if changed && x.state == Ui::Verifying {
                finish = Some(x.vault_id);
            }
            self.emit_transfers(book, changed);
        }
        let me = Arc::clone(self);
        if let Some(id) = finish {
            std::thread::spawn(move || me.finish_download(id));
        } else if let Some((id, ident, rev)) = renew {
            std::thread::spawn(move || me.renew_link(id, &ident, &rev));
        }
    }

    /// Goes on with a download whose link ran out: the same row, and the part that is here already.
    fn renew_link(&self, vault_id: i64, ident: &str, rev: &str) {
        let link = self.download_link(ident, rev, true);
        let mut book = lock(&self.book);
        if !book.asking.remove(&vault_id) {
            return; // cancelled meanwhile
        }
        book.renewed.insert(vault_id, Instant::now());
        let Some(x) = book.items.iter_mut().find(|x| x.vault_id == vault_id) else { return };
        match link {
            Ok(l) => {
                x.sha256.clone_from(&l.sha256);
                x.wire = Some(self.queue.submit(Spec { url: l.url, dest: self.pack_file(ident, rev), size: l.size, sha256: l.sha256 }));
            }
            Err(e) => {
                (x.state, x.error) = (Ui::Failed, Some(crate::error::user_message(&e)));
                let _ = self.vault().update_transfer(vault_id, Db::Failed, x.done, Some(x.total), x.error.as_deref());
            }
        }
        self.emit_transfers(&mut book, true);
    }

    fn finish_download(&self, vault_id: i64) {
        let outcome = self.unpack_replacing(vault_id);
        let mut book = lock(&self.book);
        let Some(x) = book.items.iter_mut().find(|x| x.vault_id == vault_id) else { return };
        match outcome {
            Ok(()) => x.state = Ui::Done,
            Err(e) => {
                x.state = Ui::Failed;
                x.error = Some(crate::error::user_message(&e));
            }
        }
        let _ = self.vault().update_transfer(vault_id, db_state(x.state), x.done, Some(x.total), x.error.as_deref());
        self.emit_transfers(&mut book, true);
    }

    /// Unpacks a finished download. A stored copy of the same version (a Repair) is set aside first, and put back when the
    /// new one is refused for any reason.
    fn unpack_replacing(&self, vault_id: i64) -> Res<()> {
        let dir = {
            let book = lock(&self.book);
            let x = book.items.iter().find(|x| x.vault_id == vault_id).ok_or_else(|| not_found("transfer"))?;
            self.staged_dir(&x.ident, &x.rev)
        };
        let aside = replaced_path(&dir);
        if dir.is_dir() {
            let _ = std::fs::remove_dir_all(&aside);
            std::fs::rename(&dir, &aside).map_err(|_| invalid("The files HorizonMods keeps for this mod are in use, so they were not replaced. Close the game and anything that uses them, then try again."))?;
        }
        let result = self.unpack_download(vault_id);
        if aside.is_dir() {
            if result.is_ok() {
                let _ = std::fs::remove_dir_all(&aside);
            } else {
                let _ = std::fs::remove_dir_all(&dir);
                let _ = std::fs::rename(&aside, &dir);
            }
        }
        result
    }

    /// At start: a copy that was set aside when the app stopped in the middle of `unpack_replacing` goes back, unless the new
    /// one had already taken its place.
    pub(crate) fn recover_replaced(&self) {
        for e in std::fs::read_dir(&self.dirs.staging).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(original) = name.strip_prefix(REPLACED) else { continue };
            let dir = self.dirs.staging.join(original);
            if dir.is_dir() {
                let _ = std::fs::remove_dir_all(e.path());
            } else {
                let _ = std::fs::rename(e.path(), dir);
            }
        }
    }

    /// The pack must be exactly the mod and version we asked for, and pass the full manifest check.
    fn unpack_download(&self, vault_id: i64) -> Res<()> {
        let (ident, rev, sha) = {
            let book = lock(&self.book);
            let x = book.items.iter().find(|x| x.vault_id == vault_id).ok_or_else(|| not_found("transfer"))?;
            (x.ident.clone(), x.rev.clone(), x.sha256.clone())
        };
        let row = self.vault().transfer(vault_id)?;
        let path = std::path::PathBuf::from(&row.dest);
        let result = (|| {
            let manifest = read_accepted_manifest(&path)?;
            if manifest.ident != ident || manifest.rev != rev {
                return Err(invalid(format!("The downloaded file is {}@{}, not {ident}@{rev}.", manifest.ident, manifest.rev)));
            }
            // A copy of this version installed from a file (or changed on disk) would be reused by stage() and then fail
            // the check below, so the genuine release could never be installed. The download replaces it.
            let release = self.index_release(&ident, &rev)?;
            let old = self.staged_dir(&ident, &rev);
            if let Some(r) = &release
                && old.is_dir()
                && !matches!(hz_index::check_release(&old, r), Ok(Ok(())))
            {
                std::fs::remove_dir_all(&old)?;
            }
            let staged = hz_apply::stage(&path, &self.dirs.staging, Some(&sha))?;
            if let Some(release) = release {
                self.check_staged_against_index(&staged.dir, &release)?;
            }
            self.remember_pack_sha(&ident, &rev, &sha);
            let _ = self.set_kv(&super::index::code_changed_key(&ident, &rev), "0"); // a fresh reviewed copy
            self.register_installed(&staged, Source::Platform, std::fs::metadata(&path)?.len())?;
            // the new version is in: a failed clean-up of old ones only costs disk space
            let _ = self.prune_old_revs(&ident, &rev);
            Ok(())
        })();
        let _ = std::fs::remove_file(&path);
        result
    }

    fn with_transfer(&self, id: &str, f: impl FnOnce(&hz_wire::Queue, TransferId)) -> Res<()> {
        let vault_id: i64 = id.parse().map_err(|_| not_found("No such transfer."))?;
        let wire = lock(&self.book).items.iter().find(|x| x.vault_id == vault_id).ok_or_else(|| not_found("No such transfer."))?.wire;
        f(&self.queue, wire.ok_or_else(|| invalid("That transfer is from an earlier session. Install the mod again."))?);
        Ok(())
    }

    pub fn transfer_pause(&self, id: &str) -> Res<()> {
        let starts_again = |b: &Book| b.items.iter().any(|x| x.vault_id.to_string() == id && (x.again.is_some() || b.asking.contains(&x.vault_id)));
        if starts_again(&lock(&self.book)) {
            return Err(invalid("This download starts again in a moment. Pause it once it runs."));
        }
        self.with_transfer(id, |q, w| q.pause(w))
    }

    pub fn transfer_resume(&self, id: &str) -> Res<()> {
        self.with_transfer(id, |q, w| q.resume(w))
    }

    pub fn transfer_cancel(&self, id: &str) -> Res<()> {
        if lock(&self.book).items.iter().any(|x| x.vault_id.to_string() == id && x.state == Ui::Verifying) {
            return Err(invalid("This mod has arrived and is being put in your library right now, so it can't be cancelled. Uninstall it in a moment if you don't want it."));
        }
        self.with_transfer(id, |q, w| q.cancel(w))?;
        // Said at once, and written down: closed before the worker notices, the app must not go on with it at the next start.
        let mut guard = lock(&self.book);
        let book = &mut *guard;
        if let Some(x) = book.items.iter_mut().find(|x| x.vault_id.to_string() == id && matches!(x.state, Ui::Queued | Ui::Active | Ui::Paused)) {
            (x.cancelled, x.again) = (true, None);
            if book.asking.remove(&x.vault_id) {
                // no worker has it, so none will say that it let go
                (x.cancelled, x.state) = (false, Ui::Cancelled);
                let _ = std::fs::remove_file(format!("{}.part", self.pack_file(&x.ident, &x.rev).display()));
            }
            let _ = self.vault().update_transfer(x.vault_id, Db::Cancelled, x.done, Some(x.total), None);
            self.emit_transfers(book, true);
        }
        Ok(())
    }

    /// For a mod that is being uninstalled: an update still on its way would bring it back.
    pub(crate) fn stop_downloads_of(&self, ident: &str) -> Res<()> {
        let running: Vec<(String, Ui)> = lock(&self.book).items.iter().filter(|x| x.ident == ident && matches!(x.state, Ui::Queued | Ui::Active | Ui::Paused | Ui::Verifying)).map(|x| (x.vault_id.to_string(), x.state)).collect();
        if running.iter().any(|(_, state)| *state == Ui::Verifying) {
            return Err(invalid(format!("A new version of {ident} is being unpacked right now. Uninstall it again in a moment.")));
        }
        running.iter().try_for_each(|(id, _)| self.transfer_cancel(id))
    }
}

/// For a pack that was accepted before: installed here, or handed out by the server. The name packs give the game has changed
/// once, and a published pack never changes, so another name does not make it damaged. New packs have to use the current one.
pub(crate) fn validate_accepted(mut pack: serde_json::Value) -> Result<hz_pack::PackManifest, Vec<hz_pack::PackIssue>> {
    if let Some(game) = pack.pointer_mut("/target/game").filter(|g| g.is_string()) {
        *game = "horizon".into();
    }
    hz_pack::validate(&pack)
}

/// Like `read_pack_manifest`, for a download from the server.
fn read_accepted_manifest(path: &std::path::Path) -> Result<hz_pack::PackManifest, AppError> {
    match hz_pack::read_manifest_json(File::open(path)?).ok().and_then(|v| validate_accepted(v).ok()) {
        Some(m) => Ok(m),
        None => read_pack_manifest(path), // says what is wrong
    }
}

/// Full `pack.json` validation of a `.hzpack` on disk (the stage step only reads what it needs to deploy).
pub(crate) fn read_pack_manifest(path: &std::path::Path) -> Result<hz_pack::PackManifest, AppError> {
    let file = File::open(path)?;
    hz_pack::read_manifest(file).map_err(|e| match e.context.get("issues") {
        Some(codes) => invalid(format!("This pack's pack.json has problems ({codes}).")),
        // serde's own words ("key must be a string at line 1 column 3") mean nothing to a player
        None if looks_like_json_error(&e.message) => invalid(format!("This pack's pack.json is not valid JSON, so the pack can't be read ({}). Ask its creator for a fixed file.", e.message)),
        None => e,
    })
}

/// serde_json's messages end with "at line N column M".
fn looks_like_json_error(msg: &str) -> bool {
    msg.contains(" at line ") && msg.contains(" column ")
}

const NO_SPACE: &str = "Not enough free disk space";

/// Room for the download, the unpacked mod and a little to spare. `Some`: what to tell the player when there is less.
/// `have`: what an earlier try left on the disk, which the free space no longer counts.
fn short_of_space(free: u64, size: u64, have: u64, owed: u64) -> Option<String> {
    const SPARE: u64 = 100 * 1024 * 1024;
    let need = size.saturating_mul(3).saturating_add(SPARE).saturating_sub(have.min(size));
    let queued = if owed > 0 { format!(" The downloads already queued need about {} MB of that.", owed >> 20) } else { String::new() };
    (free.saturating_sub(owed) < need).then(|| format!("{NO_SPACE}: this mod needs about {} MB, and {} MB is free.{queued}", need >> 20, free >> 20))
}

#[cfg(test)]
mod space_tests {
    use super::short_of_space;

    #[test]
    fn a_full_disk_is_said_before_the_download() {
        assert_eq!(short_of_space(500 << 20, 75 << 20, 0, 0), None);
        assert!(short_of_space(200 << 20, 75 << 20, 0, 0).unwrap().contains("needs about 325 MB, and 200 MB is free"));
        assert!(short_of_space(0, u64::MAX, 0, 0).is_some());
        assert!(short_of_space(500 << 20, 75 << 20, 0, 400 << 20).unwrap().contains("500 MB is free. The downloads already queued need about 400 MB"));
        assert_eq!(short_of_space(260 << 20, 75 << 20, 70 << 20, 0), None, "what is already here is not asked for twice");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_pack_whose_pack_json_is_not_json_is_described_in_plain_words() {
        let t = tempfile::tempdir().unwrap();
        let pack = t.path().join("broken.hzpack");
        let mut w = zip::ZipWriter::new(File::create(&pack).unwrap());
        w.start_file("pack.json", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b"{ident: 'ann/broken',").unwrap();
        w.finish().unwrap();
        let err = read_pack_manifest(&pack).unwrap_err().to_string();
        assert!(err.contains("is not valid JSON") && err.contains("Ask its creator"), "{err}");
    }

    #[test]
    fn only_serde_style_messages_count_as_json_errors() {
        assert!(looks_like_json_error("key must be a string at line 1 column 2"));
        assert!(!looks_like_json_error("pack.json is missing"));
    }
}
