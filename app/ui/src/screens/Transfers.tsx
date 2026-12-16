import { Empty } from "../components/ui";
import { eta, formatBytes } from "../lib/status";
import { useApp, useBackend } from "../state/store";

export function Transfers() {
  const backend = useBackend();
  const transfers = useApp((s) => s.transfers);
  const act = useApp((s) => s.act);
  const titleOf = (ident: string) => (ident.split("/")[1] ?? ident).replace(/-/g, " ").replace(/^./, (c) => c.toUpperCase());
  const running = transfers.filter((t) => t.state === "active" || t.state === "queued" || t.state === "paused" || t.state === "verifying").length;
  return (
    <div className="page wide">
      <h1>Transfers</h1>
      {transfers.length > 0 && <p className="page-sub mono small">{running} in progress · {transfers.length - running} finished</p>}
      {transfers.length === 0 ? <Empty title="No transfers">Downloads from Discover and updates appear here.</Empty> : (
        <ul className="rows">
          {transfers.map((t) => {
            const pct = t.bytesTotal ? Math.round((t.bytesDone / t.bytesTotal) * 100) : 0;
            const live = t.state === "active" || t.state === "queued" || t.state === "paused" || t.state === "verifying";
            return (
              <li key={t.id} className={`row-card${live ? "" : " finished"}`}>
                <div className="grow">
                  <strong>{titleOf(t.ident)}</strong> <span className="mono muted small">{t.rev}</span>
                  <progress max={100} value={pct} aria-label={`${titleOf(t.ident)} progress`} />
                  <span className="muted small"><span className={`tstate tstate-${t.state}`}>{t.state}</span>{live ? ` · ${pct}%` : ""}{t.state === "active" ? ` · ${formatBytes(t.bytesPerSec)}/s · ${eta(t.bytesDone, t.bytesTotal, t.bytesPerSec)}` : ""} · {formatBytes(t.bytesDone)} of {formatBytes(t.bytesTotal)}</span>
                  {t.error && <span role="alert" className="status-bad small"> {t.error}</span>}
                </div>
                {(t.state === "active" || t.state === "queued") && <button type="button" className="btn btn-s" onClick={() => void act(() => backend.transfers.pause(t.id))}>Pause</button>}
                {t.state === "paused" && <button type="button" className="btn btn-s" onClick={() => void act(() => backend.transfers.resume(t.id))}>Resume</button>}
                {live && <button type="button" className="btn btn-s btn-danger" onClick={() => void act(() => backend.transfers.cancel(t.id))}>Cancel</button>}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
