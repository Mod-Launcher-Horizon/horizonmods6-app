/** Orders two version numbers the way semver does: `1.0.0-beta.2` < `1.0.0-beta.10` < `1.0.0`. What follows a "+" does not count. */
export function compareRev(a: string, b: string): number {
  const read = (v: string) => {
    const [main = "", ...pre] = v.split("+")[0]!.split("-");
    return { n: main.split(".").map(Number), pre: pre.length ? pre.join("-").split(".") : [] };
  };
  const x = read(a), y = read(b);
  for (let i = 0; i < 3; i++) if ((x.n[i] ?? 0) !== (y.n[i] ?? 0)) return (x.n[i] ?? 0) - (y.n[i] ?? 0);
  if (!x.pre.length || !y.pre.length) return y.pre.length - x.pre.length;
  for (let i = 0; i < Math.max(x.pre.length, y.pre.length); i++) {
    const p = x.pre[i], q = y.pre[i];
    if (p === undefined || q === undefined) return p === undefined ? -1 : 1;
    if (p === q) continue;
    const pn = /^\d+$/.test(p), qn = /^\d+$/.test(q);
    return pn && qn ? Number(p) - Number(q) : pn ? -1 : qn ? 1 : p < q ? -1 : 1;
  }
  return 0;
}
