import { useEffect, useState } from "react";
import { Icon } from "./icons";

/** A few screenshots, one at a time. Arrow keys work while the strip has focus. */
export function Carousel({ sources, label = "Screenshots" }: { sources: string[]; label?: string }) {
  const [i, setI] = useState(0);
  useEffect(() => setI(0), [sources]);
  if (sources.length === 0) return null;
  const go = (d: number) => setI((n) => (n + d + sources.length) % sources.length);
  return (
    <div className="gallery" role="group" aria-label={label} tabIndex={0}
      onKeyDown={(e) => { if (e.key === "ArrowLeft") go(-1); else if (e.key === "ArrowRight") go(1); }}>
      <img className="gallery-img" src={sources[i]} alt={`${label}, ${i + 1} of ${sources.length}`} loading="lazy" referrerPolicy="no-referrer" />
      {sources.length > 1 && (
        <div className="gallery-bar">
          <button type="button" className="icon-btn" aria-label="Previous screenshot" onClick={() => go(-1)}><Icon name="chevron-left" /></button>
          <span className="small muted" aria-live="polite">{i + 1} / {sources.length}</span>
          <button type="button" className="icon-btn" aria-label="Next screenshot" onClick={() => go(1)}><Icon name="chevron-right" /></button>
        </div>
      )}
    </div>
  );
}
