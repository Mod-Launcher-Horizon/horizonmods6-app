import { useEffect, useRef, useState } from "react";
import { moves } from "../lib/motion";
import { useApp, type Toast } from "../state/store";
import { Icon } from "./icons";

const TOAST_ICON = { ok: "check", error: "alert", info: "info" } as const;

/**
 * A notification: gone by itself after a few seconds (errors stay longer), and it waits while the pointer or focus is on it.
 * A sticky one stays until closed.
 */
function ToastItem({ t, onDismiss }: { t: Toast; onDismiss(): void }) {
  const [hold, setHold] = useState(false);
  const close = useRef(onDismiss);
  close.current = onDismiss;
  const [leaving, setLeaving] = useState(false);
  /** It folds away before it goes; where nothing moves it goes at once. */
  const leave = () => { if (!moves()) return close.current(); setLeaving(true); window.setTimeout(() => close.current(), 160); };
  const go = useRef(leave);
  go.current = leave;
  useEffect(() => {
    if (hold || t.sticky || t.kind === "error") return;
    const id = window.setTimeout(() => go.current(), t.action ? 10_000 : 5_000);
    return () => window.clearTimeout(id);
  }, [hold, t.id, t.kind, t.sticky, t.action]);
  return (
    <div className={`toast toast-${t.kind}${leaving ? " leaving" : ""}`} onMouseEnter={() => setHold(true)} onMouseLeave={() => setHold(false)} onFocus={() => setHold(true)} onBlur={() => setHold(false)}>
      <span className="toast-ico" aria-hidden="true"><Icon name={TOAST_ICON[t.kind]} /></span>
      <span className="toast-text">{t.text}</span>
      {t.action && <button type="button" className="btn btn-s" onClick={() => { t.action?.run(); leave(); }}>{t.action.label}</button>}
      <button type="button" className="icon-btn toast-x" onClick={leave} aria-label="Dismiss notification" title="Dismiss"><Icon name="x" size={14} /></button>
    </div>
  );
}

/** The notifications, in a row of their own at the bottom. Every screen that uses `act()` needs it: a failed call says so only here. */
export function Toasts() {
  const toasts = useApp((s) => s.toasts);
  const dismiss = useApp((s) => s.dismissToast);
  // how tall the messages at the bottom are right now, so windows over the app end above them
  const [toastRow, setToastRow] = useState<HTMLDivElement | null>(null);
  useEffect(() => {
    if (!toastRow || typeof ResizeObserver === "undefined") return;
    const root = document.documentElement.style;
    const watch = new ResizeObserver(() => root.setProperty("--toasts-h", `${toastRow.offsetHeight}px`));
    watch.observe(toastRow);
    return () => { watch.disconnect(); root.removeProperty("--toasts-h"); };
  }, [toastRow]);
  // the newest is the last one: with several lasting messages above it, it would start out of sight
  const newest = toasts.at(-1)?.id;
  useEffect(() => { if (toastRow && newest !== undefined) toastRow.scrollTop = toastRow.scrollHeight; }, [toastRow, newest]);
  return (
    <div ref={setToastRow} className="toasts" role="region" aria-label="Notifications" aria-live="polite">
      {toasts.map((t) => <ToastItem key={t.id} t={t} onDismiss={() => dismiss(t.id)} />)}
    </div>
  );
}
