// Builds a signed installer and publishes it with the updater manifest. The Linux packages come from the tag's "Release build"
// run on GitHub (they cannot be built on Windows), are signed here, and go to the tag's GitHub release.
//   node release/publish.mjs              build + deploy
//   node release/publish.mjs --no-deploy  build and stage release/out and target/linux-release only
// Runs only from a clean checkout of the annotated tag v<version> (the version in tauri.conf.json), and only when that tag is
// on origin/main: what is signed is exactly what was reviewed and merged. Run `git fetch origin --tags` first.
// The .rpm also carries the maintainer's GPG signature, which only Linux can make: download the run's .rpm there, sign it with
// release/sign-rpm.sh, and give its path in HZ_SIGNED_RPM. HorizonMods-packages.asc must lie beside it.
// Needs the updater private key at ~/.horizonmods/updater.key (never committed), its password in
// TAURI_SIGNING_PRIVATE_KEY_PASSWORD (a key without a password is refused), a logged-in wrangler and a logged-in gh. Only the signing step
// sees the key and the password: the build, with every dependency's build script, runs without them.
import { execFileSync, execSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { latest } from "./latest.mjs";
import { refuseSignedRpm } from "./rpm.mjs";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const conf = JSON.parse(readFileSync(join(root, "app/src-tauri/tauri.conf.json"), "utf8"));
const version = conf.version;
const tag = `v${version}`;
const base = "https://horizonmods-downloads.horizon-gateway.workers.dev";
const REPO = "Mod-Launcher-Horizon/horizonmods6-app";
const keyPath = join(homedir(), ".horizonmods", "updater.key");
// The version wrangler is pinned to: the gateway's lockfile has 4.173.1; this repository has none of its own.
const WRANGLER = "wrangler@4.173.1";
// The Tauri CLI this repository locks, run with node directly: no shell, so nothing is quoted or re-read on the way.
const tauri = join(root, "node_modules/@tauri-apps/cli/tauri.js");

function refuse(why) {
  console.error(`Not publishing: ${why}`);
  process.exit(1);
}

function git(...args) {
  return execFileSync("git", args, { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
}

// Read once here, then kept out of every other process's environment.
const password = process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? "";
if (!password) refuse("set TAURI_SIGNING_PRIVATE_KEY_PASSWORD to the updater key's password. A key without a password is not used: give it one first.");
if (!existsSync(keyPath)) refuse(`the updater key is missing: ${keyPath}`);
const signedRpm = process.env.HZ_SIGNED_RPM ?? "";
const rpmKey = signedRpm ? join(dirname(signedRpm), "HorizonMods-packages.asc") : "";
if (!signedRpm || !existsSync(signedRpm) || !existsSync(rpmKey)) refuse("set HZ_SIGNED_RPM to this release's .rpm signed with release/sign-rpm.sh, with HorizonMods-packages.asc beside it.");
const SECRETS = ["TAURI_SIGNING_PRIVATE_KEY", "TAURI_SIGNING_PRIVATE_KEY_PATH", "TAURI_SIGNING_PRIVATE_KEY_PASSWORD"];
const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !SECRETS.includes(k.toUpperCase())));

// Exactly the reviewed commit: nothing changed or added, HEAD is the annotated release tag, and the tag is on main.
if (git("status", "--porcelain", "--untracked-files=all")) refuse("the working tree has changes or untracked files. Publish from a clean checkout of the release tag.");
let tagged = "";
try {
  tagged = git("rev-parse", "--verify", "--quiet", `refs/tags/${tag}^{commit}`);
} catch {
  refuse(`there is no tag ${tag} (the version in tauri.conf.json). Tag the merged release commit on main with git tag -a ${tag}, push the tag, and check it out.`);
}
if (git("cat-file", "-t", `refs/tags/${tag}`) !== "tag") refuse(`${tag} is a lightweight tag: make it an annotated one (git tag -a ${tag}).`);
if (tagged !== git("rev-parse", "HEAD")) refuse(`HEAD is not ${tag}: check out the tag first (git checkout ${tag}).`);
try {
  git("merge-base", "--is-ancestor", "HEAD", "origin/main");
} catch {
  refuse(`${tag} is not on origin/main. Merge the release through a reviewed pull request, run git fetch origin, and try again.`);
}

// Before the long build, so a missing run is known at once. Only a run on this tag and this commit counts: its workflow file
// is then the reviewed one too.
const gh = (...args) => execFileSync("gh", args, { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"], env });
const [run] = JSON.parse(gh("run", "list", "-R", REPO, "--workflow", "release-build.yml", "--branch", tag, "--commit", tagged, "--status", "success", "--limit", "1", "--json", "databaseId"));
if (!run) refuse(`there is no finished "Release build" run for ${tag} on GitHub. Wait for it, or start it on the tag.`);
const linux = join(root, "target/linux-release"); // not in release/out: the download host takes files up to 25 MiB, the AppImage is about 90
rmSync(linux, { recursive: true, force: true });
gh("run", "download", String(run.databaseId), "-R", REPO, "--name", "horizonmods-linux", "--dir", linux);
const appimage = join(linux, `HorizonMods_${version}_amd64.AppImage`);
const deb = join(linux, `HorizonMods_${version}_amd64.deb`);
const rpm = join(linux, `HorizonMods-${version}-1.x86_64.rpm`);
for (const file of [appimage, deb, rpm]) if (!existsSync(file)) refuse(`the "Release build" run has no ${file}`);

// GPG first: the updater signature below is made over the file as it will be downloaded.
const why = refuseSignedRpm(readFileSync(rpm), readFileSync(signedRpm));
if (why) refuse(`HZ_SIGNED_RPM: ${why}`);
cpSync(signedRpm, rpm);

// Run inside the app crate: from the repo root the CLI can pick the setup window's config and build only hz-setup.
// tauri.conf.json makes no updater artifacts, so the build needs no key; the installer is signed in the next step.
execFileSync(process.execPath, [tauri, "build"], { cwd: join(root, "app/src-tauri"), stdio: "inherit", env });

const dir = join(root, "target/release/bundle/nsis");
const exe = join(dir, `HorizonMods_${version}_x64-setup.exe`);
// Signed on its own, the key and its password in this step only. --app-version puts the version in the signature's trusted
// comment, which the app requires (requireSignedVersion): an older signed installer can't be served as a newer version.
for (const file of [exe, appimage, deb, rpm]) {
  rmSync(`${file}.sig`, { force: true });
  execFileSync(process.execPath, [tauri, "signer", "sign", "--private-key-path", keyPath, "--app-version", version, file], {
    cwd: root,
    stdio: "inherit",
    env: { ...env, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: password },
  });
}
const onGitHub = `https://github.com/${REPO}/releases/download/${tag}`;
let list;
try {
  list = latest({
    version,
    notes: process.env.RELEASE_NOTES ?? "",
    pub_date: new Date().toISOString(),
    packages: {
      "windows-x86_64": { file: exe, url: `${base}/HorizonMods_${version}_x64-setup.exe` },
      "linux-x86_64-appimage": { file: appimage, url: `${onGitHub}/HorizonMods_${version}_amd64.AppImage` },
      "linux-x86_64-deb": { file: deb, url: `${onGitHub}/HorizonMods_${version}_amd64.deb` },
      "linux-x86_64-rpm": { file: rpm, url: `${onGitHub}/HorizonMods-${version}-1.x86_64.rpm` },
    },
  });
} catch (e) {
  refuse(e.message);
}

const out = join(root, "release/out");
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
cpSync(exe, join(out, `HorizonMods_${version}_x64-setup.exe`));
// The download is the branded setup window with the signed installer inside; the updater keeps using the raw signed installer.
execSync("cargo build -p hz-setup --release", { cwd: root, stdio: "inherit", env: { ...env, HZ_PAYLOAD_PATH: exe } });
cpSync(join(root, "target/release/hz-setup.exe"), join(out, "HorizonMods-Setup.exe")); // stable name for the website's Download button
writeFileSync(join(out, "latest.json"), JSON.stringify(list, null, 2));
console.log(`Staged ${version} in ${out} and ${linux}`);
if (!process.argv.includes("--no-deploy")) {
  // The Linux files first: the list must never name a file that is not there yet. A second try replaces them.
  try {
    gh("release", "view", tag, "-R", REPO);
  } catch {
    gh("release", "create", tag, "-R", REPO, "--verify-tag", "--title", `HorizonMods ${version}`, "--notes", list.notes);
  }
  gh("release", "upload", tag, appimage, deb, rpm, rpmKey, "-R", REPO, "--clobber");
  execSync(`pnpm dlx ${WRANGLER} deploy --config release/wrangler.jsonc`, { cwd: root, stdio: "inherit", env });
  console.log(`Published: ${base}/latest.json`);
}
