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
export function Compare({ before, after, label = "Before and after" }: Comparison & { label?: string }) {
  const [at, setAt] = useState(50);
  return (
    <figure className="compare">
      <div className="compare-stage">
        <img src={after} alt="With the mod" />
        <img src={before} alt="Without the mod" className="compare-over" style={{ clipPath: `inset(0 ${100 - at}% 0 0)` }} />
        <span className="compare-tag" aria-hidden="true">Before</span>
        <span className="compare-tag compare-tag-after" aria-hidden="true">After</span>
        {/* lies over the picture, so dragging anywhere on it moves the line; the keyboard works it as any slider */}
        <input type="range" min={0} max={100} value={at} onChange={(e) => setAt(Number(e.target.value))} aria-label={label} aria-valuetext={`${at}% before`} />
        <span className="compare-line" aria-hidden="true" style={{ left: `${at}%` }}><span className="compare-grip">‹›</span></span>
      </div>
      <figcaption className="muted small compare-hint">Drag to compare: before on the left, after on the right.</figcaption>
    </figure>
  );
}

/** The pictures a gallery still shows once pairs have their slider: the first stays whatever it is, as the cover. */
export function unpaired(sources: string[]): string[] {
  const paired = new Set(comparisons(sources).flatMap((c) => [c.before, c.after]));
  return sources.filter((s, i) => i === 0 || !paired.has(s));
}
