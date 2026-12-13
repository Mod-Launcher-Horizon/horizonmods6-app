import { useEffect, useState } from "react";
import { Empty } from "../components/ui";
import type { StaffLevel, StaffOverview, VersionFiles } from "../ipc/contract";
import { formatBytes } from "../lib/status";
import { useApp, useBackend } from "../state/store";

function Decision({ approveLabel, rejectLabel = "Reject…", sendLabel = "Send rejection", onApprove, onReject }: { approveLabel: string; rejectLabel?: string; sendLabel?: string; onApprove(): void; onReject(reason: string): void }) {
  const [rejecting, setRejecting] = useState(false);
  const [reason, setReason] = useState("");
  if (!rejecting) {
    return (
      <div className="toolbar">
        <button type="button" className="btn btn-primary" onClick={onApprove}>{approveLabel}</button>
        <button type="button" className="btn" onClick={() => setRejecting(true)}>{rejectLabel}</button>
      </div>
    );
  }
  return (
    <form className="toolbar" onSubmit={(e) => { e.preventDefault(); onReject(reason.trim()); }}>
      <input className="input grow" aria-label="Reason" placeholder="Reason the author will see" value={reason} onChange={(e) => setReason(e.target.value)} />
      <button type="submit" className="btn" disabled={reason.trim().length < 3}>{sendLabel}</button>
      <button type="button" className="btn btn-ghost" onClick={() => setRejecting(false)}>Cancel</button>
    </form>
  );
}

/** What is inside a version: manifest facts and every file, with the code the game loads first. */
function Inspect({ id }: { id: string }) {
  const backend = useBackend();
  const [data, setData] = useState<VersionFiles | null>(null);
  const [open, setOpen] = useState(false);
  const toggle = () => {
    setOpen(!open);
    if (!data) void backend.staff.versionFiles(id).then(setData, () => {});
  };
  const files = data ? [...data.files].sort((a, b) => Number(b.code) - Number(a.code) || a.path.localeCompare(b.path)) : [];
  return (
    <div>
      <button type="button" className="btn btn-s" aria-expanded={open} onClick={toggle}>{open ? "Hide files" : "Inspect files"}</button>
      {open && !data && <p className="muted small" role="status">Loading</p>}
      {open && data && (
        <div className="inspect">
          <p className="small muted">{data.manifest?.class} · {data.manifest?.licence} · credits: {data.manifest?.credits?.map((c) => `${c.who} (${c.role})`).join(", ")}{data.manifest?.needs?.length ? ` · needs: ${data.manifest.needs.map((n) => n.ident).join(", ")}` : ""}</p>
          <ul className="inspect-files" aria-label="Files in this version">
            {files.map((f) => (
              <li key={f.path}>
                <span className="mono grow">{f.path}</span>
                {f.code && <span className="status status-warn">{f.entry ? "Code, runs in game" : "Code"}</span>}
                <span className="muted small">{formatBytes(f.size)}</span>
              </li>
            ))}
          </ul>
          <p className="small muted">{data.contents ? "" : "File contents and download need pack storage, which is not enabled yet. Judge by the names, sizes and the code marked above."}</p>
        </div>
      )}
    </div>
  );
}

/** For staff accounts: decide creator applications and versions waiting for review. */
export function Staff() {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [data, setData] = useState<StaffOverview | null>(null);
  const [denied, setDenied] = useState(false);
  const [level, setLevel] = useState<StaffLevel>("");
  useEffect(() => {
    backend.workshop.creatorStatus().then((s) => setLevel(s.level), () => {});
    backend.staff.overview().then(setData, () => setDenied(true));
  }, [backend]);
  const decides = level === "admin" || level === "owner"; // modders review versions only
  const decide = (kind: "application" | "version" | "report", id: string, approve: boolean, message: string) =>
    void act(() => backend.staff.decide(kind, id, approve, message), approve ? "Approved" : "Rejected").then((d) => d && setData(d));

  if (denied) return <div className="page"><h1>Review</h1><Empty title="Staff only">This account cannot review applications or versions.</Empty></div>;
  if (!data) return <div className="page"><h1>Review</h1><p className="muted" role="status">Loading</p></div>;
  return (
    <div className="page staff">
      <div className="row-between"><h1>Review</h1>{level && <span className="pill">{level}</span>}</div>
      {decides && <section aria-label="Creator applications">
        <h2>Creator applications ({data.applications.length})</h2>
        {data.applications.length === 0 && <Empty title="Nothing to review">New applications for the creator role show up here.</Empty>}
        {data.applications.map((a) => (
          <article key={a.id} className="row-card staff-item">
            <div className="staff-head">
              <strong>{a.handle}</strong>
              {a.verifiedKind
                ? <span className="status status-ok">Verified owner · {a.verifiedKind} · <span className="mono">{a.verifiedRef}</span></span>
                : <span className="status status-warn">Ownership not verified</span>}
            </div>
            <p className="staff-about">{a.about}</p>
            <p className="small"><span className="mono">{a.link}</span> <button type="button" className="btn btn-s" onClick={() => void act(() => backend.system.openUrl(a.link))}>Open</button></p>
            <Decision approveLabel="Make creator" onApprove={() => decide("application", a.id, true, "")} onReject={(r) => decide("application", a.id, false, r)} />
          </article>
        ))}
      </section>}
      <section aria-label="Reports">
        <h2>Reports from players ({data.reports.length})</h2>
        {data.reports.length === 0 && <Empty title="No open reports">Reports about mods, comments and accounts show up here.</Empty>}
        {data.reports.map((r) => (
          <article key={r.id} className="row-card staff-item">
            <div className="staff-head"><strong className="mono">{r.kind} · {r.target}</strong><span className="pill">{r.reason}</span><span className="muted small">from {r.reporter ?? "a deleted account"}</span></div>
            {r.detail && <p className="staff-about">{r.detail}</p>}
            <Decision approveLabel="Mark handled" rejectLabel="Dismiss…" sendLabel="Dismiss report" onApprove={() => decide("report", r.id, true, "")} onReject={(why) => decide("report", r.id, false, why)} />
          </article>
        ))}
      </section>
      <section aria-label="Versions in review">
        <h2>Versions in review ({data.versions.length})</h2>
        {data.versions.length === 0 && <Empty title="Nothing to review">Versions that creators submit wait here before they go public.</Empty>}
        {data.versions.map((v) => (
          <article key={v.id} className="row-card staff-item">
            <div className="staff-head"><strong className="mono">{v.ident}</strong><span className="pill">{v.rev}</span><span className="pill">{v.channel}</span><span className="muted small">{formatBytes(v.size)}</span></div>
            <p className="small">By <strong>{v.creator}</strong> · {v.trusted ? <span className="status status-ok">Trusted creator ({v.approved} approved)</span> : <span className="status status-warn">New creator: read the whole pack ({v.approved} of 5 approved)</span>}</p>
            <p className="small muted mono">sha256 {v.sha256}</p>
            <Inspect id={v.id} />
            <Decision approveLabel="Publish" onApprove={() => decide("version", v.id, true, "")} onReject={(r) => decide("version", v.id, false, r)} />
          </article>
        ))}
      </section>
    </div>
  );
}
