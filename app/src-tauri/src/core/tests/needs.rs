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
