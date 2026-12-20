import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Icon } from "./icons";

const AUTOPLAY_MS = 5000;

/** Focus from the keyboard holds the carousel; focus the window gave it when opened by a click does not. */
const keyboardFocus = (el: HTMLElement) => { try { return el.matches(":focus-visible"); } catch { return true; } };

/** A few screenshots: one large picture with arrows on it, and a strip of small ones to jump to. Arrow keys work while it has focus.
 *  It moves on by itself every 5 seconds, except while the pointer or keyboard focus is on it, the large view is open, or the system asks for less motion. */
export function Carousel({ sources, label = "Screenshots" }: { sources: string[]; label?: string }) {
  const [i, setI] = useState(0);
  const [zoom, setZoom] = useState(false);
  const [held, setHeld] = useState(false);
  // Screenshots that could not be loaded (gone from the server, blocked, offline): shown as a plain panel, not a black frame.
  const [broken, setBroken] = useState<ReadonlySet<string>>(new Set());
  const fail = (src: string) => setBroken((b) => (b.has(src) ? b : new Set(b).add(src)));
  // A picture blocked at once can fail before React has put it on the page, and React drops that error event: look again once it is there.
  const failed = (src: string) => (el: HTMLImageElement | null) => { if (el && el.complete && el.naturalWidth === 0 && el.currentSrc) fail(src); };
  const many = sources.length > 1;
  // Depends on `i`, so any move (its own or a click) starts the 5 seconds again.
  useEffect(() => {
    if (!many || held || zoom || globalThis.matchMedia?.("(prefers-reduced-motion: reduce)").matches) return;
    const t = setTimeout(() => setI((n) => (n + 1) % sources.length), AUTOPLAY_MS);
    return () => clearTimeout(t);
  }, [i, many, held, zoom, sources.length]);
  // The page may hand over a new array with the same pictures on any render: start again only when the pictures change.
  const key = sources.join("\n");
  useEffect(() => { setI(0); setBroken(new Set()); }, [key]);
  if (sources.length === 0) return null;
  const go = (d: number) => setI((n) => (n + d + sources.length) % sources.length);
  return (
    <div className="gallery" role="group" aria-label={label} tabIndex={0} data-autofocus
      onMouseEnter={() => setHeld(true)} onMouseLeave={() => setHeld(false)} onFocus={(e) => setHeld(keyboardFocus(e.currentTarget))} onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) setHeld(false); }}
      onKeyDown={(e) => { if (e.key === "ArrowLeft") go(-1); else if (e.key === "ArrowRight") go(1); }}>
      <div className="gallery-stage">
        <div className="gallery-track" style={{ transform: `translateX(-${i * 100}%)` }}>
          {sources.map((src, n) => (
            <div key={src + n} className="gallery-slide" style={{ ["--shot" as string]: `url("${src}")` }} aria-hidden={n !== i}>
              {broken.has(src) ? (
                <Missing text={`${label}, ${n + 1} of ${sources.length}: couldn't be loaded`} />
              ) : (
                <button type="button" className="gallery-open" tabIndex={n === i ? 0 : -1} aria-label="View larger" title="View larger" onClick={() => setZoom(true)}>
                  <img className="gallery-img" src={src} alt={`${label}, ${n + 1} of ${sources.length}`} decoding="async" referrerPolicy="no-referrer" ref={failed(src)} onError={() => fail(src)} />
                </button>
              )}
            </div>
          ))}
        </div>
        {many && (
          <>
            <button type="button" className="gallery-nav prev" aria-label="Previous screenshot" onClick={() => go(-1)}><Icon name="chevron-left" /></button>
            <button type="button" className="gallery-nav next" aria-label="Next screenshot" onClick={() => go(1)}><Icon name="chevron-right" /></button>
            <span className="gallery-count small mono" aria-live="polite">{i + 1} / {sources.length}</span>
          </>
        )}
      </div>
      {many && (
        <div className="gallery-thumbs">
          {sources.map((s, n) => (
            <button key={s + n} type="button" className={n === i ? "gallery-thumb on" : "gallery-thumb"} aria-label={`Show screenshot ${n + 1}`} aria-current={n === i} onClick={() => setI(n)}>
              {broken.has(s) ? <span className="gallery-thumb-missing" aria-hidden="true" /> : <img src={s} alt="" loading="lazy" decoding="async" referrerPolicy="no-referrer" ref={failed(s)} onError={() => fail(s)} />}
            </button>
          ))}
        </div>
      )}
      {zoom && <Lightbox sources={sources} at={i} go={go} onClose={() => setZoom(false)} label={label} broken={broken} fail={fail} failed={failed} />}
    </div>
  );
}

/** The picture as large as the window allows. Arrow keys step, Esc or a click outside closes (and only this, not the window under it). */
/** In place of a screenshot that could not be loaded. */
function Missing({ text }: { text: string }) {
  return <div className="gallery-missing" role="img" aria-label={text}><span aria-hidden="true">This screenshot couldn't be loaded.</span></div>;
}

function Lightbox({ sources, at, go, onClose, label, broken, fail, failed }: { sources: string[]; at: number; go(d: number): void; onClose(): void; label: string; broken: ReadonlySet<string>; fail(src: string): void; failed(src: string): (el: HTMLImageElement | null) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => { ref.current?.focus(); }, []);
  return createPortal(
    <div className="lightbox" role="dialog" aria-modal="true" aria-label={`${label}, large`} ref={ref} tabIndex={-1}
      onMouseDown={(e) => e.target === e.currentTarget && onClose()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") onClose(); else if (e.key === "ArrowLeft") go(-1); else if (e.key === "ArrowRight") go(1);
      }}>
      {broken.has(sources[at]!) ? <Missing text={`${label}, ${at + 1} of ${sources.length}: couldn't be loaded`} /> : <img src={sources[at]} alt={`${label}, ${at + 1} of ${sources.length}, large`} referrerPolicy="no-referrer" ref={failed(sources[at]!)} onError={() => fail(sources[at]!)} />}
      <button type="button" className="gallery-nav close" aria-label="Close" onClick={onClose}><Icon name="x" size={16} /></button>
      {sources.length > 1 && (
        <>
          <button type="button" className="gallery-nav prev" aria-label="Previous screenshot" onClick={() => go(-1)}><Icon name="chevron-left" /></button>
          <button type="button" className="gallery-nav next" aria-label="Next screenshot" onClick={() => go(1)}><Icon name="chevron-right" /></button>
          <span className="gallery-count small mono">{at + 1} / {sources.length}</span>
        </>
      )}
    </div>,
    document.body,
  );
}
