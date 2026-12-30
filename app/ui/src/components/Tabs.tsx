import { useRef, type ReactNode } from "react";
import { useInk } from "../lib/motion";
import { tabKeys } from "../lib/tabs";

/** A row of tabs; the arrows, Home and End move between them. `id` names them, so the panels can say which tab they belong to. */
export function Tabs<T extends string>({ id, label, tabs, value, onChange, panel }: { id: string; label: string; tabs: readonly (readonly [T, ReactNode])[]; value: T; onChange(v: T): void; panel(v: T): string }) {
  const box = useRef<HTMLDivElement>(null);
  useInk(box, '[aria-selected="true"]');
  return (
    <div ref={box} className="mv-tabs" role="tablist" aria-label={label} onKeyDown={tabKeys}>
      {tabs.map(([t, text]) => <button key={t} id={`${id}-tab-${t}`} type="button" role="tab" aria-controls={panel(t)} aria-selected={value === t} tabIndex={value === t ? 0 : -1} onClick={() => onChange(t)}>{text}</button>)}
    </div>
  );
}
