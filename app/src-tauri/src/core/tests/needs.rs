//! Which version of a needed mod is brought.
use super::*;

fn pack(ident: &str, rev: &str) -> PackFolder {
    let name = format!("{}.cfg", ident.replace('/', "_"));
    PackFolder::new(ident, rev).file(&name, rev.as_bytes()).place(&name, Some(&format!("game:/horizon/{name}")))
}

fn fitting(e: &Env, ranges: &[&str]) -> Option<String> {
    e.b.catalog_fitting("bob/lib", &ranges.iter().map(|r| (*r).to_owned()).collect::<Vec<_>>()).unwrap()
}

#[test]
fn a_needed_mod_comes_in_the_newest_version_that_is_accepted_and_the_game_starts() {
    let e = Env::new();
    let packs: Vec<_> = ["1.0.0", "1.2.0", "1.3.0", "2.0.0", "3.0.0-beta.1"].iter().map(|rev| (*rev, e.pack(pack("bob/lib", rev), &format!("{rev}.hzpack")))).collect();
    let mut releases: Vec<Value> = packs.iter().map(|(rev, p)| release(&e, rev, p)).collect();
    releases[2]["withdrawn"] = json!(true);
    releases[4]["channel"] = json!("beta");
    serve_index(&e, 1, json!([{"ident": "bob/lib", "releases": releases}]), LIVE);
    e.b.index_refresh().unwrap();
    for (ranges, want) in [(&["*"][..], Some("2.0.0")), (&["^1.0.0"], Some("1.2.0")), (&["^1.0.0", "<1.2"], Some("1.0.0")), (&["^3"], Some("3.0.0-beta.1")), (&["^4"], None), (&["^1", "^2"], None)] {
        assert_eq!(fitting(&e, ranges).as_deref(), want, "{ranges:?}");
    }
    assert_eq!(e.b.catalog_fitting("bob/gone", &["*".into()]).unwrap(), None);

    // what a switched-on mod accepts counts too, unless nothing would be left
    e.b.library_install_from_file(e.pack(pack("ann/app", "1.0.0").needs("bob/lib", "^1.0.0"), "app.hzpack").to_str().unwrap()).unwrap();
    assert_eq!(fitting(&e, &[]).as_deref(), Some("2.0.0"));
    e.b.library_set_enabled("ann/app", true).unwrap();
    assert_eq!(fitting(&e, &[]).as_deref(), Some("1.2.0"));
    assert_eq!(fitting(&e, &["^2"]).as_deref(), Some("2.0.0"));

    let rev = fitting(&e, &["^1.0.0"]).unwrap();
    ticket_for(&e, "bob/lib", &rev, &packs[1].1);
    e.b.catalog_install("bob/lib", Some(&rev)).unwrap();
    wait_until("the download", || e.b.transfers_list().iter().all(|t| t.state == TransferState::Done));
    e.b.library_set_enabled("bob/lib", true).unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert_eq!(e.b.launch_state().phase, LaunchPhase::Idle, "{}", e.b.launch_state().message);
}

/// A server that offers versions of mods, and a game whose build is known (only there an update comes by itself).
#[cfg(windows)]
struct Shop {
    e: Env,
    build: String,
    offered: BTreeMap<String, Vec<(Value, Value)>>,
}

