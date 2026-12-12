// Builds a signed installer and publishes it with the updater manifest.
//   node release/publish.mjs            build + deploy
//   node release/publish.mjs --no-deploy  build and stage release/out only
// Needs the updater private key at ~/.horizonmods/updater.key (never committed) and a logged-in wrangler.
import { execSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const conf = JSON.parse(readFileSync(join(root, "app/src-tauri/tauri.conf.json"), "utf8"));
const version = conf.version;
const base = "https://horizonmods-downloads.horizon-gateway.workers.dev";
const keyPath = join(homedir(), ".horizonmods", "updater.key");
if (!existsSync(keyPath)) throw new Error(`Missing updater key: ${keyPath}`);

const env = { ...process.env, TAURI_SIGNING_PRIVATE_KEY: readFileSync(keyPath, "utf8"), TAURI_SIGNING_PRIVATE_KEY_PASSWORD: process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? "" };
// Run inside the app crate: from the repo root the CLI can pick the setup window's config and build only hz-setup.
execSync("pnpm exec tauri build", { cwd: join(root, "app/src-tauri"), stdio: "inherit", env });

const dir = join(root, "target/release/bundle/nsis");
const exe = join(dir, `HorizonMods_${version}_x64-setup.exe`);
const sig = readFileSync(`${exe}.sig`, "utf8").trim();
const out = join(root, "release/out");
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
cpSync(exe, join(out, `HorizonMods_${version}_x64-setup.exe`));
// The download is the branded setup window with the signed installer inside; the updater keeps using the raw signed installer.
execSync("cargo build -p hz-setup --release", { cwd: root, stdio: "inherit", env: { ...process.env, HZ_PAYLOAD_PATH: exe } });
cpSync(join(root, "target/release/hz-setup.exe"), join(out, "HorizonMods-Setup.exe")); // stable name for the website's Download button
writeFileSync(join(out, "latest.json"), JSON.stringify({
  version,
  notes: process.env.RELEASE_NOTES ?? "",
  pub_date: new Date().toISOString(),
  platforms: { "windows-x86_64": { signature: sig, url: `${base}/HorizonMods_${version}_x64-setup.exe` } },
}, null, 2));
console.log(`Staged ${version} in ${out}`);
if (!process.argv.includes("--no-deploy")) {
  execSync("pnpm dlx wrangler@4 deploy --config release/wrangler.jsonc", { cwd: root, stdio: "inherit" });
  console.log(`Published: ${base}/latest.json`);
}
