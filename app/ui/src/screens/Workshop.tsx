import { checkPack } from "@horizon/contracts";
import { useEffect, useMemo, useRef, useState } from "react";
import { Confirm, Cover } from "../components/ui";
import { Tour, WORKSHOP_STEPS, WORKSHOP_TOUR_EVENT, WORKSHOP_TOUR_KEY } from "../components/Tour";
import type { BuiltPack, CreatorStatus, GalleryState, ReleaseChannel, WorkshopProject, WorkshopStatus } from "../ipc/contract";
import { formatBytes } from "../lib/status";
import { useApp, useBackend } from "../state/store";
import { SignInPanel } from "./SignIn";

export const STATUS_LABEL: Record<WorkshopStatus, string> = {
  uploading: "Uploading", processing: "Processing", in_review: "In review", published: "Published", changes_requested: "Changes requested", rejected: "Rejected",
};
const TONE: Record<WorkshopStatus, string> = { uploading: "off", processing: "off", in_review: "warn", published: "ok", changes_requested: "warn", rejected: "bad" };
const STATUS_HINT: Record<WorkshopStatus, string> = {
  uploading: "Your pack is on its way to HorizonMods.",
  processing: "We are checking the pack's structure.",
  in_review: "A person is looking at it. This can take a little while.",
  published: "Live in Discover. Everyone can get it.",
  changes_requested: "The reviewer asked for changes. Read the note, fix it and publish a new version.",
  rejected: "This version was not accepted. The note says why.",
};

/** Parses the editor text and runs the shared manifest validator on it. */
export function validateManifest(text: string): { json: Record<string, unknown> | null; issues: { path: string; message: string }[] } {
  let json: unknown;
  try { json = JSON.parse(text); } catch (e) { return { json: null, issues: [{ path: "", message: `Not valid JSON: ${(e as Error).message}` }] }; }
  if (typeof json !== "object" || json === null || Array.isArray(json)) return { json: null, issues: [{ path: "", message: "The manifest must be a JSON object." }] };
  const c = checkPack(json);
  return { json: json as Record<string, unknown>, issues: c.ok ? [] : c.issues };
}

const slug = (s: string) => s.toLowerCase().normalize("NFKD").replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 49);
const IDENT = /^[a-z0-9][a-z0-9-]{1,38}\/[a-z0-9][a-z0-9-]{1,48}$/;

