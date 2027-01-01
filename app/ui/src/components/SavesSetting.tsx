import { useEffect, useState } from "react";
import type { Saves } from "../ipc/contract";
import { formatBytes } from "../lib/status";
import { useApp, useBackend } from "../state/store";
import { FindSaves } from "./FindSaves";
import { SavesDrop } from "./SaveFound";

const when = (at: number) => new Date(at * 1000).toLocaleString("en-US", { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });

/** Copies of the save folder: taken before a launch with mods, put back with one click. Off until a folder is chosen. */
export function SavesSetting() {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const hide = useApp((s) => s.settings?.streamerMode ?? false);
  const [saves, setSaves] = useState<Saves | null>(null);
  const [gone, setGone] = useState<string | null>(null);
  const [sure, setSure] = useState<string | null>(null);
  const [unread, setUnread] = useState(false);
  const load = () => { setUnread(false); backend.saves.get().then(setSaves, () => setUnread(true)); };
  useEffect(load, [backend]); // eslint-disable-line react-hooks/exhaustive-deps -- load is new on every drawing

  const run = async (job: () => Promise<Saves>, ok: string) => {
    const s = await act(job, ok);
    if (s) setSaves(s);
    setSure(null); setGone(null);
  };
  const choose = async () => {
    const dir = await backend.system.pickFolder();
    if (dir) await run(() => backend.saves.protect(dir), "Save folder chosen");
  };
  const [exported, setExported] = useState<string | null>(null);
  const exportAll = async () => {
    const to = await backend.system.pickFolder();
    if (!to) return;
    const made = await act(() => backend.saves.export(to), "Saves exported");
    if (made) setExported(made);
  };
  if (!saves) return unread ? <p className="small" role="alert">Could not read how your saves are kept. <button type="button" className="btn btn-s" onClick={load}>Try again</button></p> : null;
  const on = saves.dir !== "";

  return (
    <div className="setting stack-s">
      <strong>Save snapshots</strong>
      <span className="muted small">Before a launch with mods, HorizonMods copies your save folder, so a mod that breaks a save can be undone. The game keeps its saves in no fixed place, so choose the folder once, or let HorizonMods look for it. Nothing is copied until you do.</span>
      <div className="row-between">
        <span className="mono muted small grow sv-path">{on ? (hide ? "hidden in streamer mode" : saves.dir) : "No folder chosen"}</span>
        <button type="button" className="btn" onClick={() => void choose()}>{on ? "Change folder" : "Choose save folder"}</button>
        {on && <button type="button" className="btn btn-ghost" onClick={() => void run(() => backend.saves.set("", saves.keep), "Snapshots are off")}>Turn off</button>}
      </div>
      {!on && <FindSaves onChoose={(dir) => run(() => backend.saves.protect(dir), "Save folder chosen")} />}
      {on && (
        <>
          <div className="row-between">
            <span className="muted small">{saves.bytes === null ? "The folder cannot be read right now." : `The folder holds ${formatBytes(saves.bytes)}.`}</span>
            <label className="muted small">Keep the last <select aria-label="Copies to keep" value={saves.keep} onChange={(e) => void run(() => backend.saves.set(saves.dir, Number(e.target.value)), "Saved")}>
              {[3, 5, 10, 20].map((n) => <option key={n} value={n}>{n}</option>)}
            </select> automatic copies</label>
            <button type="button" className="btn" onClick={() => void run(() => backend.saves.snapshot(), "Copy made")}>Copy now</button>
          </div>
          <p className="muted small">Older automatic copies are deleted when a new one is made. Copies you make yourself stay until you delete them.</p>
          {saves.snapshots.length === 0 ? <p className="muted small">No copies yet. The first one is made at your next launch with mods.</p> : (
            <ul className="sv-list" aria-label="Copies of your saves">
              {saves.snapshots.map((c) => (
                <li key={c.id}>
                  <span><strong>{when(c.at)}</strong> <span className="muted small">{c.label} · {c.files} files · {formatBytes(c.bytes)}</span></span>
                  {sure === c.id ? (
                    <span className="sv-sure">
                      <span className="small">Replace your saves with this copy?</span>
                      <button type="button" className="btn btn-s btn-primary" onClick={() => void run(() => backend.saves.restore(c.id), "Saves put back")}>Yes, put it back</button>
                      <button type="button" className="btn btn-s btn-ghost" onClick={() => setSure(null)}>Cancel</button>
                    </span>
                  ) : gone === c.id ? (
                    <span className="sv-sure">
                      <span className="small">Delete this copy for good?</span>
                      <button type="button" className="btn btn-s btn-danger" onClick={() => void run(() => backend.saves.delete(c.id), "Copy deleted")}>Yes, delete it</button>
                      <button type="button" className="btn btn-s btn-ghost" onClick={() => setGone(null)}>Cancel</button>
                    </span>
                  ) : (
                    <span className="sv-sure">
                      <button type="button" className="btn btn-s" aria-label={`Put back the copy from ${when(c.at)}`} onClick={() => { setGone(null); setSure(c.id); }}>Put back</button>
                      <button type="button" className="btn btn-s btn-ghost" aria-label={`Delete the copy from ${when(c.at)}`} onClick={() => { setSure(null); setGone(c.id); }}>Delete</button>
                    </span>
                  )}
                </li>
              ))}
            </ul>
          )}
        </>
      )}
      {!on && saves.snapshots.length > 0 && <p className="muted small">{saves.snapshots.length === 1 ? "1 copy is kept." : `${saves.snapshots.length} copies are kept.`} Choose the save folder to put one back.</p>}
      <SavesDrop onSaves={setSaves} />
      {(on || saves.snapshots.length > 0) && (
        <div className="row-between">
          <span className="muted small grow">{exported ? <>Exported to <span className="mono sv-path">{hide ? "hidden in streamer mode" : exported}</span></> : "Before removing HorizonMods, or to move to another PC: keep your saves and every copy in a folder of your own."}</span>
          <button type="button" className="btn" onClick={() => void exportAll()}>Export my saves</button>
        </div>
      )}
    </div>
  );
}
