import { useEffect, useId, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { coverArt } from "@horizon/ui";
import { Icon } from "./icons";
import { type Tone } from "../lib/status";
import { useApp, useBackend } from "../state/store";
import { useShot } from "../lib/shots";

/** One of the 16 ring pictures, picked the same way as on the website, so a mod looks alike in both. */
const ringCover = (ident: string) => `url(/covers/${([...ident].reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7) % 16) + 1}.webp)`;

// The Black theme shows --art in place of the drawn city (styles.css).
// A mod's first published screenshot when it has one, else generated art (shape data from @horizon/ui) as inline SVG: unique and stable per ident.
export function Cover({ ident, size = "card" }: { ident: string; size?: "card" | "thumb" | "panel" }) {
  const uid = useId().replace(/:/g, "");
  const shot = useShot(ident);
  const [bad, setBad] = useState<string | null>(null);
  if (shot && shot !== bad) return <img className={`cover cover-${size} cover-img`} src={shot} alt="" loading="lazy" decoding="async" onError={() => setBad(shot)} />;
  const { top, mid, glow, planet: p, stars, back, front, windows } = coverArt(ident);
  return (
    <span className={`cover cover-${size}`} style={{ "--art": ringCover(ident) } as CSSProperties} aria-hidden="true">
      <svg viewBox="0 0 200 102.4" preserveAspectRatio="xMidYMax slice" width="100%" height="100%">
        <defs>
          <linearGradient id={`s${uid}`} x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor={top} /><stop offset=".7" stopColor={mid} /><stop offset="1" stopColor={glow} stopOpacity=".55" /></linearGradient>
          <radialGradient id={`g${uid}`}><stop offset="0" stopColor={glow} stopOpacity=".55" /><stop offset="1" stopColor={glow} stopOpacity="0" /></radialGradient>
          <linearGradient id={`p${uid}`} x1="0" y1="0" x2="1" y2="1"><stop offset="0" stopColor="#fff" /><stop offset="1" stopColor={glow} /></linearGradient>
        </defs>
        <rect width="200" height="120" fill={`url(#s${uid})`} />
        {stars.map((s, i) => <circle key={i} cx={s.x} cy={s.y} r={s.r} fill="#fff" opacity={s.o} />)}
        <circle cx={p.x} cy={p.y} r={p.r * 3.2} fill={`url(#g${uid})`} />
        <path transform={`translate(${p.x} ${p.y}) rotate(${p.tilt})`} d={`M ${-p.r * 1.9} 0 A ${p.r * 1.9} ${p.r * 0.42} 0 0 1 ${p.r * 1.9} 0`} fill="none" stroke={glow} strokeWidth="1.5" strokeLinecap="round" />
        <circle cx={p.x} cy={p.y} r={p.r} fill={`url(#p${uid})`} />
        <path transform={`translate(${p.x} ${p.y}) rotate(${p.tilt})`} d={`M ${-p.r * 1.9} 0 A ${p.r * 1.9} ${p.r * 0.42} 0 0 0 ${p.r * 1.9} 0`} fill="none" stroke={glow} strokeWidth="1.5" strokeLinecap="round" />
        {back.map((b, i) => <rect key={"b" + i} x={b.x} y={96 - b.h} width={b.w} height={b.h + 30} fill={mid} opacity=".55" />)}
        {front.map((b, i) => <rect key={"f" + i} x={b.x} y={102 - b.h} width={b.w} height={b.h + 30} fill="#0a0720" />)}
        {windows.map((w, i) => <rect key={"w" + i} x={w.x} y={w.y} width="1.6" height="2.4" fill={glow} opacity=".85" />)}
        <rect y="101" width="200" height="1.4" fill={glow} opacity=".7" />
      </svg>
    </span>
  );
}

export function Status({ tone, children }: { tone: Tone; children: ReactNode }) {
  return <span className={`status status-${tone}`}><span aria-hidden="true">●</span> {children}</span>;
}

export function Switch({ checked, onChange, label, disabled, describedBy }: { checked: boolean; onChange(v: boolean): void; label: string; disabled?: boolean; describedBy?: string }) {
  return (
    <button type="button" role="switch" aria-checked={checked} aria-label={label} aria-describedby={describedBy} disabled={disabled} className="switch" onClick={() => onChange(!checked)}>
      <span className="switch-knob" />
    </button>
  );
}

export function Segmented<T extends string>({ value, options, onChange, label }: { value: T; options: { id: T; label: string }[]; onChange(v: T): void; label: string }) {
  // One stop for Tab, then the arrow keys: how every radio group works.
  const box = useRef<HTMLDivElement>(null);
  const at = Math.max(options.findIndex((o) => o.id === value), 0);
  const onKey = (e: React.KeyboardEvent) => {
    const to = { ArrowRight: at + 1, ArrowDown: at + 1, ArrowLeft: at - 1, ArrowUp: at - 1, Home: 0, End: options.length - 1 }[e.key];
    if (to === undefined || e.altKey || e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    const n = (to + options.length) % options.length;
    onChange(options[n]!.id);
    box.current?.querySelectorAll<HTMLElement>("[role=radio]")[n]?.focus();
  };
  return (
    <div ref={box} role="radiogroup" aria-label={label} className="segmented" onKeyDown={onKey}>
      {options.map((o, n) => (
        <button key={o.id} type="button" role="radio" aria-checked={o.id === value} tabIndex={n === at ? 0 : -1} className={o.id === value ? "on" : ""} onClick={() => onChange(o.id)}>{o.label}</button>
      ))}
    </div>
  );
}

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return <div className="empty"><strong>{title}</strong>{children && <p>{children}</p>}</div>;
}

/** Modal with Escape to close, focus moved in on open and restored on close. */
export function Modal({ title, onClose, children, wide, mid }: { title: string; onClose(): void; children: ReactNode; wide?: boolean; mid?: boolean }) {
  const id = useId();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    (ref.current?.querySelector<HTMLElement>("[data-autofocus]") ?? ref.current?.querySelector<HTMLElement>("button"))?.focus();
    return () => prev?.focus();
  }, []);
  // A click on plain text takes the focus out of the dialog; the keys still belong to the one on top.
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const box = ref.current;
      if (!box || box.contains(document.activeElement) || [...document.querySelectorAll('[role="dialog"]')].at(-1) !== box) return;
      if (e.key === "Escape") close.current();
      else if (e.key === "Tab") { e.preventDefault(); box.querySelector<HTMLElement>("a[href],button:not(:disabled),input,select,textarea")?.focus(); }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);
  const trap = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") { e.stopPropagation(); onClose(); }
    if (e.key !== "Tab" || !ref.current) return;
    const f = [...ref.current.querySelectorAll<HTMLElement>("a[href],button:not(:disabled),input,select,textarea")];
    const first = f[0], last = f[f.length - 1];
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last?.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first?.focus(); }
  };
  // The second click of a double click on the button that opened it lands here (detail 2): that one does not close it.
  // Rendered on <body>: a fixed overlay inside an animated page would be sized by that page, not by the window.
  return createPortal(
    <div className="scrim" onMouseDown={(e) => e.target === e.currentTarget && e.detail < 2 && onClose()}>
      <div ref={ref} tabIndex={-1} role="dialog" aria-modal="true" aria-labelledby={id} className={wide ? "dialog dialog-wide" : mid ? "dialog dialog-mid" : "dialog"} onKeyDown={trap}>
        <div className="dialog-head"><h2 id={id}>{title}</h2><button type="button" className="icon-btn" onClick={onClose} aria-label="Close" title="Close (Esc)"><Icon name="x" size={16} /></button></div>
        <div className="dialog-body">{children}</div>
      </div>
    </div>,
    document.body,
  );
}

