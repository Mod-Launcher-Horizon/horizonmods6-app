import { useState } from "react";

export type Comparison = { before: string; after: string };

/** The pairs among a mod's pictures: the server marks them "#before=N" and "#after=N". */
export function comparisons(sources: string[]): Comparison[] {
  const at = (side: string, n: string) => sources.find((s) => s.endsWith(`#${side}=${n}`));
  return sources.flatMap((s) => {
    const n = /#before=(\d+)$/.exec(s)?.[1];
    const after = n === undefined ? undefined : at("after", n);
    return after ? [{ before: s, after }] : [];
  });
}

/** Two pictures of the same spot under one handle: drag to see what the mod changes. */
export function Compare({ before, after }: Comparison) {
  const [at, setAt] = useState(50);
  return (
    <figure className="compare">
      <div className="compare-stage">
        <img src={after} alt="With the mod" />
        <img src={before} alt="Without the mod" className="compare-over" style={{ clipPath: `inset(0 ${100 - at}% 0 0)` }} />
        <span className="compare-tag" aria-hidden="true">Before</span>
        <span className="compare-tag compare-tag-after" aria-hidden="true">After</span>
      </div>
      <input type="range" min={0} max={100} value={at} onChange={(e) => setAt(Number(e.target.value))} aria-label="Before and after" aria-valuetext={`${at}% before`} />
      <figcaption className="sr-only">Before on the left, after on the right.</figcaption>
    </figure>
  );
}
