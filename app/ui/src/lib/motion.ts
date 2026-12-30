import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";

/** False where the system asks for less motion, and where that cannot be asked: then nothing moves by itself. */
export const moves = () => globalThis.matchMedia?.("(prefers-reduced-motion: no-preference)").matches === true;

/** A number that counts up to its value, from the one it showed before; at first from most of the way there, so it never reads as nothing. */
export function useCountUp(value: number, ms = 450): number {
  const [shown, setShown] = useState(() => (moves() ? Math.floor(value * 0.7) : value));
  const from = useRef(shown);
  useEffect(() => {
    const start = from.current;
    if (!moves() || start === value) { from.current = value; setShown(value); return; }
    const began = performance.now();
    let frame = requestAnimationFrame(function step(now) {
      const t = Math.min(1, Math.max(0, (now - began) / ms));
      from.current = Math.round(start + (value - start) * (1 - (1 - t) ** 3));
      setShown(from.current);
      if (t < 1) frame = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(frame);
  }, [value, ms]);
  return shown;
}

/** Puts the place of the chosen item into --ink-x, -y, -w and -h of the box around it, so that one marker can slide between items. */
export function useInk(box: RefObject<HTMLElement | null>, chosen: string) {
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const place = () => {
      const on = el.querySelector<HTMLElement>(chosen);
      if (!on?.offsetWidth) { delete el.dataset.ink; return; } // not laid out: the items keep their own mark
      for (const [k, v] of [["x", on.offsetLeft], ["y", on.offsetTop], ["w", on.offsetWidth], ["h", on.offsetHeight]] as const) el.style.setProperty(`--ink-${k}`, `${v}px`);
      el.dataset.ink = "";
    };
    place();
    if (typeof ResizeObserver === "undefined") return;
    const sizes = new ResizeObserver(place);
    sizes.observe(el);
    for (const c of el.children) sizes.observe(c);
    return () => sizes.disconnect();
  });
}

/** True from the moment the box has been on screen; where that cannot be told, or nothing moves, it is true at once. */
export function useSeen(box: RefObject<Element | null>): boolean {
  const [seen, setSeen] = useState(() => !moves() || typeof IntersectionObserver === "undefined");
  useEffect(() => {
    if (seen || !box.current) return;
    const watch = new IntersectionObserver((e) => { if (e.some((x) => x.isIntersecting)) setSeen(true); }, { threshold: 0.2 });
    watch.observe(box.current);
    return () => watch.disconnect();
  });
  return seen;
}

/** Counts the changes in the wanted way, never the first look: used as a key, so that each one plays again. 0 once it is over. */
export function useChanged<T>(value: T, wanted: (before: T, now: T) => boolean = (a, b) => a !== b): number {
  const before = useRef(value);
  const times = useRef(0);
  const [on, setOn] = useState(0);
  useEffect(() => {
    const was = before.current;
    before.current = value;
    if (was !== value && wanted(was, value)) setOn(++times.current);
  }, [value]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!on) return;
    const t = setTimeout(() => setOn(0), 900);
    return () => clearTimeout(t);
  }, [on]);
  return on;
}

/**
 * Children marked data-flip slide from where they were to where they are now, after a reorder, a sort or a filter. With `arrive`, those
 * that were not there before fade in one after another. A box of another width has wrapped differently, so nothing slides then.
 */
export function useFlip(box: RefObject<HTMLElement | null>, arrive = false) {
  const last = useRef(new Map<string, { x: number; y: number }>());
  const width = useRef(0);
  useLayoutEffect(() => {
    const now = new Map<string, { x: number; y: number }>();
    const same = width.current === (box.current?.offsetWidth ?? 0);
    width.current = box.current?.offsetWidth ?? 0;
    let fresh = 0;
    for (const c of box.current?.querySelectorAll<HTMLElement>("[data-flip]") ?? []) {
      const at = { x: c.offsetLeft, y: c.offsetTop };
      const was = last.current.get(c.dataset.flip!);
      now.set(c.dataset.flip!, at);
      if (!was && arrive && moves()) c.animate?.([{ opacity: 0, transform: "translateY(6px)" }, { opacity: 1, transform: "none" }], { duration: 240, delay: Math.min(fresh++, 5) * 30, easing: "ease-out", fill: "backwards" });
      if (was && same && (was.x !== at.x || was.y !== at.y) && moves()) c.animate?.([{ transform: `translate(${was.x - at.x}px, ${was.y - at.y}px)` }, { transform: "none" }], { duration: 240, easing: "ease-out" });
    }
    last.current = now;
  });
}
