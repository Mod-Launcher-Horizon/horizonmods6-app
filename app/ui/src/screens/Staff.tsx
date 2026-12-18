import { type ReactNode, useCallback, useEffect, useState } from "react";
import { Carousel } from "../components/Gallery";
import { Icon, type IconName } from "../components/icons";
import { Empty, Segmented } from "../components/ui";
import { forgetShots } from "../lib/shots";
import type { ReviewScan, StaffGallery, StaffLevel, StaffOverview, VersionFiles } from "../ipc/contract";
import { formatBytes } from "../lib/status";
import { ago, isLate } from "../lib/time";
import { useApp, useBackend } from "../state/store";

/** Where a version's pack was read from, when it lives in the creator's repository. */
const SOURCE_LABEL: Record<string, string> = { github: "GitHub", gitlab: "GitLab", codeberg: "Codeberg", radicle: "Radicle" };

type Kind = "application" | "version" | "report";
type Filter = "all" | Kind | "gallery";

/** `blocked`: why approving is not possible yet (the button is disabled and the reason shown next to it). */
function Decision({ approveLabel, rejectLabel = "Reject…", sendLabel = "Send rejection", placeholder = "Reason the author will see", blocked, onApprove, onReject }: { approveLabel: string; rejectLabel?: string; sendLabel?: string; placeholder?: string; blocked?: string; onApprove(): void; onReject(reason: string): void }) {
  const [rejecting, setRejecting] = useState(false);
  const [reason, setReason] = useState("");
  if (!rejecting) {
    return (
      <div className="qi-actions">
        <button type="button" className="btn btn-primary btn-s" disabled={!!blocked} onClick={onApprove}>{approveLabel}</button>
        {blocked && <span className="muted small">{blocked}</span>}
        <button type="button" className="btn btn-s" onClick={() => setRejecting(true)}>{rejectLabel}</button>
      </div>
    );
  }
  return (
    <form className="qi-actions" onSubmit={(e) => { e.preventDefault(); onReject(reason.trim()); }}>
      <input className="input grow" aria-label="Reason" placeholder={placeholder} value={reason} autoFocus onChange={(e) => setReason(e.target.value)} />
      <button type="submit" className="btn btn-s" disabled={reason.trim().length < 3}>{sendLabel}</button>
      <button type="button" className="btn btn-ghost btn-s" onClick={() => setRejecting(false)}>Cancel</button>
    </form>
  );
}

/** One item in the queue: what it is, how long it has waited, the facts, then the decision. */
function Item({ icon, title, at, meta, children, decision }: { icon: IconName; title: ReactNode; at: string; meta?: ReactNode; children?: ReactNode; decision: ReactNode }) {
  return (
    <article className="qi">
      <div className="qi-icon"><Icon name={icon} size={18} /></div>
      <div className="qi-main">
        <div className="qi-head">
          <h3 className="qi-title">{title}</h3>
          <time className={`qi-age${isLate(at) ? " late" : ""}`} dateTime={at} title={new Date(at).toLocaleString()}>{ago(at)}</time>
        </div>
        {meta && <div className="qi-meta">{meta}</div>}
        {children}
        {decision}
      </div>
    </article>
  );
}

/** Screenshots a creator pointed at in their repository. Each is shown as the server read it, so what is approved is what players get. */
function GalleryReview({ g, onDone }: { g: StaffGallery; onDone(): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [shots, setShots] = useState<string[]>([]);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let alive = true;
    Promise.all(g.images.map((i) => backend.staff.galleryImage(i.id))).then((x) => alive && setShots(x), () => alive && setFailed(true));
    return () => { alive = false; };
  }, [backend, g]);
  const decide = (action: "approve" | "reject", message: string) => act(async () => { await backend.staff.decideGallery(g.ident, action, message); forgetShots(g.ident); }, action === "approve" ? "Screenshots published" : "Screenshots rejected").then(onDone);
  return (
    <Item icon="image" at={g.createdAt} title={<><span className="mono">{g.ident}</span> <span className="pill">{g.images.length} screenshot{g.images.length === 1 ? "" : "s"}</span></>}
      meta={<>By <strong>{g.creator}</strong> · from {g.source} <span className="mono">{g.repo}</span> at <span className="mono">{g.commit.slice(0, 8)}</span></>}
      decision={<Decision approveLabel="Publish" onApprove={() => decide("approve", "")} onReject={(r) => decide("reject", r)} />}>
      {failed ? <p className="status status-bad" role="alert">The images could not be read from the repository.</p> : <Carousel sources={shots} label={`Screenshots of ${g.ident}`} />}
      <p className="small muted mono">{g.images.map((i) => i.path).join(", ")}</p>
    </Item>
  );
}

