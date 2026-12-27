import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { latest } from "./latest.mjs";

const signature = (version) =>
  Buffer.from(`untrusted comment: signature\nAAAA\ntrusted comment: timestamp:1\tfile:x\tversion:${version}\nBBBB\n`).toString("base64");

function release(t) {
  const dir = mkdtempSync(join(tmpdir(), "latest-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const packages = Object.fromEntries(["windows-x86_64", "linux-x86_64-appimage", "linux-x86_64-deb", "linux-x86_64-rpm"].map((platform) => {
    const file = join(dir, platform);
    writeFileSync(file, "package");
    writeFileSync(`${file}.sig`, `${signature("1.2.3")}\n`);
    return [platform, { file, url: `https://example.test/${platform}` }];
  }));
  return { dir, list: () => latest({ version: "1.2.3", notes: "n", pub_date: "d", packages }) };
}

test("the update list names every platform with its own signature", (t) => {
  const { list } = release(t);
  const entry = (platform) => ({ signature: signature("1.2.3"), url: `https://example.test/${platform}` });
  assert.deepEqual(list(), {
    version: "1.2.3", notes: "n", pub_date: "d",
    platforms: {
      "windows-x86_64": entry("windows-x86_64"),
      "linux-x86_64-appimage": entry("linux-x86_64-appimage"),
      "linux-x86_64-deb": entry("linux-x86_64-deb"),
      "linux-x86_64-rpm": entry("linux-x86_64-rpm"),
    },
  });
});

for (const platform of ["windows-x86_64", "linux-x86_64-appimage", "linux-x86_64-deb", "linux-x86_64-rpm"]) {
  test(`no list when ${platform} is missing its file or signature, or the signature is for another version`, (t) => {
    const { dir, list } = release(t);
    const file = join(dir, platform);
    writeFileSync(`${file}.sig`, signature("1.2.2"));
    assert.throws(list, new RegExp(`${platform}.*version 1.2.3`));
    writeFileSync(`${file}.sig`, "");
    assert.throws(list, new RegExp(`${platform}.*no signature`));
    rmSync(`${file}.sig`);
    assert.throws(list, new RegExp(`${platform}.*no signature`));
    rmSync(file);
    assert.throws(list, new RegExp(`${platform}.*missing`));
  });
}
