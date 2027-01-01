import assert from "node:assert/strict";
import { test } from "node:test";
import { githubRelease } from "./github.mjs";

const files = ["a.AppImage", "a.deb", "a.rpm", "key.asc"];
const release = { repo: "o/r", tag: "v1.2.3", title: "HorizonMods 1.2.3", notes: "n", files };

/** GitHub as the script sees it. The call number `stopAt` fails, an upload after its first file. */
function github() {
  const state = { release: null, calls: 0, stopAt: 0 };
  const gh = (area, what, tag, ...rest) => {
    assert.equal(area, "release");
    const stop = ++state.calls === state.stopAt;
    if (stop && what !== "upload") throw new Error("no connection");
    if (what === "list") return JSON.stringify([{ tagName: "v1.2.2", isDraft: false }, ...(state.release ? [{ tagName: "v1.2.3", isDraft: state.release.isDraft }] : [])]);
    assert.equal(tag, "v1.2.3");
    if (what === "create") {
      assert.equal(state.release, null);
      state.release = { isDraft: rest.includes("--draft"), files: [] };
      return "";
    }
    if (!state.release) throw new Error("release not found");
    if (what === "upload") {
      const given = rest.filter((a) => files.includes(a));
      state.release.files = [...new Set([...state.release.files, ...(stop ? given.slice(0, 1) : given)])];
      if (stop) throw new Error("no connection");
    }
    if (what === "edit" && rest.includes("--draft=false")) state.release.isDraft = false;
    // whoever opens the releases page now
    if (!state.release.isDraft) assert.deepEqual(state.release.files, files);
    return "";
  };
  return { state, gh };
}

test("a release is public with all its files or not at all, wherever a try stops, and the next try finishes it", () => {
  for (let stopAt = 0; stopAt <= 4; stopAt++) {
    const { state, gh } = github();
    state.stopAt = stopAt;
    if (stopAt) assert.throws(() => githubRelease(gh, release), /no connection/);
    else githubRelease(gh, release);
    if (state.release && !state.release.isDraft) assert.deepEqual(state.release.files, files, `stopped at ${stopAt}`);
    state.stopAt = 0;
    githubRelease(gh, release);
    assert.deepEqual(state.release, { isDraft: false, files }, `after a stop at ${stopAt}`);
    // once more, and now GitHub does not answer the first question: there is a release, so none is made
    [state.calls, state.stopAt] = [0, 1];
    assert.throws(() => githubRelease(gh, release), /no connection/);
  }
});
