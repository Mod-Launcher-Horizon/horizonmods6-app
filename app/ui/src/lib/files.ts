/** Only pack files are installable by drag and drop; anything else dropped on the window is ignored. */
export const hzpackPaths = (paths: string[]): string[] => paths.filter((p) => p.toLowerCase().endsWith(".hzpack"));
