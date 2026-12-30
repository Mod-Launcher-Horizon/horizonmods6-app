import { useState } from "react";
import { Confirm, Empty, Modal } from "../components/ui";
import type { Loadout, SharedLoadout } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";

export function Loadouts() {
  const backend = useBackend();
  const get = useApp((s) => s.installFromCatalog);
  const { loadouts, act, refresh, activate, toast } = { loadouts: useApp((s) => s.loadouts), act: useApp((s) => s.act), refresh: useApp((s) => s.refresh), activate: useApp((s) => s.activateLoadout), toast: useApp((s) => s.toast) };
  const [name, setName] = useState("");
  const [del, setDel] = useState<Loadout | null>(null);
  const [shared, setShared] = useState<(SharedLoadout & { name: string }) | null>(null);
  const [sharing, setSharing] = useState(false);
  const [edit, setEdit] = useState<{ id: string; name: string } | null>(null);
  const run = async (fn: () => Promise<unknown>, ok?: string) => {
    const done = (await act(async () => { await fn(); return true; }, ok)) === true;
    if (done) await refresh();
    return done;
  };
  const exportOne = async (l: Loadout) => {
    const dir = await backend.system.pickFolder();
    if (dir) await run(() => backend.loadouts.exportTo(l.id, `${dir}/${fileName(l.name)}.hzloadout`), "Loadout exported");
  };
  const shareOne = async (l: Loadout) => {
    setSharing(true);
    const s = await act(() => backend.loadouts.share(l.id));
    setSharing(false);
    if (s) setShared({ ...s, name: l.name });
  };
  const copy = (text: string, done: string) => void act(async () => { await navigator.clipboard.writeText(text); return true; }, done);
  const stopSharing = async (code: string) => {
    if ((await act(async () => { await backend.loadouts.unshare(code); return true; }, "The code no longer opens")) === true) setShared(null);
  };
  const importOne = async () => {
    const path = await backend.system.pickFile(["hzloadout"]);
    if (!path) return;
    const l = await act(() => backend.loadouts.importFrom(path));
    if (l === undefined) return;
    await refresh();
    const notes = importNotes(l);
    toast(notes.length ? "error" : "ok", notes.length ? `Loadout imported. ${notes.join(" ")}` : "Loadout imported", notes.length > 0);
  };

  return (
    <div className="page wide">
      <div className="row-between"><h1>Loadouts</h1><button type="button" className="btn" onClick={() => void importOne()}>Import loadout</button></div>
      <p className="muted small">A loadout remembers which mods are on, their order, options and pinned versions.</p>
      <form className="toolbar" onSubmit={(e) => { e.preventDefault(); void run(() => backend.loadouts.create(name), "Loadout created").then((ok) => { if (ok) setName(""); }); }}>
        <label className="grow"><span className="sr-only">New loadout name</span><input className="input" placeholder="New loadout name" value={name} onChange={(e) => setName(e.target.value)} /></label>
        <button type="submit" className="btn btn-primary" disabled={!name.trim()}>Create</button>
      </form>
      {loadouts.length === 0 ? <Empty title="No loadouts yet">Create one to save your current setup.</Empty> : (
        <ul className="rows">
          {loadouts.map((l) => (
            <li key={l.id} className={`row-card${l.active ? " is-active" : ""}`}>
              <div className="grow">{edit?.id === l.id ? (
                <form className="ws-row" onSubmit={(e) => { e.preventDefault(); void run(() => backend.loadouts.rename(l.id, edit.name), "Loadout renamed").then((ok) => { if (ok) setEdit(null); }); }} onKeyDown={(e) => { if (e.key === "Escape") setEdit(null); }}>
                  <label><span className="sr-only">New name for {l.name}</span><input className="input" autoFocus maxLength={60} value={edit.name} onChange={(e) => setEdit({ id: l.id, name: e.target.value })} /></label>
                  <button type="submit" className="btn btn-s btn-primary" disabled={!edit.name.trim()}>Save</button>
                  <button type="button" className="btn btn-s btn-ghost" onClick={() => setEdit(null)}>Cancel</button>
                </form>
              ) : <strong>{l.name}</strong>} {l.active && <span className="status status-ok">Active</span>}<br /><span className="muted small">{l.enabledCount} {l.enabledCount === 1 ? "mod" : "mods"} on{l.active ? " · what you play with now" : ""}</span>
                {(l.missing?.length ?? 0) > 0 && <><br /><span className="small text-warn">Not installed, so left out: {l.missing!.join(", ")}. </span> <button type="button" className="btn btn-s" onClick={() => { for (const m of l.missing!) void get(m); }}>{l.missing!.length === 1 ? "Get it" : "Get them"}</button></>}
                {(l.revokedPins?.length ?? 0) > 0 && <><br /><span className="small text-warn">Pins a revoked version ({l.revokedPins!.join(", ")}): the newest safe version runs instead.</span></>}
              </div>
              <button type="button" className="btn btn-s btn-primary" disabled={l.active} aria-label={`Activate ${l.name}`} onClick={() => void activate(l.id)}>Activate</button>
              <button type="button" className="btn btn-s btn-ghost" aria-label={`Rename ${l.name}`} onClick={() => setEdit({ id: l.id, name: l.name })}>Rename</button>
              <button type="button" className="btn btn-s btn-ghost" aria-label={`Duplicate ${l.name}`} onClick={() => void run(() => backend.loadouts.duplicate(l.id), "Loadout duplicated")}>Duplicate</button>
              <button type="button" className="btn btn-s btn-ghost" aria-label={`Export ${l.name}`} onClick={() => void exportOne(l)}>Export</button>
              <button type="button" className="btn btn-s btn-ghost" aria-label={`Share ${l.name}`} disabled={sharing} onClick={() => void shareOne(l)}>Share</button>
              <button type="button" className="btn btn-s btn-ghost btn-danger" aria-label={`Delete ${l.name}`} onClick={() => setDel(l)}>Delete</button>
            </li>
          ))}
        </ul>
      )}
      {shared && (
        <Modal title={`Share “${shared.name}”`} onClose={() => setShared(null)}>
          <p>Your friend types <strong className="mono">{shared.code}</strong> into the search of Discover, or opens <span className="mono">{shared.link}</span>. They choose what to install.</p>
          <div className="toolbar">
            <button type="button" className="btn btn-primary" onClick={() => copy(shared.code, "Code copied")}>Copy code</button>
            <button type="button" className="btn" onClick={() => copy(shared.link, "Link copied")}>Copy link</button>
          </div>
          <p className="small">In it ({shared.shared.length}): {shared.shared.join(", ")}.</p>
          {shared.leftOut.length > 0 && (
            <div className="note note-warn" role="note">
              <strong>Left out ({shared.leftOut.length})</strong>
              <ul aria-label="Left out">{shared.leftOut.map((m, i) => <li key={i}>{m.title}: {m.why}</li>)}</ul>
            </div>
          )}
          <p className="small muted">Only the mods that are on are shared, not their versions, options or order. Anyone with the code sees the loadout’s name and your user name.</p>
          <button type="button" className="btn btn-s btn-ghost btn-danger" onClick={() => void stopSharing(shared.code)}>Delete this code</button>
        </Modal>
      )}
      {del && <Confirm title={`Delete “${del.name}”?`} confirmLabel="Delete" onClose={() => setDel(null)} onConfirm={() => void run(() => backend.loadouts.remove(del.id), "Loadout deleted")}><p>Your installed mods are not touched.</p></Confirm>}
    </div>
  );
}

/** A loadout's name as a file name: without the characters a folder path or Windows gives a meaning. */
export function fileName(name: string): string {
  const safe = name.replace(/[<>:"/\\|?*\p{Cc}]/gu, "-").replace(/^[. ]+|[. ]+$/g, "");
  return /^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i.test(safe) ? `_${safe}` : safe || "loadout";
}

/** What the player should know about a loadout they just imported. */
export function importNotes(l: Loadout): string[] {
  const notes: string[] = [];
  const missing = l.missing ?? [];
  if (missing.length) notes.push(`${missing.length === 1 ? "1 mod isn't" : `${missing.length} mods aren't`} installed and will be left out until you install ${missing.length === 1 ? "it" : "them"} from Discover: ${missing.join(", ")}.`);
  const dropped = l.droppedPins ?? [];
  if (dropped.length) notes.push(`Pinned ${dropped.length === 1 ? "version was" : "versions were"} revoked by HorizonMods moderators, so the newest safe version will be used: ${dropped.join(", ")}.`);
  const lost = l.droppedOptions ?? [];
  if (lost.length) notes.push(`Saved options of ${lost.join(", ")} could not be checked, so ${lost.length === 1 ? "it starts" : "they start"} with the default ones.`);
  return notes;
}