const STEPS = ["Choose folder", "Describe", "Build", "Publish"];
function Stepper({ at }: { at: number }) {
  return (
    <ol className="ws-steps" aria-label="Progress">
      {STEPS.map((label, n) => (
        <li key={label} className={n < at ? "done" : n === at ? "on" : ""} aria-current={n === at ? "step" : undefined}><i>{n < at ? "✓" : n + 1}</i>{label}</li>
      ))}
    </ol>
  );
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
  const [repo, setRepo] = useState("");
  const [importing, setImporting] = useState(false);
  const [caps, setCaps] = useState({ packUpload: true, repoPacks: true });
  const [repoPath, setRepoPath] = useState("");
  useEffect(() => { backend.workshop.capabilities().then(setCaps, () => undefined); }, [backend]);
  const v = useMemo(() => validateManifest(text), [text]);
  const handle = useApp((s) => (s.account.kind === "member" ? s.account.handle : ""));
  const setJson = (k: string, val: unknown) => { setText(JSON.stringify({ ...(v.json ?? {}), [k]: val }, null, 2)); setBuilt(null); };
  const setField = (k: string, val: string) => setJson(k, val);
  /** The description has to name an author, so a new author name goes into an untouched "By ..." opening, or into an empty description. */
  const setAuthor = (who: string) => {
    const blurb = String(v.json?.blurb ?? "");
    const old = credits[0]?.who ?? "";
    const untouched = blurb.trim() === "" || (old !== "" && blurb === `By ${old}. `);
    setText(JSON.stringify({ ...(v.json ?? {}), credits: [{ who, role: "author" }, ...credits.slice(1)], ...(untouched ? { blurb: who ? `By ${who}. ` : "" } : {}) }, null, 2));
    setBuilt(null);
  };
  const credits = (v.json?.credits as { who: string; role: string }[] | undefined) ?? [];
  const builds = ((v.json?.target as { builds?: string[] } | undefined)?.builds ?? []).join(", ");
  const at = !folder ? 0 : v.issues.length > 0 ? 1 : !built ? 2 : 3;

  const load = (scan: { folder: string; files: string[]; draft: unknown }) => { setFolder(scan.folder); setFiles(scan.files); const d = scan.draft as Record<string, unknown>; const c = d.credits as unknown[] | undefined; const noBlurb = String(d.blurb ?? "").trim() === ""; setText(JSON.stringify(handle && (!c || c.length === 0) ? { ...d, credits: [{ who: handle, role: "author" }], ...(noBlurb ? { blurb: `By ${handle}. ` } : {}) } : d, null, 2)); setBuilt(null); };
  const pick = async () => {
    const dir = await backend.system.pickFolder();
    if (!dir) return;
    const scan = await act(() => backend.workshop.scanFolder(dir));
    if (scan) load({ ...scan, folder: dir });
  };
  const importRepo = async () => {
    setImporting(true);
    const scan = await act(() => backend.workshop.importRepo(repo));
    setImporting(false);
    if (scan) load(scan);
  };
  const field = (k: "ident" | "title" | "rev" | "blurb", label: string, hint?: string) => (
    <div className="ws-fld"><label className="field">{label}<input className="input" value={String(v.json?.[k] ?? "")} disabled={!folder || !v.json} onChange={(e) => setField(k, e.target.value)} /></label>{hint && <span className="ws-hint">{hint}</span>}</div>
  );

  return (
    <section className="ws-build" aria-label="Pack builder">
      <div className="sec-head"><h2>New version</h2></div>
      <Stepper at={at} />

      <div className="ws-card ws-folder">
        <h3><i>1</i> Choose the folder with your mod</h3>
        <p className="ws-help">Pick the folder that holds your finished files. Lay it out the way the game expects it: the pack keeps the same folders.</p>
        <div className="toolbar">
          <button type="button" className={folder ? "btn" : "btn btn-primary"} onClick={() => void pick()}>Choose folder</button>
          <span className="mono muted small ws-path">{folder ?? "No folder chosen"}</span>
        </div>
        <form className="toolbar" onSubmit={(e) => { e.preventDefault(); void importRepo(); }}>
          <label className="grow"><span className="sr-only">Repository address</span><input className="input" placeholder="Or import: github.com/you/your-mod, or rad:z..." value={repo} onChange={(e) => setRepo(e.target.value)} /></label>
          <button type="submit" className="btn" disabled={!repo.trim() || importing}>{importing ? "Importing..." : "Import"}</button>
        </form>
        <p className="ws-hint">Private repositories work too: Git uses your own sign-in, and only the pack you build and publish ever leaves your computer.</p>
        {files.length > 0 && (
          <p className="ws-files small">
            <strong>{files.length} files found</strong>
            <span className="mono">{files.slice(0, 6).join("  ·  ")}{files.length > 6 ? `  ·  +${files.length - 6} more` : ""}</span>
          </p>
        )}
      </div>

      <div className={folder ? "ws-card ws-details" : "ws-card ws-details ws-idle"}>
        <h3><i>2</i> Describe your mod</h3>
        <p className="ws-help">{folder ? "We filled in what we could. Check the name and version: players see them in Discover." : "Available after you choose a folder. We read it and fill in what we can."}</p>
        <div className="form-grid">
          {field("title", "Title", "In English, like every mod in Discover.")}
          {field("rev", "Version", "Like 1.0.0. Raise it for every update.")}
          {field("ident", "Identifier (author/slug)", "The permanent address of the mod.")}
          {field("blurb", "Short description", "One or two sentences, in English. It must name the author, like “By Marlow. Adds tide lines to the coast.”")}
          <div className="ws-fld"><label className="field">Author<input className="input" value={credits[0]?.who ?? ""} disabled={!folder || !v.json}
            onChange={(e) => setAuthor(e.target.value)} /></label><span className="ws-hint">Who made it. Shown as the credit; add more people in pack.json.</span></div>
          <div className="ws-fld"><label className="field">Licence<input className="input" list="ws-licences" value={String(v.json?.licence ?? "")} disabled={!folder || !v.json} onChange={(e) => setField("licence", e.target.value)} /></label>
            <datalist id="ws-licences"><option value="MIT" /><option value="Apache-2.0" /><option value="GPL-3.0-only" /><option value="CC-BY-4.0" /><option value="CC-BY-NC-4.0" /><option value="CC0-1.0" /><option value="All rights reserved" /></datalist>
            <span className="ws-hint">What others may do with your files. Pick one or type its SPDX name.</span></div>
          <div className="ws-fld"><label className="field">Game versions<input className="input" value={builds} disabled={!folder || !v.json} placeholder="1.0.0.0"
            onChange={(e) => setJson("target", { ...((v.json?.target as object | undefined) ?? { game: "gta6" }), builds: e.target.value.split(",").map((b) => b.trim()).filter(Boolean) })} /></label><span className="ws-hint">The game build(s) it works with, separated by commas. Your installed build is filled in when it is known.</span></div>
        </div>
        <details className="ws-adv">
          <summary>Advanced: edit pack.json by hand</summary>
          <label className="field">pack.json<textarea className="input mono" rows={12} spellCheck={false} value={text} onChange={(e) => { setText(e.target.value); setBuilt(null); }} /></label>
        </details>
        <div aria-live="polite">
          {!folder ? null : v.issues.length === 0 ? <p className="status-ok">Manifest is valid.</p> : (
            <ul className="issues">{v.issues.map((i) => <li key={`${i.path}${i.message}`} className="status-warn"><span className="mono">{i.path || "manifest"}</span> {i.message}</li>)}</ul>
          )}
        </div>
      </div>

      <div className={at >= 2 ? "ws-card" : "ws-card ws-idle"}>
        <h3><i>3</i> Build the pack</h3>
        <p className="ws-help">Packs your files into one .hzpack file you can publish. Nothing leaves your computer yet.</p>
        <div className="toolbar">
          <button type="button" className="btn btn-primary" disabled={!folder || v.issues.length > 0} onClick={() => void act(() => backend.workshop.buildPack(folder as string, v.json)).then((b) => b && setBuilt(b))}>Build pack</button>
          {built && <span className="status-ok small">Built · {formatBytes(built.size)} · {built.fileCount} files</span>}
        </div>
        {built && <p className="mono muted small ws-path">{built.path}</p>}
      </div>

      <Screenshots ident={projectId} found={files.filter((f) => /\.(png|jpe?g)$/i.test(f) && !f.startsWith("."))} />

      {built && (
        <div className="ws-card ws-publish">
          <h3><i>4</i> Publish</h3>
          <p className="ws-help">Titles, descriptions and changelogs must be in English. The pack is checked and reviewed before it appears in Discover.</p>
          <div className="form-grid">
            <div className="ws-fld"><label className="field">Channel<select value={channel} onChange={(e) => setChannel(e.target.value as ReleaseChannel)}><option value="release">Release</option><option value="beta">Beta</option><option value="alpha">Alpha</option></select></label><span className="ws-hint">Release is for everyone. Beta and Alpha are for testers.</span></div>
            <div className="ws-fld"><label className="field">Changelog<textarea className="input" rows={3} value={changelog} onChange={(e) => setChangelog(e.target.value)} /></label><span className="ws-hint">What is new in this version, in English.</span></div>
          </div>
          {caps.packUpload && <div><button type="button" className="btn btn-primary" disabled={!changelog.trim()} onClick={() => void act(() => backend.workshop.publish({ projectId, packPath: built.path, channel, changelog }), "Upload started")}>Publish version</button></div>}
          {caps.repoPacks && (
            <div className="ws-repo">
              <h4>{caps.packUpload ? "Or publish from your repository" : "Publish from your repository"}</h4>
              <ol className="ws-help">
                <li>Copy <span className="mono">{built.path.split(/[\\/]/).pop()}</span> into your GitHub or Radicle repository (any folder, like <span className="mono">packs/</span>), then commit and push. For Radicle, also run <span className="mono">rad sync</span> so the public seed has the commit.</li>
                <li>Enter its path below. HorizonMods reads the file from your repository at its latest commit and stores only the address and the hash.</li>
              </ol>
              <p className="ws-hint">The repository must be public and the one you verified. It only has to hold the pack, not your source code. Do not rewrite or delete the file later: players download it from there.</p>
              <div className="toolbar">
                <label className="grow"><span className="sr-only">Path of the pack in your repository</span>
                  <input className="input mono" placeholder={"packs/" + built.path.split(/[\\/]/).pop()} value={repoPath} onChange={(e) => setRepoPath(e.target.value)} /></label>
                <button type="button" className={caps.packUpload ? "btn" : "btn btn-primary"} disabled={!changelog.trim() || !repoPath.trim()}
                  onClick={() => void act(() => backend.workshop.publishFromRepo({ projectId, packPath: repoPath.trim(), channel, changelog }), "Sent for review")}>Publish from repository</button>
              </div>
            </div>
          )}
        </div>
      )}
    </section>
  );
}