#[cfg(windows)]
impl Shop {
    fn new() -> Self {
        let e = Env::new();
        std::fs::copy(PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32/where.exe"), e.game.join("Game.exe")).unwrap();
        e.b.rescan().unwrap();
        let build = e.b.game_status().installs[0].build.clone().unwrap();
        Self { e, build, offered: BTreeMap::new() }
    }

    fn offer(&mut self, ident: &str, rev: &str, needs: &[(&str, &str)]) {
        let e = &self.e;
        let file = e.pack(needs.iter().fold(pack(ident, rev), |p, (i, r)| p.needs(i, r)), &format!("{}-{rev}.hzpack", ident.replace('/', "_")));
        let mut r = release(e, rev, &file);
        r["builds"] = json!([self.build]);
        let needs: Vec<Value> = needs.iter().map(|(ident, range)| json!({"ident": ident, "range": range})).collect();
        self.offered.entry(ident.into()).or_default().insert(0, (r, json!({"rev": rev, "status": "published", "channel": "release", "requires": {"needs": needs}})));
        let versions: Vec<&Value> = self.offered[ident].iter().map(|(_, v)| v).collect();
        e.api.on(&format!("mods/{ident}"), Ok(json!({"versions": versions}).to_string()));
        let bytes = std::fs::read(&file).unwrap();
        let url = format!("http://localhost:8787/v1/depot/{}-{rev}", ident.replace('/', "_"));
        lock(&e.http.0).insert(url.clone(), bytes.clone());
        e.api.on(&format!("mods/{ident}/versions/{rev}/download"), Ok(json!({"url": url, "sha256": hz_pack::hash::sha256_hex(&bytes), "size": bytes.len(), "expiresAt": "x"}).to_string()));
        let mods: Vec<Value> = self.offered.iter().map(|(i, all)| json!({"ident": i, "releases": all.iter().map(|(r, _)| r).collect::<Vec<_>>()})).collect();
        serve_index(e, self.offered.values().map(Vec::len).sum::<usize>() as u64, json!(mods), LIVE);
        e.b.index_refresh().unwrap();
    }

    fn settle(&self) {
        wait_until("the downloads", || self.e.b.transfers_list().iter().all(|t| matches!(t.state, TransferState::Done | TransferState::Failed)));
    }

    fn on(&self, ident: &str) {
        self.e.b.catalog_install(ident, None).unwrap();
        self.settle();
        self.e.b.library_set_enabled(ident, true).unwrap();
        self.e.b.updates_set_policy(ident, super::super::dto::UpdatePolicy::Auto).unwrap();
    }

    /// An hour later: the versions in use, and what was said. The game has to start.
    fn hour(&self) -> (Vec<String>, Vec<String>) {
        self.e.clock.advance(3601);
        self.e.b.auto_update_if_due();
        self.settle();
        let mut revs: Vec<String> = self.e.b.library_list().unwrap().into_iter().map(|m| format!("{} {}", m.ident, m.rev)).collect();
        revs.sort();
        self.e.b.launch(LaunchMode::Modded).unwrap();
        wait_idle(&self.e.b);
        (revs, self.e.b.vault().notices(true).unwrap().into_iter().filter(|n| n.kind == "updates").map(|n| n.body).collect())
    }
}

#[cfg(windows)]
#[test]
fn an_automatic_update_does_not_stop_the_game_from_starting() {
    let mut s = Shop::new();
    s.offer("bob/lib", "1.0.0", &[]);
    s.offer("ann/app", "1.0.0", &[("bob/lib", "^1.0.0")]);
    s.on("bob/lib");
    s.on("ann/app");
    s.offer("bob/lib", "1.1.0", &[]);
    assert_eq!(s.hour(), (vec!["ann/app 1.0.0".into(), "bob/lib 1.1.0".into()], vec![]), "an accepted one is ordinary");

    s.offer("bob/lib", "2.0.0", &[]);
    let said = vec!["bob/lib 2.0.0 was not installed by itself: ann/app needs it in version ^1.0.0, so the game would not start. You can still choose it in Updates.".to_owned()];
    for _ in 0..2 {
        assert_eq!(s.hour(), (vec!["ann/app 1.0.0".into(), "bob/lib 1.1.0".into()], said.clone()), "and it is said once");
    }
    let held = s.e.b.updates_held().unwrap();
    assert_eq!((held.len(), held[0].refused_by[0].ident.as_str(), held[0].refused_by[0].range.as_str()), (1, "ann/app", "^1.0.0"));
    assert!(s.e.b.updates_apply_mod("bob/lib").unwrap_err().message.contains("ann/app needs it in version ^1.0.0"));

    // once the other mod is ready for it, both come together
    s.offer("ann/app", "2.0.0", &[("bob/lib", "^2.0.0")]);
    assert_eq!(s.hour().0, ["ann/app 2.0.0", "bob/lib 2.0.0"]);
}

#[cfg(windows)]
#[test]
fn an_automatic_update_that_needs_something_new_is_only_offered() {
    let mut s = Shop::new();
    s.offer("bob/lib", "1.0.0", &[]);
    s.offer("ann/app", "1.0.0", &[]);
    s.on("ann/app");
    s.offer("ann/app", "1.1.0", &[("bob/lib", "^1.0.0")]);
    assert_eq!(s.hour(), (vec!["ann/app 1.0.0".into()], vec!["ann/app 1.1.0 was not installed by itself: it needs bob/lib in version ^1.0.0, which is not switched on here. You can still choose it in Updates.".into()]));
    s.on("bob/lib");
    assert_eq!(s.hour().0, ["ann/app 1.1.0", "bob/lib 1.0.0"]);
}

#[cfg(windows)]
#[test]
fn an_automatic_update_leaves_the_other_loadouts_working_too() {
    let mut s = Shop::new();
    s.offer("bob/lib", "1.0.0", &[]);
    s.offer("ann/app", "1.0.0", &[("bob/lib", "^1.0.0")]);
    s.on("bob/lib");
    s.on("ann/app");
    let first = s.e.b.loadouts_list().unwrap()[0].id.clone();
    let second = s.e.b.loadouts_duplicate(&first).unwrap().id;
    s.e.b.loadouts_rename(&first, "Races").unwrap();
    s.e.b.loadouts_activate(&second).unwrap();
    s.e.b.library_set_enabled("ann/app", false).unwrap();

    s.offer("bob/lib", "2.0.0", &[]);
    let said = vec!["bob/lib 2.0.0 was not installed by itself: ann/app needs it in version ^1.0.0 in your loadout \"Races\", so the game would not start. You can still choose it in Updates.".to_owned()];
    assert_eq!(s.hour(), (vec!["ann/app 1.0.0".into(), "bob/lib 1.0.0".into()], said));
    s.e.b.loadouts_activate(&first).unwrap();
    s.e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&s.e.b);
    s.e.b.loadouts_activate(&second).unwrap();

    // both come once they fit together, and a loadout that is pinned to the old version holds nothing up
    s.offer("ann/app", "2.0.0", &[("bob/lib", "^2.0.0")]);
    assert_eq!(s.hour().0, ["ann/app 2.0.0", "bob/lib 2.0.0"]);
    s.e.b.loadouts_activate(&first).unwrap();
    for (ident, rev) in [("bob/lib", "2.0.0"), ("ann/app", "2.0.0")] {
        s.e.b.library_pin_version(ident, Some(rev)).unwrap();
    }
    s.e.b.loadouts_activate(&second).unwrap();
    s.offer("bob/lib", "3.0.0", &[]);
    assert_eq!(s.hour().0, ["ann/app 2.0.0", "bob/lib 3.0.0"]);
}
