//! The launcher's side of the core API (<https://github.com/Mod-Launcher-Horizon/horizonmods6-core-api>, `CORE-API.md`).
//!
//! A core is a program that runs the game. It is somebody else's, often under a licence of its own such as the GPL, so it stays
//! a separate program: this file reads the `horizon-core.json` of its package, starts it, and exchanges JSON files with it. No
//! code of a core, and none of the helper crate cores use, belongs in the launcher.
use super::launcher::Launcher;
use super::{Backend, Res};
use crate::error::invalid;
use hz_apply::PlanMod;
use hz_locate::LaunchPlan;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

const API: u32 = 1;
pub(crate) const FILE: &str = "horizon-core.json";
const REQUEST_VAR: &str = "HORIZON_CORE_REQUEST";
const COMMAND: &str = "horizon-core";
const CHECK_WAIT: Duration = Duration::from_secs(20);
const MAX_FILE: u64 = 64 * 1024;
const MAX_EVENTS: u64 = 1024 * 1024;

#[derive(Deserialize)]
struct Manifest {
    id: String,
    name: String,
    engine: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    features: Vec<String>,
    plugin_types: Option<Vec<String>>,
    family: Option<String>,
    start: Option<Start>,
}

#[derive(Deserialize)]
struct Start {
    program: String,
    #[serde(default)]
    args: Vec<String>,
}

/// A core as its package describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Core {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The program whose process runs the game.
    pub engine: PathBuf,
    /// The engine loads the plugins of the request itself.
    pub plugins: bool,
    /// The endings of the files it can load as plugins, lower case and without the dot.
    pub plugin_types: Vec<String>,
    pub family: String,
    /// The core's own launcher and its arguments, started in place of the engine.
    pub start: Option<(PathBuf, Vec<String>)>,
}

/// Lower-case letters, digits and `-`: it names a folder of ours.
fn is_id(s: &str) -> bool {
    (1..=60).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-') && !s.starts_with('-') && !s.ends_with('-')
}

/// A file inside the package. The path must not lead out of it.
fn inside(package: &Path, rel: &str) -> Res<PathBuf> {
    let path = Path::new(rel);
    if rel.contains(['\\', ':']) || path.components().next().is_none() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(invalid(format!("{FILE} names {rel:?}, which is not a path inside the core's folder.")));
    }
    let full = package.join(path);
    if full.is_file() { Ok(full) } else { Err(invalid(format!("{FILE} names {rel}, which is not in the core's folder."))) }
}

/// Reads at most `max` bytes, so a file somebody else writes cannot fill the memory.
fn read_up_to(path: &Path, max: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    std::fs::File::open(path)?.take(max).read_to_end(&mut out)?;
    Ok(out)
}

/// The same, but of a longer file the first and the last half: how the plugins loaded is told early, why the game ended last.
fn read_ends(path: &Path, max: u64) -> std::io::Result<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len <= max {
        return read_up_to(path, max);
    }
    let mut out = Vec::new();
    file.by_ref().take(max / 2).read_to_end(&mut out)?;
    out.push(b'\n'); // the two lines cut here are no JSON and are passed over
    file.seek(SeekFrom::Start(len - max / 2))?;
    file.take(max / 2).read_to_end(&mut out)?;
    Ok(out)
}

/// What a core wrote, as text. Some programs put a byte order mark before UTF-8, or write a word in the letters of the Windows
/// code page: that costs the letter, never the rest of what it says.
fn text_of(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
}

