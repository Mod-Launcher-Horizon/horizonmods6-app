//! `pengvin-core`: the core HorizonMods starts to run the game through PengVIn on Linux.
//!
//! It speaks the core API, version 1 (<https://github.com/Mod-Launcher-Horizon/horizonmods6-core-api>, `CORE-API.md`) with the
//! launcher, and drives the PengVIn the person has installed by its command line. PengVIn is GPL: it stays a separate program,
//! and nothing of it is copied, linked or changed here. PengVIn's settings (its config file and last picked profile) apply as
//! in its own launcher; only the game folder and the mods come from HorizonMods.
mod mods;
mod pengvin;
mod request;

use pengvin::PengVin;
use request::Request;
use std::process::ExitCode;

const COMMAND: &str = "horizon-core";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let args: Vec<_> = args.iter().map(|a| a.to_str().unwrap_or_default()).collect();
    let call = match args.as_slice() {
        [COMMAND, call @ ("check" | "run")] => *call,
        _ => {
            eprintln!("HorizonMods starts this program to run the game through PengVIn: pengvin-core {COMMAND} check|run");
            return ExitCode::from(2);
        }
    };
    let request = match Request::from_env() {
        Ok(request) => request,
        Err(why) => {
            eprintln!("{COMMAND}: {why}");
            return ExitCode::from(2);
        }
    };
    if call == "check" { check(&request) } else { run(&request) }
}

/// Always ends with exit code 0: what stands in the way is in the answer.
fn check(request: &Request) -> ExitCode {
    let answer = PengVin::find().and_then(|p| p.check(&request.game.dir)).unwrap_or_else(|why| pengvin::Answer { problems: vec![why], saves: None });
    let mut out = serde_json::json!({ "api": request::API, "ok": answer.problems.is_empty(), "problems": answer.problems });
    if let Some(saves) = answer.saves {
        out["saves"] = saves.into();
    }
    println!("{out}");
    ExitCode::SUCCESS
}

/// Ends when the game does, with its exit code.
fn run(request: &Request) -> ExitCode {
    match PengVin::find().and_then(|p| p.run(request)) {
        Ok(code) => ExitCode::from(code),
        Err(why) => {
            eprintln!("{COMMAND}: {why}");
            request.error(&why);
            ExitCode::FAILURE
        }
    }
}
