/** Two game builds are the same with or without zeros at the end ("1.0" is "1.0.0.0"), as for the server and the library (hz-atlas build.rs). */
const same = (a: string, b: string) => {
  const [x, y] = [a.split(".").map(Number), b.split(".").map(Number)];
  return Array.from({ length: Math.max(x.length, y.length) }, (_, i) => (x[i] ?? 0) === (y[i] ?? 0)).every(Boolean); // a part that is no number matches nothing
};

/** Whether a mod that names these game builds was made for this one. */
export const madeFor = (builds: string[], build: string) => builds.some((b) => same(b, build));