/// The core in this folder; None when the folder does not say it is one. Nothing is started.
pub(crate) fn read(package: &Path) -> Res<Option<Core>> {
    let file = package.join(FILE);
    if !file.is_file() {
        return Ok(None);
    }
    let bad = |e: serde_json::Error| invalid(format!("{} is not understood: {e}", file.display()));
    let value: serde_json::Value = serde_json::from_str(&text_of(&read_up_to(&file, MAX_FILE)?)).map_err(bad)?;
    if value["api"].as_u64() != Some(API.into()) {
        let what = if value["api"].as_u64() > Some(API.into()) { "Update HorizonMods to use it." } else { "Get a newer version of the core." };
        return Err(invalid(format!("This core was made for another version of HorizonMods (core API {}, this one speaks {API}). {what}", value["api"])));
    }
    let m: Manifest = serde_json::from_value(value).map_err(bad)?;
    let family = m.family.unwrap_or_else(|| m.id.clone());
    if !is_id(&m.id) || !is_id(&family) || m.name.trim().is_empty() || m.name.chars().count() > 60 {
        return Err(invalid(format!("{} has no usable id and name.", file.display())));
    }
    let start = m.start.map(|s| Ok::<_, hz_kernel::AppError>((inside(package, &s.program)?, s.args))).transpose()?;
    Ok(Some(Core {
        engine: inside(package, &m.engine)?,
        plugins: m.features.iter().any(|f| f == "plugins"),
        plugin_types: m.plugin_types.map_or_else(|| super::plugin_loader::WINDOWS_PLUGINS.map(str::to_owned).to_vec(), |t| t.iter().map(|t| t.trim_start_matches('.').to_ascii_lowercase()).collect()),
        name: m.name.trim().to_owned(),
        version: m.version.trim().to_owned(),
        id: m.id,
        family,
        start,
    }))
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// The core the person's launcher belongs to: what it starts is the engine or the own launcher of the package it lies in.
pub(crate) fn of(launcher: &Launcher) -> Option<Core> {
    find(launcher).ok().flatten()
}

/// The same, or why the core's file beside the program cannot be used: started without its request, a core does nothing useful.
pub(crate) fn find(launcher: &Launcher) -> Res<Option<Core>> {
    let Some(started) = launcher.started() else { return Ok(None) };
    let mut unusable = None;
    for dir in started.ancestors().skip(1).take(3) {
        match read(dir) {
            Ok(Some(c)) if same_file(&started, &c.engine) || c.start.as_ref().is_some_and(|(p, _)| same_file(&started, p)) => return Ok(Some(c)),
            Ok(_) => {}
            Err(e) => unusable = unusable.or(Some(e)),
        }
    }
    unusable.map_or(Ok(None), Err)
}

fn quoted(arg: &str) -> Res<String> {
    if arg.contains('"') {
        return Err(invalid(format!("{FILE} has an argument with a quotation mark, which cannot be passed on.")));
    }
    Ok(if arg.is_empty() || arg.contains(char::is_whitespace) { format!("\"{arg}\"") } else { arg.to_owned() })
}

impl Core {
    /// The program and arguments that run the game through this core.
    pub(crate) fn command(&self) -> Res<(PathBuf, String)> {
        let Some((program, args)) = &self.start else { return Ok((self.engine.clone(), format!("{COMMAND} run"))) };
        let args = args.iter().map(|a| quoted(a)).collect::<Res<Vec<_>>>()?.join(" ");
        if program.extension().is_some_and(|e| e.eq_ignore_ascii_case("ps1")) {
            let (shell, script) = super::port_install::powershell(program);
            return Ok((shell, format!("{script} {args}").trim_end().to_owned()));
        }
        Ok((program.clone(), args))
    }

    /// The engine's file name, by which its process is recognised.
    pub(crate) fn engine_name(&self) -> String {
        self.engine.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }
}

/// What the core reported while it ran.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Report {
    pub loaded: Vec<String>,
    /// Mod and reason.
    pub failed: Vec<(String, String)>,
    /// The copy of the game that ran.
    pub started: Option<PathBuf>,
    pub error: Option<String>,
    /// The newest word on what the core is doing.
    pub status: Option<String>,
    /// The mod whose plugin was being loaded when the last line was written.
    pub loading: Option<String>,
}

impl Report {
    /// How the mods went, in one or two sentences; empty when the core said nothing about any.
    pub(crate) fn summary(&self, core: &str) -> String {
        // a mod with several plugins counts once, and as failed when one of them failed
        let failed: BTreeSet<&str> = self.failed.iter().map(|(id, _)| id.as_str()).collect();
        let loaded = self.loaded.iter().map(String::as_str).collect::<BTreeSet<_>>().difference(&failed).count();
        let all = loaded + failed.len();
        match (all, self.failed.first()) {
            (0, _) => String::new(),
            (_, None) => format!("{core} loaded {loaded} of {all} mod{}.", if all == 1 { "" } else { "s" }),
            (_, Some((id, why))) => format!("{core} loaded {loaded} of {all} mod{}. {id} did not load: {why}", if all == 1 { "" } else { "s" }),
        }
    }
}

/// What a core answers to a check when the game can run.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Ready {
    /// The folder it keeps the saves in.
    pub saves: Option<PathBuf>,
}

/// Text a core wrote, cut to a length that fits a message.
fn short(v: &serde_json::Value) -> String {
    v.as_str().unwrap_or("no reason given").chars().filter(|c| !c.is_control()).take(400).collect()
}