/** `danger` (the default) is for things that cannot be undone; pass false for an ordinary yes. */
export function Confirm({ title, children, confirmLabel, onConfirm, onClose, danger = true }: { title: string; children: ReactNode; confirmLabel: string; onConfirm(): void; onClose(): void; danger?: boolean }) {
  return (
    <Modal title={title} onClose={onClose}>
      <div className="stack">{children}</div>
      <div className="row-end">
        <button type="button" className="btn btn-ghost" onClick={onClose}>Cancel</button>
        <button type="button" className={danger ? "btn btn-danger" : "btn btn-primary"} onClick={() => { onConfirm(); onClose(); }}>{confirmLabel}</button>
      </div>
    </Modal>
  );
}

/** The game's icon, or the HorizonMods mark until a game folder has been chosen. */
export function GameIcon({ src, size = 28 }: { src?: string | null; size?: number }) {
  return <img className="game-icon" src={src ?? "/logo.png"} width={size} height={size} alt="" />;
}

/** The player picks the game's .exe (any file name); the icon shows up as soon as it is added. */
export function ChooseGameFolder({ label = "Choose game folder" }: { label?: string }) {
  const backend = useBackend();
  const refresh = useApp((s) => s.refresh);
  const act = useApp((s) => s.act);
  const pick = async () => {
    const path = await backend.system.pickFolder();
    if (path) await act(() => backend.game.addFolder(path), "Game added").then(refresh);
  };
  return <button type="button" className="btn" onClick={() => void pick()}>{label}</button>;
}

/** Orbit ring from the logo: a track around its child plus an arc and a small star at the progress point. `null` = idle (track only). */
export function OrbitRing({ value, size = 72, children }: { value: number | null; size?: number; children: ReactNode }) {
  const c = size / 2, r = size / 2 - 4, len = 2 * Math.PI * r;
  // Starts at the beginning of the line (12 o'clock) and rides along it: the first frame is drawn at 0, the next one at the target so the CSS transition has something to travel.
  const [v, setV] = useState(0);
  useEffect(() => {
    if (value === null) { setV(0); return; }
    const id = requestAnimationFrame(() => setV(value));
    return () => cancelAnimationFrame(id);
  }, [value]);
  return (
    <span className="orbit" style={{ width: size, height: size }}>
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} aria-hidden="true">
        <circle className="orbit-track" cx={c} cy={c} r={r} />
        {value !== null && <circle className="orbit-arc" cx={c} cy={c} r={r} strokeDasharray={`${len * v} ${len}`} transform={`rotate(-90 ${c} ${c})`} />}
        {value !== null && <g className="orbit-rider" style={{ transform: `rotate(${v * 360}deg)`, transformOrigin: `${c}px ${c}px` }}><path className="orbit-star" transform={`translate(${c} ${c - r})`} d="M0-6 1.6-1.6 6 0 1.6 1.6 0 6-1.6 1.6-6 0-1.6-1.6Z" /></g>}
      </svg>
      <span className="orbit-in">{children}</span>
    </span>
  );
}
