import { useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type { Saves, SaveFolder } from "../ipc/contract";
import { sortDropped } from "../lib/files";
import { formatBytes } from "../lib/status";
import { ago } from "../lib/time";
import { useApp, useBackend } from "../state/store";
import { IS_DESKTOP } from "./WindowControls";

const changed = (f: SaveFolder) => ago(new Date(f.changedAt * 1000).toISOString());

/** Every folder on this PC that looks like saves, however old, so someone arriving with progress can point at theirs. */
export function SavesFound({ onProtect }: { onProtect(dir: string): void }) {
  const backend = useBackend();
  const hide = useApp((s) => s.settings?.streamerMode ?? false);
  const [found, setFound] = useState<SaveFolder[] | null>(null);
  useEffect(() => { backend.saves.detect().then(setFound, () => setFound([])); }, [backend]);
  if (!found) return <p className="muted small" role="status">Looking for saves on this PC…</p>;
  if (!found.length) return <p className="muted small" role="status">We did not find a save folder. Choose it below, or save once in the game and use Find it for me.</p>;
  return (
    <div className="stack-s">
      <p className="small" role="status">These folders look like saves. Which one did you last play?</p>
      <ul className="sv-list sv-found" aria-label="Save folders found on this PC">
        {found.map((f) => (
          <li key={f.dir}>
            <span><span className="mono small sv-path">{hide ? "hidden in streamer mode" : f.dir}</span><br />
              <span className="muted small">last changed {changed(f)} · {f.files} {f.files === 1 ? "file" : "files"} · {formatBytes(f.bytes)}</span></span>
            <button type="button" className="btn btn-s" aria-label={`Protect ${hide ? "this folder" : f.dir}`} onClick={() => onProtect(f.dir)}>Protect this one</button>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** Drop a saves folder or .zip, for example from another PC. It becomes a copy; nothing is written into the game. */
export function SavesDrop({ onSaves, onUseFolder }: { onSaves(s: Saves): void; onUseFolder?(dir: string): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [over, setOver] = useState(false);
  const [dropped, setDropped] = useState<string | null>(null);
  const take = async (path: string) => {
    const s = await act(() => backend.saves.import(path), "Kept as a copy");
    if (!s) return;
    onSaves(s);
    setDropped(path);
  };
  // the listener outlives renders; it always calls the newest `take`
  const latest = useRef(take);
  latest.current = take;
  const toast = useApp((s) => s.toast);
  const warn = useRef(toast);
  warn.current = toast;
  useEffect(() => {
    if (!IS_DESKTOP) return;
    let off: (() => void) | undefined;
    let dead = false;
    void getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "over") return;
      // mods and loadouts, and whatever comes with them, are the window's own business
      const mine = p.type !== "leave" && p.paths.length > 0 && sortDropped(p.paths).other.length === p.paths.length;
      setOver(p.type === "enter" && mine);
      if (p.type !== "drop" || !mine) return;
      if (p.paths.length === 1) void latest.current(p.paths[0]!);
      else warn.current("error", "Drop one folder or one .zip at a time.");
    }).then((u) => { if (dead) u(); else off = u; });
    return () => { dead = true; off?.(); };
  }, []);
  const browse = async () => {
    const zip = await backend.system.pickFile(["zip"]);
    if (zip) await take(zip);
  };
  return (
    <div className={`sv-drop${over ? " over" : ""}`} data-save-drop="">
      <span className="small"><strong>Bringing progress from elsewhere?</strong> Drop a saves folder or .zip here. It is kept as a copy; your game&rsquo;s saves are not changed.</span>
      <button type="button" className="btn btn-s" onClick={() => void browse()}>Choose a .zip</button>
      <span aria-live="polite" className="small">
        {dropped && <span className="status-ok">Kept as a copy. To use it in the game, choose Put back in Settings, Saves.</span>}
        {dropped && onUseFolder && !/\.zip$/i.test(dropped) && <> <button type="button" className="btn btn-s btn-ghost" onClick={() => onUseFolder(dropped)}>The game saves into that folder: protect it</button></>}
      </span>
    </div>
  );
}
