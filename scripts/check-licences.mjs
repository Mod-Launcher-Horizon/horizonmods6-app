// Fails when a JavaScript package that ships inside the launcher (a "dependencies" entry of any workspace package) has a
// licence outside the list below. The launcher is MIT, so copyleft licences (GPL, LGPL, AGPL) must not enter its build.
// A licence that is not listed is not necessarily a problem, but someone has to look at it before it ships.
// Needs pnpm-lock.yaml, which `pnpm install` writes. Run with: pnpm run check:licences
import { execFileSync } from "node:child_process";

const ALLOWED = new Set([
  "MIT", "ISC", "0BSD", "BSD-2-Clause", "BSD-3-Clause", "Apache-2.0", "Zlib", "Unlicense", "CC0-1.0", "BlueOak-1.0.0",
  "Apache-2.0 OR MIT", "MIT OR Apache-2.0",
  // Fonts bundled with the UI: the OFL allows embedding in software of any licence.
  "OFL-1.1",
]);

// The pnpm that runs this script (a Node script or a native binary), else the one on PATH.
const self = process.env.npm_execpath ?? "";
const [cmd, pre] = /\.[cm]?js$/.test(self) ? [process.execPath, [self]] : self ? [self, []] : ["pnpm", []];
const out = execFileSync(cmd, [...pre, "-r", "licenses", "list", "--prod", "--json"], { encoding: "utf8", shell: cmd === "pnpm" && process.platform === "win32" });
const byLicence = JSON.parse(out);
const bad = Object.entries(byLicence).filter(([licence]) => !ALLOWED.has(licence));
for (const [licence, pkgs] of Object.entries(byLicence)) console.log(`${ALLOWED.has(licence) ? "ok " : "NO "} ${licence}: ${pkgs.map((p) => p.name).join(", ")}`);
if (bad.length > 0) {
  console.error(`\nNot allowed in the launcher build: ${bad.map(([l, p]) => `${l} (${p.map((x) => x.name).join(", ")})`).join("; ")}`);
  console.error("Replace the package, or add the licence to ALLOWED in scripts/check-licences.mjs after checking it is compatible with MIT.");
  process.exit(1);
}
