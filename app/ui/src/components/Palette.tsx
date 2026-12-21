import { useMemo, useRef, useState } from "react";
import { useNavigate } from "react-router";
import { useApp } from "../state/store";
import { bundleCode } from "../lib/share";
import { Modal } from "./ui";

type Item = { id: string; label: string; hint: string; run(): void };

export function Palette() {
  const navigate = useNavigate();
  const { setPalette, mods, launchGame, resetToStock, autoSort, select } = {
    setPalette: useApp((s) => s.setPalette), mods: useApp((s) => s.mods), launchGame: useApp((s) => s.launchGame),
    resetToStock: useApp((s) => s.resetToStock), autoSort: useApp((s) => s.autoSort), select: useApp((s) => s.select),
  };
  const [q, setQ] = useState("");
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const close = () => setPalette(false);

  const items = useMemo<Item[]>(() => {
    const go = (hint: string, path: string): Item => ({ id: `go-${path}`, label: hint, hint: "Go to", run: () => navigate(path) });
    return [
      go("Home", "/"), go("Discover", "/discover"), go("Garage", "/garage"), go("Sequence", "/sequence"), go("Loadouts", "/loadouts"),
      go("Transfers", "/transfers"), go("Updates", "/updates"), go("Workshop", "/workshop"), go("Settings", "/settings"),
      { id: "a-launch", label: "Launch with mods", hint: "Action", run: () => void launchGame("modded") },
      { id: "a-stock", label: "Launch stock", hint: "Action", run: () => void launchGame("stock") },
      { id: "a-safe", label: "Safe launch", hint: "Action", run: () => void launchGame("safe") },
      { id: "a-reset", label: "Reset to stock", hint: "Action", run: () => void resetToStock() },
      { id: "a-sort", label: "Auto-sort sequence", hint: "Action", run: () => void autoSort() },
      ...mods.map((m) => ({ id: `m-${m.ident}`, label: m.title, hint: "Mod", run: () => { select(m.ident); navigate("/garage"); } })),
    ];
  }, [mods, navigate, launchGame, resetToStock, autoSort, select]);

  const code = bundleCode(q);
  const shown = [
    ...items.filter((i) => i.label.toLowerCase().includes(q.trim().toLowerCase())),
    ...(code ? [{ id: "bundle", label: `Open the bundle ${code}`, hint: "Bundle", run: () => navigate(`/bundle/${code}`) }] : []),
  ].slice(0, 12);
  const run = (i?: Item) => { if (i) { close(); i.run(); } };
  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") { e.preventDefault(); setActive((a) => Math.min(a + 1, shown.length - 1)); }
    else if (e.key === "ArrowUp") { e.preventDefault(); setActive((a) => Math.max(a - 1, 0)); }
    else if (e.key === "Enter") { e.preventDefault(); run(shown[active]); }
  };

  return (
    <Modal title="Command palette" onClose={close}>
      <input
        ref={input} data-autofocus role="combobox" aria-expanded="true" aria-controls="palette-list" aria-label="Search commands and mods"
        aria-activedescendant={shown[active] ? `pal-${shown[active].id}` : undefined} className="input" placeholder="Type a command or mod name"
        value={q} onChange={(e) => { setQ(e.target.value); setActive(0); }} onKeyDown={onKey}
      />
      <ul id="palette-list" role="listbox" aria-label="Results" className="palette-list">
        {shown.map((i, n) => (
          <li key={i.id} id={`pal-${i.id}`} role="option" aria-selected={n === active} className={n === active ? "on" : ""} onClick={() => run(i)}>
            <span>{i.label}</span><span className="mono muted">{i.hint}</span>
          </li>
        ))}
        {shown.length === 0 && <li className="muted" role="presentation">No matches</li>}
      </ul>
    </Modal>
  );
}
