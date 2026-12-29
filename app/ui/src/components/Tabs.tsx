import type { KeyboardEvent } from "react";

/** A row of tabs: the arrows move between them, as screen reader users expect. */
export function Tabs<T extends string>({ label, tabs, value, onChange }: { label: string; tabs: readonly (readonly [T, string])[]; value: T; onChange(v: T): void }) {
  const keys = (e: KeyboardEvent<HTMLDivElement>) => {
    const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const at = (tabs.findIndex(([id]) => id === value) + step + tabs.length) % tabs.length;
    onChange(tabs[at]![0]);
    e.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]')[at]?.focus();
  };
  return (
    <div className="mv-tabs" role="tablist" aria-label={label} onKeyDown={keys}>
      {tabs.map(([id, text]) => <button key={id} type="button" role="tab" aria-selected={value === id} tabIndex={value === id ? 0 : -1} onClick={() => onChange(id)}>{text}</button>)}
    </div>
  );
}