/** A reviewer can mark a mod 18+ or take the mark off; the reason goes into the log. */
export function AdultMark({ ident, adult, onDone }: { ident: string; adult: boolean; onDone(): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [open, setOpen] = useState(false);
  const [reason, setReason] = useState("");
  if (!open) return <div className="inspect-wrap"><button type="button" className="btn btn-s btn-ghost" onClick={() => setOpen(true)}>{adult ? "Remove the 18+ mark…" : "Mark as 18+…"}</button></div>;
  return (
    <form className="tm-remove" onSubmit={(e) => { e.preventDefault(); void act(() => backend.staff.markAdult(ident, !adult, reason.trim()), adult ? "18+ mark removed" : "Marked as 18+").then(() => { setOpen(false); setReason(""); onDone(); }); }}>
      <input className="input grow" aria-label="Reason for the 18+ mark" placeholder="Why? Kept in the log" value={reason} autoFocus onChange={(e) => setReason(e.target.value)} />
      <button type="submit" className="btn btn-s" disabled={reason.trim().length < 3}>{adult ? "Remove mark" : "Mark 18+"}</button>
      <button type="button" className="btn btn-s btn-ghost" onClick={() => setOpen(false)}>Cancel</button>
    </form>
  );
}

/**
 * What is inside a version: manifest facts and every file, with the code the game loads first.
 * `onScan` receives the reviewer's scan of their copy (Windows Defender here, or what they saw on VirusTotal); publishing needs a clean one.
 */
function Inspect({ id, onScan }: { id: string; onScan(scan: ReviewScan | null): void }) {
  const backend = useBackend();
  const [data, setData] = useState<VersionFiles | null>(null);
  const [open, setOpen] = useState(false);
  const act = useApp((s) => s.act);
  const [copy, setCopy] = useState<{ path: string; sha256: string; size: number } | null>(null);
  const [scan, setScan] = useState<{ clean: boolean; detail: string } | "running" | null>(null);
  const [vt, setVt] = useState(false);
  const take = async () => {
    setScan(null);
    onScan(null);
    const c = await act(() => backend.staff.downloadVersion(id));
    if (c) setCopy(c);
  };
  const runScan = async () => {
    if (!copy) return;
    setScan("running");
    const r = await act(() => backend.system.defenderScan(copy.path));
    setScan(r ?? null);
    if (r) onScan({ tool: "defender", verdict: r.clean ? "clean" : "detected", detail: r.detail.slice(0, 300) });
  };
  const toggle = () => {
    setOpen(!open);
    if (!data) void backend.staff.versionFiles(id).then(setData, () => {});
  };
  const files = data ? [...data.files].sort((a, b) => Number(b.code) - Number(a.code) || a.path.localeCompare(b.path)) : [];
  const code = files.filter((f) => f.code).length;
  return (
    <div className="inspect-wrap">
      <button type="button" className="btn btn-s btn-ghost" aria-expanded={open} onClick={toggle}>{open ? "Hide files" : "Inspect files"}</button>
      {open && !data && <p className="muted small" role="status">Loading</p>}
      {open && data && (
        <div className="inspect">
          <p className="small muted">{data.manifest?.class} · {data.manifest?.licence} · credits: {data.manifest?.credits?.map((c) => `${c.who} (${c.role})`).join(", ")}{data.manifest?.needs?.length ? ` · needs: ${data.manifest.needs.map((n) => n.ident).join(", ")}` : ""}</p>
          <p className="small">{files.length} files{code > 0 ? <>, <span className="status status-warn">{code} with code the game loads</span></> : ", no code"}</p>
          <ul className="inspect-files" aria-label="Files in this version">
            {files.map((f) => (
              <li key={f.path} className={f.code ? "is-code" : undefined}>
                <span className="mono grow">{f.path}</span>
                {f.code && <span className="status status-warn">{f.entry ? "Code, runs in game" : "Code"}</span>}
                <span className="muted small mono">{formatBytes(f.size)}</span>
              </li>
            ))}
          </ul>
          <div className="inspect-copy">
            <p className="small">The names and sizes above come from the pack the creator sent. To judge it, take a copy: it is saved as a ZIP you can open, scan and compare with the checksum below. It is never installed or run.</p>
            <p className="small mono muted">SHA-256 {data.sha256}</p>
            <div className="toolbar">
              <button type="button" className="btn btn-s" onClick={() => void take()}>{copy ? "Download again" : "Download ZIP to check"}</button>
              {copy && <button type="button" className="btn btn-s btn-ghost" onClick={() => void backend.staff.revealCopy(copy.path)}>Show in folder</button>}
              {copy && <button type="button" className="btn btn-s btn-ghost" disabled={scan === "running"} onClick={() => void runScan()}>Scan with Windows Defender</button>}
              {copy && <button type="button" className="btn btn-s btn-ghost" onClick={() => { setVt(true); void backend.system.openUrl(`https://www.virustotal.com/gui/file/${copy.sha256}`); }}>Look up on VirusTotal</button>}
            </div>
            {copy && vt && (
              <div className="toolbar" aria-label="VirusTotal result">
                <span className="small">What did VirusTotal show?</span>
                <button type="button" className="btn btn-s btn-ghost" onClick={() => onScan({ tool: "virustotal", verdict: "clean", detail: `no detections for ${copy.sha256.slice(0, 12)}` })}>No detections</button>
                <button type="button" className="btn btn-s btn-ghost" onClick={() => onScan({ tool: "virustotal", verdict: "detected", detail: `detections for ${copy.sha256.slice(0, 12)}` })}>Detections found</button>
              </div>
            )}
            {copy && <p className="status-ok small">Saved and checked: {formatBytes(copy.size)}, the same size and SHA-256 the server holds. <span className="mono">{copy.path}</span></p>}
            {scan === "running" && <p className="muted small" role="status">Scanning…</p>}
            {scan && scan !== "running" && <p role={scan.clean ? "status" : "alert"} className={scan.clean ? "status-ok small" : "status-bad small"}>{scan.detail}</p>}
          </div>
        </div>
      )}
    </div>
  );
}

const IDENT = /^[a-z0-9][a-z0-9-]{1,38}\/[a-z0-9][a-z0-9-]{1,48}$/;

/**
 * Acting on a mod outside the queue: pulling a published version (admins, for malware or stolen work found after
 * publishing) and bringing back a mod its creator deleted. Both are logged with the reason.
 */
function ModTools({ canPull, ident, onIdent }: { canPull: boolean; ident: string; onIdent(i: string): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [rev, setRev] = useState("");
  const [why, setWhy] = useState("");
  const [restoreWhy, setRestoreWhy] = useState("");
  const okIdent = IDENT.test(ident.trim());
  return (
    <section aria-label="Mod tools" className="qi-tools">
      <h2 className="qi-group">Pull or bring back a mod</h2>
      <label className="field">Mod (owner/name)<input className="input mono" value={ident} placeholder="tidewater/gulf-coast-dusk" onChange={(e) => onIdent(e.target.value)} /></label>
      {canPull && (
        <form className="qi-actions" onSubmit={(e) => { e.preventDefault(); void act(() => backend.staff.yankVersion(ident.trim(), rev.trim(), why.trim()).then(() => true), `${ident.trim()} ${rev.trim()} pulled`).then((ok) => { if (ok) { setRev(""); setWhy(""); } }); }}>
          <input className="input mono" aria-label="Version to pull" placeholder="1.2.0" value={rev} onChange={(e) => setRev(e.target.value)} />
          <input className="input grow" aria-label="Why pull it" placeholder="Reason the creator sees, kept in the log" value={why} onChange={(e) => setWhy(e.target.value)} />
          <button type="submit" className="btn btn-s btn-danger" disabled={!okIdent || !rev.trim() || why.trim().length < 3}>Pull version</button>
        </form>
      )}
      <form className="qi-actions" onSubmit={(e) => { e.preventDefault(); void act(() => backend.staff.restoreMod(ident.trim(), restoreWhy.trim()).then(() => true), `${ident.trim()} restored`).then((ok) => { if (ok) setRestoreWhy(""); }); }}>
        <input className="input grow" aria-label="Why restore it" placeholder="Why bring back this deleted mod? Kept in the log" value={restoreWhy} onChange={(e) => setRestoreWhy(e.target.value)} />
        <button type="submit" className="btn btn-s" disabled={!okIdent || restoreWhy.trim().length < 3}>Restore mod</button>
      </form>
      <p className="muted small">Pulling stops downloads at once and resets the creator&apos;s trusted status. Copies already installed are not removed yet.</p>
    </section>
  );
}

/** For staff accounts: everything waiting for a decision, oldest first. */
export function Staff() {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [data, setData] = useState<StaffOverview | null>(null);
  const [denied, setDenied] = useState(false);
  const [level, setLevel] = useState<StaffLevel>("");
  const [filter, setFilter] = useState<Filter>("all");
  const [galleries, setGalleries] = useState<StaffGallery[]>([]);
  const load = useCallback(() => {
    void backend.staff.galleries().then((g) => setGalleries(Array.isArray(g) ? g : []), () => setGalleries([]));
    return backend.staff.overview().then(setData, () => setDenied(true));
  }, [backend]);
  useEffect(() => {
    backend.workshop.creatorStatus().then((s) => setLevel(s.level), () => {});
    void load();
    window.addEventListener("focus", load); // come back to the window and the queue is current
    return () => window.removeEventListener("focus", load);
  }, [backend, load]);
  const decides = level === "admin" || level === "owner"; // modders review versions only
  // The reviewer's scan of each version's copy, kept until the version is decided; publishing sends it along.
  const [scans, setScans] = useState<Record<string, ReviewScan>>({});
  const noteScan = useCallback((id: string, scan: ReviewScan | null) => setScans((all) => {
    const next = { ...all };
    if (scan) next[id] = scan;
    else delete next[id];
    return next;
  }), []);
  const me = useApp((s) => (s.account.kind === "member" ? s.account.handle : ""));
  const [toolIdent, setToolIdent] = useState("");
  const assign = (id: string, take: boolean) => void act(() => backend.staff.assignReport(id, take), take ? "Taken" : "Handed back").then((d) => d && setData(d));
  const decide = (kind: Kind, id: string, approve: boolean, message: string, scan?: ReviewScan) =>
    void act(() => backend.staff.decide(kind, id, approve, message, scan), approve ? "Done" : "Rejected").then((d) => d && setData(d));
  const scanBlock = (id: string) => {
    const s = scans[id];
    if (!s) return "Scan a copy first: Inspect files, then Windows Defender or VirusTotal.";
    return s.verdict === "clean" ? undefined : "The scan found something. Reject it, or report it as malware.";
  };

  if (denied) return <div className="page"><h1>Review</h1><Empty title="Staff only">This account cannot review applications or versions.</Empty></div>;
  if (!data) return <div className="page"><h1>Review</h1><p className="muted" role="status">Loading</p></div>;

  const apps = decides ? [...data.applications].sort((a, b) => a.createdAt.localeCompare(b.createdAt)) : [];
  // Malware first, then the oldest: the most urgent and the longest-waiting on top.
  const reports = [...data.reports].sort((a, b) => Number(b.reason === "malware") - Number(a.reason === "malware") || a.createdAt.localeCompare(b.createdAt));
  const versions = [...data.versions].sort((a, b) => a.createdAt.localeCompare(b.createdAt));
  const total = apps.length + reports.length + versions.length + galleries.length;
  const oldest = [...apps, ...reports, ...versions, ...galleries].map((i) => i.createdAt).sort()[0];
  const show = (k: Kind | "gallery") => filter === "all" || filter === k;
  const options: { id: Filter; label: string }[] = [
    { id: "all", label: `All ${total}` },
    ...(decides ? [{ id: "application" as const, label: `Applications ${apps.length}` }] : []),
    { id: "report", label: `Reports ${reports.length}` },
    { id: "version", label: `Versions ${versions.length}` },
    { id: "gallery", label: `Screenshots ${galleries.length}` },
  ];

  return (
    <div className="page staff">
      <header className="staff-top">
        <div>
          <div className="row-title"><h1>Review</h1>{level && <span className="pill level-pill">{level}</span>}</div>
          <p className="muted small" role="status">{total === 0 ? "Nothing is waiting" : `${total} waiting${oldest ? `, the oldest ${ago(oldest)}` : ""}`}</p>
        </div>
        <div className="toolbar">
          <Segmented<Filter> label="Show" value={filter} options={options} onChange={setFilter} />
          <button type="button" className="icon-btn" aria-label="Refresh" title="Refresh" onClick={() => void load()}><Icon name="refresh" /></button>
        </div>
      </header>

      {total === 0 && <div className="all-clear"><Icon name="inbox" size={28} /><strong>All clear</strong><p>New applications, reports and versions show up here, oldest first.</p></div>}

      {decides && show("application") && (
        <section aria-label="Creator applications">
          <h2 className="qi-group">Creator applications ({apps.length})</h2>
          {apps.length === 0 && <Empty title="Nothing to review">New applications for the creator role show up here.</Empty>}
          {apps.map((a) => (
            <Item key={a.id} icon="user-plus" at={a.createdAt} title={<><strong>{a.handle}</strong> wants to become a creator</>}
              meta={a.verifiedKind
                ? <span className="status status-ok"><Icon name="check" size={14} /> Verified owner · {a.verifiedKind} · <span className="mono">{a.verifiedRef}</span></span>
                : <span className="status status-warn">Ownership not verified</span>}
              decision={<Decision approveLabel="Make creator" onApprove={() => decide("application", a.id, true, "")} onReject={(r) => decide("application", a.id, false, r)} />}>
              <p className="qi-about">{a.about}</p>
              <p className="qi-link"><span className="mono">{a.link}</span> <button type="button" className="btn btn-s btn-ghost" onClick={() => void act(() => backend.system.openUrl(a.link))}>Open <Icon name="arrow-up-right" size={14} /></button></p>
            </Item>
          ))}
        </section>
      )}

      {show("report") && (
        <section aria-label="Reports">
          <h2 className="qi-group">Reports from players ({reports.length})</h2>
          {reports.length === 0 && <Empty title="No open reports">Reports about mods, comments and accounts show up here.</Empty>}
          {reports.map((r) => (
            <Item key={r.id} icon="flag" at={r.createdAt} title={<>{r.reason}: <span className="mono">{r.target}</span></>}
              meta={<>
                <span className="muted small">{r.kind} reported by {r.reporter ?? "a deleted account"}</span>
                {r.reason === "malware" && <> · <span className="status status-bad">Urgent</span></>}
                {r.assignee && <> · <span className="status status-warn">{r.assignee === me ? "You have this one" : `Taken by ${r.assignee}`}</span></>}
                {r.status !== undefined && !r.assignee && <> · <button type="button" className="btn btn-s btn-ghost" onClick={() => assign(r.id, true)}>Take it</button></>}
                {r.assignee && r.assignee === me && <> · <button type="button" className="btn btn-s btn-ghost" onClick={() => assign(r.id, false)}>Hand back</button></>}
              </>}
              decision={<Decision approveLabel="Mark handled" rejectLabel="Dismiss…" sendLabel="Dismiss report" placeholder="Why is this fine? Kept in the log" onApprove={() => decide("report", r.id, true, "")} onReject={(why) => decide("report", r.id, false, why)} />}>
              {r.detail && <p className="qi-about">{r.detail}</p>}
              {r.kind === "mod" && <button type="button" className="btn btn-s btn-ghost" onClick={() => setToolIdent(r.target)}>Pull or restore this mod…</button>}
              {r.kind === "comment" && decides && (
                <button type="button" className="btn btn-s" onClick={() => void act(async () => { await backend.catalog.deleteComment(r.target); return backend.staff.decide("report", r.id, true, ""); }, "Comment deleted").then((d) => d && setData(d))}>Delete comment</button>
              )}
            </Item>
          ))}
        </section>
      )}

      {show("gallery") && galleries.length > 0 && (
        <section aria-label="Screenshots in review">
          <h2 className="qi-group">Screenshots in review ({galleries.length})</h2>
          {galleries.map((g) => <GalleryReview key={g.ident} g={g} onDone={() => void load()} />)}
        </section>
      )}

      {show("version") && (
        <section aria-label="Versions in review">
          <h2 className="qi-group">Versions in review ({versions.length})</h2>
          {versions.length === 0 && <Empty title="Nothing to review">Versions that creators submit wait here before they go public.</Empty>}
          {versions.map((v) => (
            <Item key={v.id} icon="package" at={v.createdAt} title={<><span className="mono">{v.ident}</span> <span className="pill">{v.rev}</span> <span className="pill">{v.channel}</span>{v.adult && <span className="pill adult-pill">18+</span>}</>}
              meta={<>By <strong>{v.creator}</strong> · {v.trusted ? <span className="status status-ok">Trusted creator ({v.approved} approved)</span> : <span className="status status-warn">New creator: read the whole pack ({v.approved} of 5 approved)</span>} · <span className="muted">{formatBytes(v.size)}</span></>}
              decision={<Decision approveLabel="Publish" blocked={scanBlock(v.id)} onApprove={() => decide("version", v.id, true, "", scans[v.id])} onReject={(r) => decide("version", v.id, false, r)} />}>
              <p className="small muted mono qi-hash">sha256 {v.sha256}</p>
              {v.source && v.source in SOURCE_LABEL && <p className="small muted">Pack read from {SOURCE_LABEL[v.source]} <span className="mono">{v.repo}</span> at <span className="mono">{(v.commitSha ?? "").slice(0, 8)}</span>, file <span className="mono">{v.path}</span></p>}
              <Inspect id={v.id} onScan={(scan) => noteScan(v.id, scan)} />
              <AdultMark ident={v.ident} adult={v.adult} onDone={() => void load()} />
            </Item>
          ))}
        </section>
      )}

      {filter === "all" && <ModTools canPull={decides} ident={toolIdent} onIdent={setToolIdent} />}
    </div>
  );
}
