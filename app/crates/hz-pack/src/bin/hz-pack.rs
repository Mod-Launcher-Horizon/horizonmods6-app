//! Builds a `.hzpack` without the app, for a creator's own scripts and CI: `hz-pack build <folder>`.
use std::path::PathBuf;

const USAGE: &str = "usage: hz-pack build <folder> [-o <file.hzpack>] [--exclude <path>]...

<folder> holds pack.json. Without -o the file is named after the mod and version and written to the current folder.";

fn main() {
    std::process::exit(match run(std::env::args().skip(1).collect()) {
        Ok(line) => {
            println!("{line}");
            0
        }
        Err(line) => {
            eprintln!("{line}");
            1
        }
    });
}

fn run(args: Vec<String>) -> Result<String, String> {
    let mut args = args.into_iter();
    if args.next().as_deref() != Some("build") {
        return Err(USAGE.to_owned());
    }
    let (mut folder, mut out, mut exclude) = (None, None, Vec::new());
    while let Some(a) = args.next() {
        match a.as_str() {
            "-o" => out = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            "--exclude" => exclude.push(args.next().ok_or(USAGE)?),
            _ if folder.is_none() && !a.starts_with('-') => folder = Some(PathBuf::from(a)),
            _ => return Err(USAGE.to_owned()),
        }
    }
    let folder = folder.ok_or(USAGE)?;
    if !folder.join("pack.json").is_file() {
        return Err(format!("there is no pack.json in {}", folder.display()));
    }
    let bytes = hz_pack::build_pack_excluding(&folder, &exclude).map_err(|e| {
        let issues = e.context.get("issues").map(|i| format!(" ({i})")).unwrap_or_default();
        format!("{}{issues}", e.message)
    })?;
    let manifest: serde_json::Value = std::fs::read_to_string(folder.join("pack.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let out = out.unwrap_or_else(|| {
        let ident = manifest["ident"].as_str().unwrap_or("mod").rsplit('/').next().unwrap_or("mod").to_owned();
        PathBuf::from(format!("{ident}-{}.hzpack", manifest["rev"].as_str().unwrap_or("0")))
    });
    std::fs::write(&out, &bytes).map_err(|e| format!("could not write {}: {e}", out.display()))?;
    Ok(format!("{} ({} bytes)", out.display(), bytes.len()))
}
