import { useApp } from "../state/store";

/** Downloads the new version, shows how far it is, then the app restarts by itself. */
export function UpdateApp() {
  const running = useApp((s) => s.game?.running ?? false);
  const at = useApp((s) => s.updating);
  const update = useApp((s) => s.updateApp);
  const pct = at && at.total > 0 ? Math.min(100, Math.floor((at.done / at.total) * 100)) : null;
  return (
    <button type="button" className="btn btn-s btn-primary" disabled={running || at !== null} title={running ? "Close the game first" : undefined} onClick={() => void update()}>
      {at === null ? "Install and restart" : pct === null ? "Downloading" : pct === 100 ? "Installing" : `Downloading ${pct}%`}
    </button>
  );
}
