import { useEffect, useId, useRef, type ReactNode } from "react";
import { cover, type Tone } from "../lib/status";
import { useApp, useBackend } from "../state/store";

export function Cover({ ident, size = "card" }: { ident: string; size?: "card" | "thumb" | "panel" }) {
  const { sky, sun } = cover(ident);
  return (
    <span className={`cover cover-${size}`} style={{ "--sky": sky, "--sun": sun } as React.CSSProperties} aria-hidden="true">
      <span className="cover-sun" />
    </span>
  );
}

export function Status({ tone, children }: { tone: Tone; children: ReactNode }) {
  return <span className={`status status-${tone}`}><span aria-hidden="true">●</span> {children}</span>;
}

export function Switch({ checked, onChange, label, disabled }: { checked: boolean; onChange(v: boolean): void; label: string; disabled?: boolean }) {
  return (
    <button type="button" role="switch" aria-checked={checked} aria-label={label} disabled={disabled} className="switch" onClick={() => onChange(!checked)}>
      <span className="switch-knob" />
    </button>
  );
}

export function Segmented<T extends string>({ value, options, onChange, label }: { value: T; options: { id: T; label: string }[]; onChange(v: T): void; label: string }) {
  return (
    <div role="radiogroup" aria-label={label} className="segmented">
      {options.map((o) => (
        <button key={o.id} type="button" role="radio" aria-checked={o.id === value} className={o.id === value ? "on" : ""} onClick={() => onChange(o.id)}>{o.label}</button>
      ))}
    </div>
  );
}

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return <div className="empty"><strong>{title}</strong>{children && <p>{children}</p>}</div>;
}

/** Modal with Escape to close, focus moved in on open and restored on close. */
export function Modal({ title, onClose, children, side }: { title: string; onClose(): void; children: ReactNode; side?: boolean }) {
  const id = useId();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    (ref.current?.querySelector<HTMLElement>("[data-autofocus]") ?? ref.current?.querySelector<HTMLElement>("button"))?.focus();
    return () => prev?.focus();
  }, []);
  const trap = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") { e.stopPropagation(); onClose(); }
    if (e.key !== "Tab" || !ref.current) return;
    const f = [...ref.current.querySelectorAll<HTMLElement>("a[href],button:not(:disabled),input,select,textarea")];
    const first = f[0], last = f[f.length - 1];
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last?.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first?.focus(); }
  };
  return (
    <div className="scrim" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div ref={ref} role="dialog" aria-modal="true" aria-labelledby={id} className={side ? "dialog dialog-side" : "dialog"} onKeyDown={trap}>
        <div className="dialog-head"><h2 id={id}>{title}</h2><button type="button" className="btn btn-ghost" onClick={onClose}>Close</button></div>
        {children}
      </div>
    </div>
  );
}

export function Confirm({ title, children, confirmLabel, onConfirm, onClose }: { title: string; children: ReactNode; confirmLabel: string; onConfirm(): void; onClose(): void }) {
  return (
    <Modal title={title} onClose={onClose}>
      <div className="stack">{children}</div>
      <div className="row-end">
        <button type="button" className="btn btn-ghost" onClick={onClose}>Cancel</button>
        <button type="button" className="btn btn-danger" onClick={() => { onConfirm(); onClose(); }}>{confirmLabel}</button>
      </div>
    </Modal>
  );
}

/** The game's icon, or the HorizonMods mark until a game folder has been chosen. */
export function GameIcon({ src, size = 28 }: { src?: string | null; size?: number }) {
  return <img className="game-icon" src={src ?? "/logo.png"} width={size} height={size} alt="" />;
}

/** The player picks the game's .exe (any file name); the icon shows up as soon as it is added. */
export function ChooseGameFolder({ label = "Choose game .exe" }: { label?: string }) {
  const backend = useBackend();
  const refresh = useApp((s) => s.refresh);
  const act = useApp((s) => s.act);
  const pick = async () => {
    const path = await backend.system.pickFile(["exe"]);
    if (path) await act(() => backend.game.addFolder(path), "Game added").then(refresh);
  };
  return <button type="button" className="btn" onClick={() => void pick()}>{label}</button>;
}

/** Orbit ring from the logo: a track around its child plus an arc and a small star at the progress point. `null` = idle (track only). */
export function OrbitRing({ value, size = 72, children }: { value: number | null; size?: number; children: ReactNode }) {
  const c = size / 2, r = size / 2 - 4, len = 2 * Math.PI * r, v = value ?? 0, a = -Math.PI / 2 + 2 * Math.PI * v;
  const sx = c + r * Math.cos(a), sy = c + r * Math.sin(a);
  return (
    <span className="orbit" style={{ width: size, height: size }}>
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} aria-hidden="true">
        <circle className="orbit-track" cx={c} cy={c} r={r} />
        {value !== null && <circle className="orbit-arc" cx={c} cy={c} r={r} strokeDasharray={`${len * v} ${len}`} transform={`rotate(-90 ${c} ${c})`} />}
        {value !== null && <path className="orbit-star" transform={`translate(${sx} ${sy})`} d="M0-6 1.6-1.6 6 0 1.6 1.6 0 6-1.6 1.6-6 0-1.6-1.6Z" />}
      </svg>
      <span className="orbit-in">{children}</span>
    </span>
  );
}
