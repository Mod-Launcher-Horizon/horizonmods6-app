import { useEffect, useState } from "react";
import { Empty } from "../components/ui";
import type { LogEntry } from "../ipc/contract";
import { useBackend } from "../state/store";

const WHAT: Record<string, string> = {
  "application.approve": "approved the application of",
  "application.reject": "rejected the application of",
  "version.approve": "published",
  "version.reject": "rejected",
  "version.yank": "pulled",
  "role.creator": "made creator:",
  "role.modder": "made modder:",
  "role.admin": "made admin:",
  "role.remove": "removed the role of",
  "user.suspend": "suspended",
  "user.unsuspend": "lifted the suspension of",
  "comment.delete": "deleted",
  "report.handled": "marked as handled the report on",
  "report.dismiss": "dismissed the report on",
};
const KINDS = [["", "Everything"], ["application", "Applications"], ["version", "Versions"], ["role", "Roles"], ["user", "Suspensions"], ["comment", "Comments"], ["report", "Reports"]] as const;

/** What staff did, newest first. Only admins and the owner can open it; the server refuses everyone else. */
export function Log() {
  const backend = useBackend();
  const [items, setItems] = useState<LogEntry[] | null>(null);
  const [denied, setDenied] = useState(false);
  const [actor, setActor] = useState("");
  const [kind, setKind] = useState("");
  const load = () => backend.staff.log(actor.trim(), kind, "").then(setItems, () => setDenied(true));
  useEffect(() => { void load(); }, [kind]); // the name filter applies on submit; load closes over current filters only

  if (denied) return <div className="page"><h1>Log</h1><Empty title="Admins only">Only admins and the owner can read the log.</Empty></div>;
  return (
    <div className="page staff">
      <h1>Log</h1>
      <form className="team-add" onSubmit={(e) => { e.preventDefault(); void load(); }}>
        <input className="input" aria-label="Person" placeholder="Filter by person" value={actor} onChange={(e) => setActor(e.target.value)} />
        <select className="input" aria-label="Kind" value={kind} onChange={(e) => setKind(e.target.value)}>
          {KINDS.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
        </select>
        <button type="submit" className="btn">Filter</button>
      </form>
      {items === null && <p className="muted" role="status">Loading</p>}
      {items?.length === 0 && <Empty title="Nothing logged">Actions by staff show up here.</Empty>}
      {items?.map((e) => (
        <article key={e.id} className="row-card">
          <div className="grow">
            <strong>{e.actor}</strong> <span className="pill">{e.level}</span> {WHAT[e.action] ?? e.action} <strong className="mono">{e.target}</strong>
            {e.reason && <p className="muted small">Reason: {e.reason}</p>}
          </div>
          <time className="muted small" dateTime={e.at}>{new Date(e.at).toLocaleString()}</time>
        </article>
      ))}
    </div>
  );
}
