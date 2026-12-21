/** Only pack files are installable by drag and drop; anything else dropped on the window is ignored. */
export const hzpackPaths = (paths: string[]): string[] => paths.filter((p) => p.toLowerCase().endsWith(".hzpack"));

/** Files that systems and tools drop into folders. No mod needs them, so they start out left off. */
const JUNK = /(^|\/)(thumbs\.db|desktop\.ini|__macosx\/.*|node_modules\/.*|[^/]*\.env)$/i;
export const junkFiles = (files: string[]): string[] => files.filter((f) => JUNK.test(f));