fn read_report(text: &[u8]) -> Report {
    let mut r = Report::default();
    for e in text.split(|b| *b == b'\n').filter_map(|l| serde_json::from_str::<serde_json::Value>(&text_of(l)).ok()) {
        if e["event"] == "plugin" {
            r.loading = None;
        }
        match e["event"].as_str() {
            Some("plugin") if e["ok"].as_bool() == Some(false) => r.failed.push((short(&e["mod"]), short(&e["error"]))),
            Some("plugin") if e["ok"].as_bool() == Some(true) => r.loaded.push(short(&e["mod"])),
            Some("started") => r.started = e["game"].as_str().map(PathBuf::from),
            Some("loading") => r.loading = Some(short(&e["mod"])),
            Some("status") => r.status = Some(short(&e["message"])),
            Some("error") => r.error = Some(short(&e["message"])),
            _ => {}
        }
    }
    r
}

/// Reads the answer to a check, the last line of what the engine printed: the problems, none when the game can run,
/// and what else it says.
fn read_answer(name: &str, out: &[u8]) -> Res<(Vec<String>, Ready)> {
    let line = out.trim_ascii_end().rsplit(|b| *b == b'\n').next().unwrap_or_default();
    let v: serde_json::Value = serde_json::from_str(&text_of(line)).map_err(|_| invalid(format!("{name} did not answer HorizonMods, so the game was not started. Install the core again, or a newer version of it.")))?;
    let mut problems: Vec<String> = v["problems"].as_array().into_iter().flatten().take(10).map(short).collect();
    match v["ok"].as_bool() {
        Some(true) => problems.clear(),
        _ if problems.is_empty() => problems.push("It gave no reason.".to_owned()),
        _ => {}
    }
    Ok((problems, Ready { saves: v["saves"].as_str().map(PathBuf::from) }))
}

impl Backend {
    fn core_dir(&self) -> PathBuf {
        self.dirs.root.join("core")
    }

    /// Writes the request for this launch, with an empty events file, and returns the request's path.
    pub(crate) fn core_request(&self, game: &hz_locate::GameInstall, plugins: &[(String, PathBuf)]) -> Res<PathBuf> {
        let dir = self.core_dir();
        std::fs::create_dir_all(&dir)?;
        let (request, events) = (dir.join("request.json"), dir.join("events.jsonl"));
        std::fs::write(&events, b"")?;
        let plugins: Vec<_> = plugins.iter().map(|(m, f)| serde_json::json!({ "mod": m, "file": f })).collect();
        let body = serde_json::json!({ "api": API, "game": { "dir": game.root, "exe": game.exe }, "plugins": plugins, "events": events });
        std::fs::write(&request, serde_json::to_vec_pretty(&body).map_err(|e| invalid(e.to_string()))?)?;
        Ok(request)
    }

    /// Asks the core whether it can run the game here, before anything in the game folder changes.
    pub(crate) fn core_check(&self, core: &Core, request: &Path) -> Res<Ready> {
        let plan = with_request(LaunchPlan::standalone(core.engine.clone(), vec![COMMAND.into(), "check".into()]), request);
        let out = self.deps.spawner.ask(&plan, CHECK_WAIT).map_err(|e| invalid(format!("{} could not be asked whether it can run the game: {}", core.name, hz_kernel::io_message(&e))))?;
        let (problems, ready) = read_answer(&core.name, &out)?;
        if problems.is_empty() { Ok(ready) } else { Err(invalid(format!("{} cannot run the game. {}", core.name, problems.join(" ")))) }
    }

    /// The plugins of the switched-on mods the core can load, as the request lists them. The person hears of mods whose plugins
    /// are all of another kind: a mod made for Windows does nothing in a Linux core.
    pub(crate) fn core_plugins(&self, core: &Core, game: &Path, mods: &[PlanMod]) -> Res<Vec<(String, PathBuf)>> {
        let plan = hz_apply::plan_in(game, mods)?;
        let (fit, other): (Vec<_>, Vec<_>) = super::plugin_loader::plugin_files(mods, &plan).into_iter().partition(|p| p.is_one_of(&core.plugin_types));
        let mut left: Vec<&str> = other.iter().map(|p| p.ident.as_str()).filter(|id| !fit.iter().any(|p| p.ident == *id)).collect();
        left.dedup();
        if !left.is_empty() {
            let kinds = core.plugin_types.iter().map(|t| format!(".{t}")).collect::<Vec<_>>().join(" and ");
            self.notice("loader", &format!("{} loads only {kinds} plugins, so these mods will not work with it: {}. Look for a version made for {}, or switch them off.", core.name, left.join(", "), core.name));
        }
        Ok(fit.into_iter().map(|p| (p.ident, p.dest.split('/').fold(game.to_path_buf(), |d, part| d.join(part)))).collect())
    }

