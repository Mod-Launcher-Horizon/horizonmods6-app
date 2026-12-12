import { checkPack } from "@horizon/contracts";
import { useMemo, useState } from "react";
import { Empty } from "../components/ui";
import type { BuiltPack, ReleaseChannel, WorkshopStatus } from "../ipc/contract";
import { formatBytes } from "../lib/status";
import { useApp, useBackend } from "../state/store";
import { SignInPanel } from "./SignIn";

export const STATUS_LABEL: Record<WorkshopStatus, string> = {
  uploading: "Uploading", processing: "Processing", in_review: "In review", published: "Published", changes_requested: "Changes requested", rejected: "Rejected",
};
const TONE: Record<WorkshopStatus, string> = { uploading: "off", processing: "off", in_review: "warn", published: "ok", changes_requested: "warn", rejected: "bad" };

/** Parses the editor text and runs the shared manifest validator on it. */
export function validateManifest(text: string): { json: Record<string, unknown> | null; issues: { path: string; message: string }[] } {
  let json: unknown;
  try { json = JSON.parse(text); } catch (e) { return { json: null, issues: [{ path: "", message: `Not valid JSON: ${(e as Error).message}` }] }; }
  if (typeof json !== "object" || json === null || Array.isArray(json)) return { json: null, issues: [{ path: "", message: "The manifest must be a JSON object." }] };
  const c = checkPack(json);
  return { json: json as Record<string, unknown>, issues: c.ok ? [] : c.issues };
}

function PackBuilder({ projectId }: { projectId: string }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [folder, setFolder] = useState<string | null>(null);
  const [files, setFiles] = useState<string[]>([]);
  const [text, setText] = useState("{}");
  const [built, setBuilt] = useState<BuiltPack | null>(null);
  const [channel, setChannel] = useState<ReleaseChannel>("release");
  const [changelog, setChangelog] = useState("");
  const v = useMemo(() => validateManifest(text), [text]);
  const setField = (k: string, val: string) => { setText(JSON.stringify({ ...(v.json ?? {}), [k]: val }, null, 2)); setBuilt(null); };

  const pick = async () => {
    const dir = await backend.system.pickFolder();
    if (!dir) return;
    const scan = await act(() => backend.workshop.scanFolder(dir));
    if (scan) { setFolder(dir); setFiles(scan.files); setText(JSON.stringify(scan.draft, null, 2)); setBuilt(null); }
  };
  const field = (k: "ident" | "title" | "rev" | "blurb", label: string) => (
    <label className="field">{label}<input className="input" value={String(v.json?.[k] ?? "")} disabled={!v.json} onChange={(e) => setField(k, e.target.value)} /></label>
  );

  return (
    <section className="stack" aria-label="Pack builder">
      <h2>Build a pack</h2>
      <div className="toolbar">
        <button type="button" className="btn" onClick={() => void pick()}>Choose folder</button>
        <span className="mono muted small">{folder ?? "No folder chosen"}</span>
      </div>
      {files.length > 0 && <p className="muted small">{files.length} files found: {files.join(", ")}</p>}
      <div className="form-grid">{field("ident", "Identifier (author/slug)")}{field("title", "Title")}{field("rev", "Version")}{field("blurb", "Short description")}</div>
      <label className="field">pack.json<textarea className="input mono" rows={12} spellCheck={false} value={text} onChange={(e) => { setText(e.target.value); setBuilt(null); }} /></label>
      <div aria-live="polite">
        {v.issues.length === 0 ? <p className="status-ok">Manifest is valid.</p> : (
          <ul className="issues">{v.issues.map((i) => <li key={`${i.path}${i.message}`} className="status-warn"><span className="mono">{i.path || "manifest"}</span> {i.message}</li>)}</ul>
        )}
      </div>
      <button type="button" className="btn btn-primary" disabled={!folder || v.issues.length > 0} onClick={() => void act(() => backend.workshop.buildPack(folder as string, v.json)).then((b) => b && setBuilt(b))}>Build pack</button>
      {built && (
        <div className="note">
          <p className="small">Built <span className="mono">{built.path}</span> ({formatBytes(built.size)}, {built.fileCount} files)</p>
          <div className="form-grid">
            <label className="field">Channel<select value={channel} onChange={(e) => setChannel(e.target.value as ReleaseChannel)}><option value="release">Release</option><option value="beta">Beta</option><option value="alpha">Alpha</option></select></label>
            <label className="field">Changelog<textarea className="input" rows={3} value={changelog} onChange={(e) => setChangelog(e.target.value)} /></label>
          </div>
          <button type="button" className="btn btn-primary" disabled={!changelog.trim()} onClick={() => void act(() => backend.workshop.publish({ projectId, packPath: built.path, channel, changelog }), "Upload started")}>Publish version</button>
        </div>
      )}
    </section>
  );
}

export function Workshop() {
  const backend = useBackend();
  const { account, projects, act, refresh } = { account: useApp((s) => s.account), projects: useApp((s) => s.projects), act: useApp((s) => s.act), refresh: useApp((s) => s.refresh) };
  const [sel, setSel] = useState<string | null>(null);
  const [title, setTitle] = useState("");
  const [ident, setIdent] = useState("");
  if (account.kind === "guest") return <SignInPanel reason="Publishing needs an account so your mods carry your name. Everything else in HorizonMods works without one." />;
  const project = projects.find((p) => p.id === (sel ?? projects[0]?.id));

  return (
    <div className="home">
      <div className="home-main">
        <h1>Workshop</h1>
        {project ? (
          <>
            <section aria-label="Versions" className="stack">
              <h2>{project.title} <span className="mono muted small">{project.ident}</span></h2>
              {project.versions.length === 0 ? <Empty title="No versions yet">Build a pack below and publish it.</Empty> : (
                <ul className="rows">{project.versions.map((v) => (
                  <li key={v.rev} className="row-card"><strong className="mono">{v.rev}</strong><span className="muted small">{v.channel}</span><span className={`status status-${TONE[v.status]} grow`}><span aria-hidden="true">●</span> {STATUS_LABEL[v.status]}</span>{v.note && <span className="small">{v.note}</span>}</li>
                ))}</ul>
              )}
            </section>
            <PackBuilder key={project.id} projectId={project.id} />
          </>
        ) : <Empty title="No projects yet">Create one on the right to start.</Empty>}
      </div>
      <aside aria-label="Projects" className="panel-side">
        <h2>Projects</h2>
        <ul className="rows">{projects.map((p) => <li key={p.id}><button type="button" className="facet" aria-pressed={p.id === project?.id} onClick={() => setSel(p.id)}>{p.title}</button></li>)}</ul>
        <form className="stack-s" onSubmit={(e) => { e.preventDefault(); void act(() => backend.workshop.createProject(title, ident), "Project created").then(() => { setTitle(""); setIdent(""); return refresh(); }); }}>
          <label className="field">Project name<input className="input" value={title} onChange={(e) => setTitle(e.target.value)} /></label>
          <label className="field">Identifier (author/slug)<input className="input" value={ident} onChange={(e) => setIdent(e.target.value)} /></label>
          <button type="submit" className="btn" disabled={!title.trim() || !ident.trim()}>New project</button>
        </form>
      </aside>
    </div>
  );
}