function NewProject({ owner, first, onDone }: { owner: string; first: boolean; onDone(): void }) {
  const backend = useBackend();
  const { act, refresh } = { act: useApp((s) => s.act), refresh: useApp((s) => s.refresh) };
  const [title, setTitle] = useState("");
  const [ident, setIdent] = useState("");
  const [touched, setTouched] = useState(false);
  const [adult, setAdult] = useState(false);
  const shown = touched ? ident : title.trim() ? `${owner}/${slug(title)}` : "";
  const ok = IDENT.test(shown) && title.trim().length > 0;
  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    void act(() => backend.workshop.createProject(title, shown, adult), "Project created").then((p) => {
      if (p) { setTitle(""); setIdent(""); setTouched(false); setAdult(false); onDone(); }
      return refresh();
    });
  };
  return (
    <form className={first ? "ws-new ws-new-first" : "ws-new"} onSubmit={submit}>
      <label className="field">Project name<input className="input" placeholder="Gulf Coast Dusk" value={title} onChange={(e) => setTitle(e.target.value)} /></label>
      <div className="ws-fld">
        <label className="field">Identifier (author/slug)<input className="input mono" placeholder={`${owner}/gulf-coast-dusk`} value={shown} onChange={(e) => { setTouched(true); setIdent(e.target.value.toLowerCase()); }} /></label>
        <span className={shown && !ok ? "ws-hint status-warn" : "ws-hint"}>{shown && !ok ? "Use lowercase letters, digits and hyphens: author/name." : "The permanent address of your mod. Filled in from the name."}</span>
      </div>
      <div className="ws-fld">
        <label className="check"><input type="checkbox" checked={adult} onChange={(e) => setAdult(e.target.checked)} /> This mod is for adults (18+)</label>
        <span className="ws-hint">Mark it if it has nudity, sexual content or strong violence. Only players aged 18 and over can see and install it. Reviewers can add or remove the mark.</span>
      </div>
      <div><button type="submit" className="btn btn-primary" disabled={!ok}>Create project</button></div>
    </form>
  );
}