    /// What the core has reported so far.
    pub(crate) fn core_report(&self) -> Report {
        read_report(&read_ends(&self.core_dir().join("events.jsonl"), MAX_EVENTS).unwrap_or_default())
    }

    /// Tells the person what the core reported. Returns why the game never started, if the core said so.
    pub(crate) fn core_tell(&self, core: &Core, report: &Report) -> Option<String> {
        for (id, why) in &report.failed {
            self.notice("loader", &format!("{} could not load the plugin of {id}: {why}", core.name));
        }
        if let (Some(ran), Ok(install)) = (&report.started, self.active_install())
            && !same_file(ran, &install.raw.exe)
        {
            // a path with a letter that could not be read says nothing about which folder it was
            if !ran.to_string_lossy().contains(char::REPLACEMENT_CHARACTER) {
                self.notice("loader", &format!("{} ran the game from {}, but your mods are in {}. Choose the same folder in both.", core.name, ran.display(), install.raw.root.display()));
            }
        }
        report.error.as_ref().filter(|_| report.started.is_none()).map(|why| format!("{} could not start the game. {why}", core.name))
    }
}

/// Every program started with this plan, and what it starts itself, can find the request.
pub(crate) fn with_request(plan: LaunchPlan, request: &Path) -> LaunchPlan {
    plan.with_env(REQUEST_VAR, &request.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(manifest: &str) -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join("bin")).unwrap();
        for f in ["bin/engine.exe", "Own.exe", "bin/play.ps1"] {
            std::fs::write(t.path().join(f), b"x").unwrap();
        }
        std::fs::write(t.path().join(FILE), manifest).unwrap();
        t
    }
    const PLAIN: &str = r#"{"api":1,"id":"some-core","name":"Some core","engine":"bin/engine.exe","features":["plugins","later"],"new":1}"#;

    #[test]
    fn a_package_is_read_without_starting_it_and_must_stay_inside_its_folder() {
        let t = package(PLAIN);
        let core = read(t.path()).unwrap().unwrap();
        assert_eq!((core.id.as_str(), core.family.as_str(), core.plugins, core.engine_name().as_str()), ("some-core", "some-core", true, "engine.exe"));
        assert_eq!(core.command().unwrap(), (t.path().join("bin/engine.exe"), "horizon-core run".to_owned()));
        assert_eq!(read(&t.path().join("bin")).unwrap(), None);

        for (from, to) in [("bin/engine.exe", "../engine.exe"), ("bin/engine.exe", "C:/Windows/notepad.exe"), ("bin/engine.exe", "/etc/passwd"), ("bin/engine.exe", ""), ("bin/engine.exe", "bin/missing.exe"), ("some-core", "../x"), ("some-core", "Some Core"), ("\"api\":1", "\"api\":2"), ("Some core", " ")] {
            let t = package(&PLAIN.replace(from, to));
            assert!(read(t.path()).is_err(), "{to}");
        }
    }

    #[test]
    fn the_package_of_pengvin_core_is_one_this_launcher_takes() {
        let t = package(include_str!("../../../crates/hz-pengvin/package/horizon-core.json"));
        std::fs::write(t.path().join("pengvin-core"), b"x").unwrap();
        let core = read(t.path()).unwrap().unwrap();
        // the name mods made for this port use (`requires.ports`)
        assert_eq!((core.id.as_str(), core.family.as_str()), ("pengvin", "pengvin"));
        assert!(core.plugins && core.plugin_types == ["so"]);
        assert_eq!(core.command().unwrap(), (t.path().join("pengvin-core"), "horizon-core run".to_owned()));
    }

    #[test]
    fn a_cores_own_launcher_or_script_is_started_in_place_of_its_engine() {
        let with = |start: &str| package(&PLAIN.replace("\"new\":1", &format!("\"family\":\"larp\",\"start\":{start}")));
        let t = with(r#"{"program":"Own.exe","args":["--play","a b"]}"#);
        let core = read(t.path()).unwrap().unwrap();
        assert_eq!(core.family, "larp");
        assert_eq!(core.command().unwrap(), (t.path().join("Own.exe"), "--play \"a b\"".to_owned()));

        let t = with(r#"{"program":"bin/play.ps1"}"#);
        let core = read(t.path()).unwrap().unwrap();
        let (exe, args) = core.command().unwrap();
        assert!(exe.ends_with("powershell.exe") && args.ends_with("play.ps1\""), "{args}");
        let launcher = Launcher { exe: exe.display().to_string(), args, standalone: true };
        assert_eq!(of(&launcher), Some(core), "found again through the script");
        assert!(read(with(r#"{"program":"Own.exe","args":["\""]}"#).path()).unwrap().unwrap().command().is_err());
    }

    #[test]
    fn the_core_is_found_from_what_the_launcher_starts_and_from_nothing_else_near_it() {
        let t = package(PLAIN);
        let of_exe = |f: &str| of(&Launcher { exe: t.path().join(f).display().to_string(), args: String::new(), standalone: true });
        assert!(of_exe("bin/engine.exe").is_some());
        assert!(of_exe("Own.exe").is_none(), "a program the manifest does not name");
    }

    #[test]
    fn reports_and_answers_are_read_and_nonsense_is_not_an_answer() {
        let r = read_report(b"{\"event\":\"plugin\",\"mod\":\"a/b\",\"ok\":true}\nnot json\n{\"event\":\"plugin\",\"mod\":\"c/d\",\"ok\":false,\"error\":\"no\"}\n{\"event\":\"status\",\"message\":\"50%\"}\n{\"event\":\"new\"}\n{\"event\":\"started\",\"game\":\"/g\"}\n");
        assert_eq!(r.summary("X"), "X loaded 1 of 2 mods. c/d did not load: no");
        assert_eq!(Report::default().summary("X"), "");
        assert_eq!(r, Report { loaded: vec!["a/b".into()], failed: vec![("c/d".into(), "no".into())], started: Some("/g".into()), error: None, status: Some("50%".into()), loading: None });
        assert_eq!(read_answer("X", b"a banner of the core\r\n{\"api\":1,\"ok\":true,\"problems\":[]}\r\n").unwrap(), (vec![], Ready::default()));
        assert_eq!(read_answer("X", br#"{"api":1,"ok":true,"saves":"/s"}"#).unwrap().1.saves.as_deref(), Some(Path::new("/s")));
        assert_eq!(read_answer("X", br#"{"api":1,"ok":false,"problems":["No card."]}"#).unwrap().0, ["No card."]);
        assert_eq!(read_answer("X", br#"{"api":1}"#).unwrap().0.len(), 1);
        assert!(read_answer("X", b"usage: engine").is_err());
    }

    #[test]
    fn a_byte_order_mark_or_a_letter_of_another_character_set_costs_nothing_a_core_says() {
        let t = package(&format!("\u{feff}{PLAIN}"));
        assert_eq!(read(t.path()).unwrap().unwrap().id, "some-core");

        assert_eq!(read_answer("X", b"\xef\xbb\xbf{\"api\":1,\"ok\":true}\r\n").unwrap().0, Vec::<String>::new());
        // "Grafikkarte fehlt für ..." as a program writes it with the code page of Windows
        assert_eq!(read_answer("X", b"{\"api\":1,\"ok\":false,\"problems\":[\"f\xfcr\"]}").unwrap().0, ["f\u{fffd}r"]);

        let r = read_report(b"\xef\xbb\xbf{\"event\":\"plugin\",\"mod\":\"a/b\",\"ok\":false,\"error\":\"f\xfcr\"}\n{\"event\":\"error\",\"message\":\"ung\xfcltig\"}\n");
        assert_eq!((r.failed, r.error.as_deref()), (vec![("a/b".to_owned(), "f\u{fffd}r".to_owned())], Some("ung\u{fffd}ltig")));
    }

    #[test]
    fn of_very_long_reports_the_beginning_and_the_end_are_read() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("events.jsonl");
        let status = "{\"event\":\"status\",\"message\":\"Shader\"}\n";
        let text = format!("{{\"event\":\"plugin\",\"mod\":\"a/b\",\"ok\":true}}\n{}{{\"event\":\"error\",\"message\":\"No memory left.\"}}\n", status.repeat(100));
        std::fs::write(&file, &text).unwrap();
        for max in [1000, text.len() as u64, 1 << 20] {
            let read = read_ends(&file, max).unwrap();
            assert!(read.len() as u64 <= max + 1);
            let r = read_report(&read);
            assert_eq!((r.loaded, r.error.as_deref()), (vec!["a/b".to_owned()], Some("No memory left.")), "{max}");
        }
    }
}
