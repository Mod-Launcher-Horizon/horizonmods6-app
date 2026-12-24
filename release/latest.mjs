import { existsSync, readFileSync } from "node:fs";

/** The updater's list (latest.json). `packages`: platform -> { file, url }, each file with its `.sig` beside it. */
export function latest({ version, notes, pub_date, packages }) {
  const platforms = {};
  for (const [platform, { file, url }] of Object.entries(packages)) {
    if (!existsSync(file)) throw new Error(`the ${platform} package is missing: ${file}`);
    const signature = existsSync(`${file}.sig`) ? readFileSync(`${file}.sig`, "utf8").trim() : "";
    if (!signature) throw new Error(`the ${platform} package has no signature: ${file}.sig`);
    const trusted = Buffer.from(signature, "base64").toString("utf8").split("\n").find((l) => l.startsWith("trusted comment:")) ?? "";
    if (!trusted.split("\t").includes(`version:${version}`)) {
      throw new Error(`the ${platform} signature does not name version ${version} in its trusted comment, so the app would refuse the update.`);
    }
    platforms[platform] = { signature, url };
  }
  return { version, notes, pub_date, platforms };
}
