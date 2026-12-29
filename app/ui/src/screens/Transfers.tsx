import { Link } from "react-router";
import { Icon } from "../components/icons";
import type { Transfer, TransferState } from "../ipc/contract";
import { eta, formatBytes } from "../lib/status";
import { useApp, useBackend } from "../state/store";

const LABEL: Record<TransferState, string> = {
  queued: "Waiting", active: "Downloading", paused: "Paused", verifying: "Checking the file", done: "Done", failed: "Failed", cancelled: "Cancelled",
};
const isLive = (t: Transfer) => t.state === "active" || t.state === "queued" || t.state === "paused" || t.state === "verifying";
const nice = (ident: string) => (ident.split("/")[1] ?? ident).replace(/-/g, " ").replace(/^./, (c) => c.toUpperCase());

export function Transfers() {
  const backend = useBackend();
  const transfers = useApp((s) => s.transfers);
  const act = useApp((s) => s.act);
  const live = transfers.filter(isLive);
  const finished = transfers.filter((t) => !isLive(t));
  const speed = live.reduce((n, t) => n + (t.state === "active" ? t.bytesPerSec : 0), 0);

  const row = (t: Transfer) => {
    const pct = t.bytesTotal ? Math.round((t.bytesDone / t.bytesTotal) * 100) : 0;
    const running = isLive(t);
    return (
      <li key={t.id} className={`row-card tr-row${running ? "" : " finished"}`}>
        <div className="grow">
          <div className="row-between">
            <span><strong>{nice(t.ident)}</strong> <span className="mono muted small">{t.rev}</span></span>
            <span className="small"><span className={`tstate tstate-${t.state}`}>{LABEL[t.state]}</span>{running && t.state !== "verifying" && <span className="mono muted"> · {pct}%</span>}</span>
          </div>
          {running && <progress max={100} value={t.state === "verifying" ? 100 : pct} aria-label={`${nice(t.ident)} progress`} />}
          <span className="muted small">
            {t.state === "active" ? `${formatBytes(t.bytesPerSec)}/s · ${eta(t.bytesDone, t.bytesTotal, t.bytesPerSec)} · ` : ""}
            {running ? `${formatBytes(t.bytesDone)} of ${formatBytes(t.bytesTotal)}` : t.state === "done" ? formatBytes(t.bytesTotal) : ""}
          </span>
          {t.error && <span role="alert" className="status-bad small"> {t.error}</span>}
        </div>
        {(t.state === "active" || t.state === "queued") && <button type="button" className="btn btn-s" onClick={() => void act(() => backend.transfers.pause(t.id))}>Pause</button>}
        {t.state === "paused" && <button type="button" className="btn btn-s btn-primary" onClick={() => void act(() => backend.transfers.resume(t.id))}>Resume</button>}
        {t.state === "failed" && <button type="button" className="btn btn-s btn-primary" aria-label={`Try ${nice(t.ident)} again`} onClick={() => void act(() => backend.catalog.install(t.ident, t.rev))}>Try again</button>}
        {running && <button type="button" className="btn btn-s btn-ghost btn-danger" onClick={() => void act(() => backend.transfers.cancel(t.id))}>Cancel</button>}
      </li>
    );
  };

  return (
    <div className="page wide">
      <h1>Transfers</h1>
      {transfers.length === 0 ? (
        <div className="empty-list">
          <Icon name="inbox" size={32} />
          <strong>No transfers</strong>
          <p className="muted">Mods you download from Discover, and their updates, show up here with their progress.</p>
          <Link className="btn btn-primary" to="/discover">Browse Discover</Link>
        </div>
      ) : (
        <>
          <p className="page-sub mono small">{live.length} in progress{speed > 0 ? ` · ${formatBytes(speed)}/s` : ""} · {finished.length} finished</p>
          {live.length > 0 && <section className="stack-s" aria-label="In progress"><h2 className="group-h">In progress</h2><ul className="rows">{live.map(row)}</ul></section>}
          {finished.length > 0 && <section className="stack-s" aria-label="Finished"><h2 className="group-h">Finished</h2><ul className="rows">{finished.map(row)}</ul></section>}
        </>
      )}
    </div>
  );
}
