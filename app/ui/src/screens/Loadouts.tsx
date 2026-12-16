import { useState } from "react";
import { Confirm, Empty } from "../components/ui";
import type { Loadout } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";

export function Loadouts() {
  const backend = useBackend();
  const { loadouts, act, refresh, activate } = { loadouts: useApp((s) => s.loadouts), act: useApp((s) => s.act), refresh: useApp((s) => s.refresh), activate: useApp((s) => s.activateLoadout) };
  const [name, setName] = useState("");
  const [del, setDel] = useState<Loadout | null>(null);
  const run = async (fn: () => Promise<unknown>, ok?: string) => { if ((await act(fn, ok)) !== undefined) await refresh(); };
  const exportOne = async (l: Loadout) => {
    const dir = await backend.system.pickFolder();
    if (dir) await run(() => backend.loadouts.exportTo(l.id, `${dir}/${l.name}.hzloadout`), "Loadout exported");
  };
  const importOne = async () => {
    const path = await backend.system.pickFile(["hzloadout"]);
    if (path) await run(() => backend.loadouts.importFrom(path), "Loadout imported");
  };

  return (
    <div className="page wide">
      <div className="row-between"><h1>Loadouts</h1><button type="button" className="btn" onClick={() => void importOne()}>Import loadout</button></div>
      <p className="muted small">A loadout remembers which mods are on, their order, options and pinned versions.</p>
      <form className="toolbar" onSubmit={(e) => { e.preventDefault(); void run(() => backend.loadouts.create(name), "Loadout created").then(() => setName("")); }}>
        <label className="grow"><span className="sr-only">New loadout name</span><input className="input" placeholder="New loadout name" value={name} onChange={(e) => setName(e.target.value)} /></label>
        <button type="submit" className="btn btn-primary" disabled={!name.trim()}>Create</button>
      </form>
      {loadouts.length === 0 ? <Empty title="No loadouts yet">Create one to save your current setup.</Empty> : (
        <ul className="rows">
          {loadouts.map((l) => (
            <li key={l.id} className={`row-card${l.active ? " is-active" : ""}`}>
              <div className="grow"><strong>{l.name}</strong> {l.active && <span className="status status-ok">Active</span>}<br /><span className="muted small">{l.enabledCount} {l.enabledCount === 1 ? "mod" : "mods"} on{l.active ? " · what you play with now" : ""}</span></div>
              <button type="button" className="btn btn-s btn-primary" disabled={l.active} aria-label={`Activate ${l.name}`} onClick={() => void activate(l.id)}>Activate</button>
              <button type="button" className="btn btn-s btn-ghost" aria-label={`Duplicate ${l.name}`} onClick={() => void run(() => backend.loadouts.duplicate(l.id), "Loadout duplicated")}>Duplicate</button>
              <button type="button" className="btn btn-s btn-ghost" aria-label={`Export ${l.name}`} onClick={() => void exportOne(l)}>Export</button>
              <button type="button" className="btn btn-s btn-ghost btn-danger" aria-label={`Delete ${l.name}`} onClick={() => setDel(l)}>Delete</button>
            </li>
          ))}
        </ul>
      )}
      {del && <Confirm title={`Delete “${del.name}”?`} confirmLabel="Delete" onClose={() => setDel(null)} onConfirm={() => void run(() => backend.loadouts.remove(del.id), "Loadout deleted")}><p>Your installed mods are not touched.</p></Confirm>}
    </div>
  );
}
