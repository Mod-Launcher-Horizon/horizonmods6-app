const ending = (paths: string[], end: string): string[] => paths.filter((p) => p.toLowerCase().endsWith(end));
/** Only pack files are installable by drag and drop. */
export const hzpackPaths = (paths: string[]): string[] => ending(paths, ".hzpack");

/** What dropping these files does: mods are installed, loadouts imported, and the rest is saves where the screen asks for them or left out. */
export type Dropped = { packs: string[]; loadouts: string[]; other: string[] };
export function sortDropped(paths: string[]): Dropped {
  const packs = hzpackPaths(paths), loadouts = ending(paths, ".hzloadout");
  return { packs, loadouts, other: paths.filter((p) => !packs.includes(p) && !loadouts.includes(p)) };
}
/** Said while the files are held over the window. */
export function dropWords({ packs, loadouts, other }: Dropped): string {
  const some = (n: number, what: string) => (n === 1 ? `this ${what}` : `${n} ${what}s`);
  const does = [packs.length > 0 && `install ${some(packs.length, "mod")}`, loadouts.length > 0 && `import ${some(loadouts.length, "loadout")}`].filter(Boolean).join(" and ");
  if (!does) return "Only mods (.hzpack) and loadouts (.hzloadout) can be dropped here";
  return `Drop to ${does}${other.length === 0 ? "" : other.length === 1 ? ". The other file is left out" : `. ${other.length} other files are left out`}`;
}

/** Files that systems and tools drop into folders. No mod needs them, so they start out left off. */
const JUNK = /(^|\/)(thumbs\.db|desktop\.ini|__macosx\/.*|node_modules\/.*|[^/]*\.env)$/i;
export const junkFiles = (files: string[]): string[] => files.filter((f) => JUNK.test(f));