/** Proof that the linked repository is yours. Reviewers see the result next to the application. */
function Ownership({ status, onChange }: { status: CreatorStatus; onChange(s: CreatorStatus): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [rid, setRid] = useState("");
  const [pass, setPass] = useState("");
  const proof = status.request?.verified;
  if (proof) return <p className="ws-note ws-ok">Verified: you own <span className="mono">{proof.ref}</span> ({proof.kind === "github" ? "GitHub, signed in as " + proof.as : "Radicle"}).</p>;
  const github = /^https:\/\/github\.com\/[^/\s]+\/[^/\s]+/i.test(status.request?.link ?? "");
  return (
    <div className="ws-verify">
      <h3>Prove the repository is yours</h3>
      <p className="ws-hint">Reviewers see this next to your application. It stops anyone from applying with somebody else's work.</p>
      {github && <div><button type="button" className="btn" onClick={() => void act(() => backend.workshop.verifyGithub(), "GitHub sign-in opened in your browser").then((s) => s && onChange(s))}>Verify with GitHub</button><span className="ws-hint"> You need admin rights on the repository. Finish in your browser; this page updates by itself.</span></div>}
      <form className="ws-new" onSubmit={(e) => { e.preventDefault(); void act(() => backend.workshop.verifyRadicle(rid, pass), "Radicle repository verified").then((s) => { setPass(""); if (s) onChange(s); }); }}>
        <label className="field">Radicle repository id<input className="input mono" placeholder="rad:z3gqcJUoA1n9HaHKufZs5FCSGazv5" value={rid} onChange={(e) => setRid(e.target.value)} /></label>
        <label className="field">Key passphrase (only if your Radicle key has one)<input className="input" type="password" autoComplete="off" value={pass} onChange={(e) => setPass(e.target.value)} /></label>
        <span className="ws-hint">Your key signs a short code on this computer. The key and the passphrase never leave it.</span>
        <div><button type="submit" className="btn" disabled={!/^rad:[1-9A-HJ-NP-Za-km-z]{20,64}$/.test(rid.trim())}>Sign and verify</button></div>
      </form>
    </div>
  );
}

/** Shown instead of the Workshop while the server still lists the account as a plain user. */
function CreatorApply({ status, onChange }: { status: CreatorStatus; onChange(s: CreatorStatus): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [about, setAbout] = useState("");
  const [link, setLink] = useState("");
  const req = status.request;
  // While the application waits, the server changes underneath us: a GitHub sign-in finishes in the browser, a reviewer decides.
  // Re-read it every few seconds and when the window regains focus, so nobody has to press a button to see it.
  const latest = useRef({ status, onChange });
  latest.current = { status, onChange };
  const waiting = req?.status === "pending";
  useEffect(() => {
    if (!waiting) return;
    const tick = () => {
      if (document.hidden) return;
      backend.workshop.creatorStatus().then((s) => { if (JSON.stringify(s) !== JSON.stringify(latest.current.status)) latest.current.onChange(s); }, () => {});
    };
    const timer = setInterval(tick, 3000);
    window.addEventListener("focus", tick);
    return () => { clearInterval(timer); window.removeEventListener("focus", tick); };
  }, [waiting, backend]);
  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    void act(() => backend.workshop.applyCreator(about, link), "Application sent").then((s) => s && onChange(s));
  };
  const recheck = () => void act(() => backend.workshop.creatorStatus()).then((s) => s && onChange(s));
  return (
    <section className="ws-first" aria-label="Creator application">
      <Cover ident="horizonmods/workshop" size="panel" />
      <div className="ws-first-body">
      <h2>Become a creator</h2>
      <p>Every mod in Discover has a person behind it. Tell us what you make and a reviewer answers here, in the app.</p>
      <p className="ws-flow"><b>1</b> Apply <i aria-hidden="true">›</i> <b>2</b> A reviewer decides <i aria-hidden="true">›</i> <b>3</b> Publish</p>
      {req?.status === "pending" ? (
        <>
          <p className="ws-note">Your application is waiting for a reviewer.</p>
          <Ownership status={status} onChange={onChange} />
          <div><button type="button" className="btn" onClick={recheck}>Check again</button></div>
        </>
      ) : (
        <form className="ws-new" onSubmit={submit}>
          {req?.status === "rejected" && <p className="ws-note">Your last application was not accepted{req.message ? `: ${req.message}` : "."} You can apply again.</p>}
          <label className="field">Link to your work<input className="input" type="url" required placeholder="https://github.com/you/your-mods" value={link} onChange={(e) => setLink(e.target.value)} /></label>
          <span className="ws-hint">A repository, a video or a page where we can see what you have made. Reviewers open it.</span>
          <label className="field">What do you make? (in English)<textarea className="input" rows={4} maxLength={1000} placeholder="Lighting and weather mods for the Gulf Coast. Two finished packs for ViceMods." value={about} onChange={(e) => setAbout(e.target.value)} /></label>
          <div><button type="submit" className="btn btn-primary" disabled={!/^https?:\/\/[^\s/]+\.[^\s/]+/i.test(link.trim()) || about.trim().length < 20}>Send application</button><span className="ws-hint"> A link and at least 20 characters.</span></div>
        </form>
      )}
      </div>
    </section>
  );
}

/** Screenshots are read from the creator's verified repository; nothing is uploaded from here. */
function Screenshots({ ident, found }: { ident: string; found: string[] }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [paths, setPaths] = useState("");
  const [state, setState] = useState<GalleryState | null>(null);
  const load = () => backend.workshop.gallery(ident).then((g) => { setState(g); setPaths(g.items.map((i) => i.path).join("\n")); }, () => setState(null));
  useEffect(() => { void load(); }, [ident]); // eslint-disable-line react-hooks/exhaustive-deps
  const list = paths.split("\n").map((p) => p.trim()).filter(Boolean);
  const add = (p: string[]) => setPaths([...new Set([...list, ...p])].slice(0, 5).join("\n"));
  const unused = found.filter((p) => !list.includes(p));
  const waiting = state?.items.some((i) => i.status === "in_review");
  return (
    <div className="ws-card ws-shots">
      <h3>Screenshots <span className="muted small">optional</span>{state && state.items.length > 0 ? " (" + state.items.length + (waiting ? ", waiting for review" : "") + ")" : ""}</h3>
      <p className="ws-help">Put up to 5 PNG or JPEG files (2 MiB each) in your repository and list their paths, one per line, like <span className="mono">screenshots/coast.png</span>. The server reads them from the latest commit, so the repository must be public and the one you verified. A reviewer approves them before anyone sees them.</p>
      {unused.length > 0 && (
        <div className="ws-found" role="group" aria-label="Images found in your folder">
          <span className="small muted">Found in your folder:</span>
          {unused.slice(0, 12).map((p) => <button key={p} type="button" className="btn btn-s btn-ghost mono" disabled={list.length >= 5} onClick={() => add([p])}>+ {p}</button>)}
          {unused.length > 1 && <button type="button" className="btn btn-s" disabled={list.length >= 5} onClick={() => add(unused)}>Add all (up to 5)</button>}
          <span className="ws-hint">Paths are relative to the folder you chose. They must match where the files are in your repository; edit them below if the folder is not the repository root.</span>
        </div>
      )}
      <textarea className="input mono" rows={4} aria-label="Screenshot paths" placeholder="screenshots/coast.png" value={paths} onChange={(e) => setPaths(e.target.value)} />
      <div className="row-end"><button type="button" className="btn btn-s" disabled={list.length === 0 || list.length > 5}
        onClick={() => void act(() => backend.workshop.setGallery(ident, list), "Screenshots sent for review").then(load)}>Send for review</button></div>
    </div>
  );
}

export function Workshop() {
  const backend = useBackend();
  const { account, projects } = { account: useApp((s) => s.account), projects: useApp((s) => s.projects) };
  const refresh = useApp((s) => s.refresh);
  const [creator, setCreator] = useState<CreatorStatus | null>(null);
  const [sel, setSel] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [marking, setMarking] = useState(false);
  const act = useApp((s) => s.act);
  const [tour, setTour] = useState(false);
  const member = account.kind !== "guest";
  // If the server cannot be reached the form stays hidden; publishing then fails with its own message.
  useEffect(() => {
    if (member) backend.workshop.creatorStatus().then(setCreator, () => setCreator(null));
  }, [member, backend]);
  const guided = member && creator !== null && creator.role !== "user"; // the tutorial describes the builder, which plain users do not see
  useEffect(() => {
    if (!guided) return;
    const open = () => setTour(true);
    window.addEventListener(WORKSHOP_TOUR_EVENT, open);
    const t = globalThis.localStorage?.getItem(WORKSHOP_TOUR_KEY) ? undefined : setTimeout(open, 600);
    return () => { clearTimeout(t); window.removeEventListener(WORKSHOP_TOUR_EVENT, open); };
  }, [guided]);
  if (account.kind === "guest") return <SignInPanel reason="Publishing needs an account so your mods carry your name. Everything else in HorizonMods works without one." />;
  const project = projects.find((p) => p.id === (sel ?? projects[0]?.id));
  const owner = account.handle.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "") || "me";
  const lastStatus = (p: WorkshopProject) => p.versions[0]?.status;

  return (
    <div className="ws">
      <header className="ws-head">
        <div>
          <h1>Workshop</h1>
          <p>{creator?.role === "user" ? "Apply to publish your mods. Once a reviewer approves you, you can build packs from your files and share them with the community." : "Share your mods with the community. Create a project, build a pack from your files and publish it."}</p>
        </div>
        {guided && <button type="button" className="btn btn-ghost" onClick={() => window.dispatchEvent(new Event(WORKSHOP_TOUR_EVENT))}>Show the tutorial</button>}
      </header>

      {creator?.role === "user" ? (
        <CreatorApply status={creator} onChange={(s) => { setCreator(s); if (s.role !== "user") void refresh(); }} />
      ) : projects.length === 0 ? (
        <section className="ws-first" aria-label="First project">
          <Cover ident="horizonmods/workshop" size="panel" />
          <div className="ws-first-body">
            <h2>Start your first project</h2>
            <p>A project is one mod. Name it here, then add versions as you improve it.</p>
            <NewProject owner={owner} first onDone={() => setSel(null)} />
          </div>
        </section>
      ) : (
        <div className="ws-layout">
          <aside className="ws-projects" aria-label="Projects">
            <div className="sec-head"><h2>Projects</h2><button type="button" className="btn btn-s" onClick={() => setAdding((a) => !a)}>{adding ? "Cancel" : "+ New"}</button></div>
            {adding && <div className="ws-card"><NewProject owner={owner} first={false} onDone={() => setAdding(false)} /></div>}
            <ul className="ws-plist">{projects.map((p) => {
              const st = lastStatus(p);
              return (
                <li key={p.id}>
                  <button type="button" className="ws-proj" aria-pressed={p.id === project?.id} onClick={() => setSel(p.id)}>
                    <Cover ident={p.ident} size="thumb" />
                    <span className="ws-proj-text"><strong>{p.title}</strong><span className="mono">{p.ident}</span></span>
                    {st && <span className={`status status-${TONE[st]}`} title={STATUS_LABEL[st]}><span aria-hidden="true">●</span></span>}
                  </button>
                </li>
              );
            })}</ul>
          </aside>

          {project && (
            <div className="ws-main">
              <section aria-label="Versions" className="ws-card ws-versions">
                <div className="ws-proj-head"><Cover ident={project.ident} size="thumb" /><div><h2>{project.title}{project.adult && <span className="pill adult-pill">18+</span>}</h2><span className="mono muted small">{project.ident}</span></div>{!project.adult && <button type="button" className="btn btn-s btn-ghost" onClick={() => setMarking(true)}>Mark as 18+</button>}</div>
                {marking && <Confirm title="Mark this mod as 18+?" confirmLabel="Mark as 18+" danger={false} onConfirm={() => void act(() => backend.workshop.markAdult(project.ident), "Marked as 18+").then(() => refresh())} onClose={() => setMarking(false)}><p>Only players aged 18 and over will see and install it. You cannot take the mark off yourself; reviewers can.</p></Confirm>}
                {project.versions.length === 0 ? (
                  <p className="ws-help">No versions yet. Follow the steps below to publish the first one.</p>
                ) : (
                  <ul className="ws-timeline">{project.versions.map((v) => (
                    <li key={v.rev}>
                      <div className="ws-ver"><strong className="mono">{v.rev}</strong><span className="pill">{v.channel}</span><span className={`status status-${TONE[v.status]}`}><span aria-hidden="true">●</span> {STATUS_LABEL[v.status]}</span></div>
                      <p className="small muted">{STATUS_HINT[v.status]}</p>
                      {v.note && <p className="ws-note small">{v.note}</p>}
                    </li>
                  ))}</ul>
                )}
              </section>
              <PackBuilder key={project.id} projectId={project.id} />
            </div>
          )}
        </div>
      )}
      {tour && <Tour steps={WORKSHOP_STEPS} onClose={() => { globalThis.localStorage?.setItem(WORKSHOP_TOUR_KEY, "1"); setTour(false); }} />}
    </div>
  );
}
