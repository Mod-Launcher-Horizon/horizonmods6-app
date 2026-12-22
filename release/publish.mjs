// Builds a signed installer and publishes it with the updater manifest.
//   node release/publish.mjs              build + deploy
//   node release/publish.mjs --no-deploy  build and stage release/out only
// Runs only from a clean checkout of the annotated tag v<version> (the version in tauri.conf.json), and only when that tag is
// on origin/main: what is signed is exactly what was reviewed and merged. Run `git fetch origin --tags` first.
// Needs the updater private key at ~/.horizonmods/updater.key (never committed), its password in
// TAURI_SIGNING_PRIVATE_KEY_PASSWORD (a key without a password is refused), and a logged-in wrangler. Only the signing step
// sees the key and the password: the build, with every dependency's build script, runs without them.
import { execFileSync, execSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const conf = JSON.parse(readFileSync(join(root, "app/src-tauri/tauri.conf.json"), "utf8"));
const version = conf.version;
const tag = `v${version}`;
const base = "https://horizonmods-downloads.horizon-gateway.workers.dev";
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

// Run inside the app crate: from the repo root the CLI can pick the setup window's config and build only hz-setup.
// tauri.conf.json makes no updater artifacts, so the build needs no key; the installer is signed in the next step.
execFileSync(process.execPath, [tauri, "build"], { cwd: join(root, "app/src-tauri"), stdio: "inherit", env });

const dir = join(root, "target/release/bundle/nsis");
const exe = join(dir, `HorizonMods_${version}_x64-setup.exe`);
// Signed on its own, the key and its password in this step only. --app-version puts the version in the signature's trusted
// comment, which the app requires (requireSignedVersion): an older signed installer can't be served as a newer version.
rmSync(`${exe}.sig`, { force: true });
execFileSync(process.execPath, [tauri, "signer", "sign", "--private-key-path", keyPath, "--app-version", version, exe], {
  cwd: root,
  stdio: "inherit",
  env: { ...env, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: password },
});
const sig = readFileSync(`${exe}.sig`, "utf8").trim();
const trusted = Buffer.from(sig, "base64").toString("utf8").split("\n").find((l) => l.startsWith("trusted comment:")) ?? "";
if (!trusted.split("\t").includes(`version:${version}`)) refuse(`the signature does not name version ${version} in its trusted comment, so the app would refuse the update.`);

const out = join(root, "release/out");
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
cpSync(exe, join(out, `HorizonMods_${version}_x64-setup.exe`));
// The download is the branded setup window with the signed installer inside; the updater keeps using the raw signed installer.
execSync("cargo build -p hz-setup --release", { cwd: root, stdio: "inherit", env: { ...env, HZ_PAYLOAD_PATH: exe } });
cpSync(join(root, "target/release/hz-setup.exe"), join(out, "HorizonMods-Setup.exe")); // stable name for the website's Download button
writeFileSync(join(out, "latest.json"), JSON.stringify({
  version,
  notes: process.env.RELEASE_NOTES ?? "",
  pub_date: new Date().toISOString(),
  platforms: { "windows-x86_64": { signature: sig, url: `${base}/HorizonMods_${version}_x64-setup.exe` } },
}, null, 2));
console.log(`Staged ${version} in ${out}`);
if (!process.argv.includes("--no-deploy")) {
  execSync(`pnpm dlx ${WRANGLER} deploy --config release/wrangler.jsonc`, { cwd: root, stdio: "inherit", env });
  console.log(`Published: ${base}/latest.json`);
}
