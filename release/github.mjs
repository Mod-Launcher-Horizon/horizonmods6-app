// The tag's GitHub release with the Linux packages. Nobody sees it before every file is there: it is a draft until then, and a
// try that stopped anywhere is taken up again by the next one. `gh` runs the GitHub CLI and throws when it fails: no answer ends the
// run, and is not taken for "there is no release yet", which would make a second draft beside the first.
export function githubRelease(gh, { repo, tag, title, notes, files }) {
  const there = JSON.parse(gh("release", "list", "-R", repo, "--json", "tagName,isDraft", "--limit", "1000")).find((r) => r.tagName === tag);
  if (!there) gh("release", "create", tag, "-R", repo, "--verify-tag", "--draft", "--title", title, "--notes", notes);
  gh("release", "upload", tag, ...files, "-R", repo, "--clobber");
  if (there?.isDraft ?? true) gh("release", "edit", tag, "-R", repo, "--draft=false");
}
