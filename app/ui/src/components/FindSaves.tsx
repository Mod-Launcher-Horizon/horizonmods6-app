import { useState, type ReactNode } from "react";
import { useApp, useBackend } from "../state/store";
import { ago } from "../lib/time";

/** Looks for the save folder: the person saves in the game, and the folders that just changed are offered. */
/** `lead` and `actions` let a caller put its own words above and its own buttons beside this one. */
export function FindSaves({ onChoose, lead, actions }: { onChoose(dir: string): Promise<unknown>; lead?: ReactNode; actions?: ReactNode }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const hide = useApp((s) => s.settings?.streamerMode ?? false);
  const [busy, setBusy] = useState(false);
  const [found, setFound] = useState<{ dir: string; changedAt: number }[] | null>(null);
  const look = async () => {
    setBusy(true);
    const list = await act(() => backend.saves.find());
    setBusy(false);
    if (list) setFound(list);
  };
  return (
    <div className="find-saves">
      <div className="find-text">{lead}<p className="muted small">Not sure where it is? Save in the game, come back here and choose Find it for me.</p></div>
      <span className="find-actions"><button type="button" className="btn btn-s" disabled={busy} onClick={() => void look()}>{busy ? "Looking…" : "Find it for me"}</button>{actions}</span>
      <div className="find-found" aria-live="polite">
        {found?.length === 0 && <p className="small">Nothing was saved in the last half hour. Save in the game and try again, or choose the folder yourself.</p>}
        {found && found.length > 0 && (
          <ul className="sv-list" aria-label="Folders that may hold your saves">
            {found.map((f) => (
              <li key={f.dir}><span><span className="mono small sv-path">{hide ? "hidden in streamer mode" : f.dir}</span> <span className="muted small">changed {ago(new Date(f.changedAt * 1000).toISOString())}</span></span>
                <button type="button" className="btn btn-s" aria-label={`Use ${hide ? "this folder" : f.dir}`} onClick={() => void onChoose(f.dir)}>Use this folder</button></li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
