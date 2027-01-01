import { useEffect, useState } from "react";
import { CheckFile } from "../components/CheckFile";
import { ModPanel } from "../components/ModPanel";
import { Confirm, Cover, Empty, Status, Switch } from "../components/ui";
import type { Compat, LibraryMod } from "../ipc/contract";
import { lacks } from "../lib/needs";
import { useOpenClashes } from "../lib/settled";
import { formatBytes, modStatus } from "../lib/status";
import { useApp, useBackend } from "../state/store";

/** Mods that need another one go first, so a group can be switched off or removed in one go. */
export function dependentsFirst(ids: string[], mods: LibraryMod[]): string[] {
  const left = [...ids];
  const out: string[] = [];
  while (left.length > 0) {
    const free = left.findIndex((id) => !mods.some((m) => m.enabled && m.ident !== id && left.includes(m.ident) && m.needs.includes(id)));
    out.push(...left.splice(Math.max(free, 0), 1)); // mods that need each other in a loop: any of them can go first
  }
  return out;
}

type SortKey = "title" | "owner" | "topic" | "added" | "size";

/** The versions as the Garage last showed them, in this run. */
const lookedAt = new WeakMap<object, Map<string, string>>();

export function Garage() {
  const backend = useBackend();
  const clashes = useOpenClashes();
  const addFile = useApp((s) => s.installFile);
  const { mods, selected, select, setEnabled, uninstall, act, refresh } = {
    mods: useApp((s) => s.mods), selected: useApp((s) => s.selected), select: useApp((s) => s.select),
    setEnabled: useApp((s) => s.setEnabled), uninstall: useApp((s) => s.uninstall), act: useApp((s) => s.act), refresh: useApp((s) => s.refresh),
  };
  const running = useApp((s) => s.game?.running ?? false);
  const updatable = useApp((s) => s.updatable);
  const waiting = (m: { ident: string; rev: string }) => updatable.some((u) => u.ident === m.ident && u.to !== m.rev);
  const [q, setQ] = useState("");
  const [compat, setCompat] = useState<Compat | "all">("all");
  const [onlyUpdates, setOnlyUpdates] = useState(false);
  const [sort, setSort] = useState<SortKey>("title");
  const [ticked, setChecked] = useState<string[]>([]);
  const checked = ticked.filter((id) => mods.some((m) => m.ident === id)); // one can be uninstalled from the panel meanwhile
  const [confirm, setConfirm] = useState(false);
  const [check, setCheck] = useState(false);
  const flagged = new Set(clashes.flatMap((c) => c.idents));
  // a row lights up once when its mod has a new version since the Garage was last looked at, also after updating elsewhere
  const [fresh, setFresh] = useState<string[]>([]);
  useEffect(() => {
    const before = lookedAt.get(backend);
    lookedAt.set(backend, new Map(mods.map((m) => [m.ident, m.rev])));
    const changed = mods.filter((m) => before?.has(m.ident) && before.get(m.ident) !== m.rev).map((m) => m.ident);
    if (changed.length) setFresh(changed);
  }, [mods, backend]);
  useEffect(() => {
    if (!fresh.length) return;
    const t = setTimeout(() => setFresh([]), 900);
    return () => clearTimeout(t);
  }, [fresh]);

  const rows = mods
    .filter((m) => (compat === "all" || m.compat === compat) && (!onlyUpdates || waiting(m)) && `${m.title} ${m.owner}`.toLowerCase().includes(q.trim().toLowerCase()))
    .sort((a, b) => (sort === "added" ? (b.addedAt ?? 0) - (a.addedAt ?? 0) : sort === "size" ? b.size - a.size : a[sort].localeCompare(b[sort])) || a.title.localeCompare(b.title));
  // ticked before the search or a filter was changed: still part of every bulk action, so the bar and the question say so
  const unseen = checked.filter((id) => !rows.some((m) => m.ident === id));
  const toggle = (id: string) => setChecked((c) => (c.includes(id) ? c.filter((x) => x !== id) : [...c, id]));
  const bulk = async (on: boolean) => { for (const id of on ? checked : dependentsFirst(checked, mods)) await setEnabled(id, on); };
  const installFile = async () => {
    const path = await backend.system.pickFile(["hzpack"]);
    if (path && (await addFile(path))) await refresh();
  };

  return (
    <div className="home">
      <div className="home-main">
        <div className="row-between"><h1>Garage</h1><span className="head-actions"><span className="muted small drop-hint">or drop a .hzpack file on the window</span><button type="button" className="btn btn-ghost" onClick={() => setCheck(true)}>Check a file</button><button type="button" className="btn btn-primary" onClick={() => void installFile()}>Install from file</button></span></div>
        <div className="toolbar">
          <label className="search"><span className="sr-only">Search the Garage</span><input className="input" type="search" placeholder="Search installed mods" value={q} onChange={(e) => setQ(e.target.value)} /></label>
          <label className="small muted">Compatibility{" "}
            <select value={compat} onChange={(e) => setCompat(e.target.value as Compat | "all")}>
              <option value="all">All</option><option value="compatible">Compatible</option><option value="needs-update">Needs update</option><option value="incompatible">Incompatible</option><option value="unknown">Unknown</option>
            </select>
          </label>
          {(onlyUpdates || mods.some(waiting)) && <button type="button" className={`btn btn-s${onlyUpdates ? "" : " btn-ghost"}`} aria-pressed={onlyUpdates} onClick={() => setOnlyUpdates(!onlyUpdates)}>Update available ({mods.filter(waiting).length})</button>}
          <label className="small muted">Sort{" "}
            <select value={sort} onChange={(e) => setSort(e.target.value as SortKey)}><option value="title">Name</option><option value="owner">Creator</option><option value="topic">Type</option><option value="added">Recently added</option><option value="size">Size</option></select>
          </label>
        </div>
        {checked.length > 0 && (
          <div className="toolbar" role="group" aria-label="Bulk actions">
            <span className="small">{checked.length} selected{unseen.length > 0 && `, ${unseen.length} of them not in the list below`}</span>
            <button type="button" className="btn btn-s" onClick={() => void bulk(true)}>Turn on</button>
            <button type="button" className="btn btn-s" onClick={() => void bulk(false)}>Turn off</button>
            <button type="button" className="btn btn-s btn-danger" onClick={() => setConfirm(true)}>Uninstall</button>
          </div>
        )}
        <section aria-label="Installed mods" className="table-wrap">
          <table className="list">
            <thead><tr><th><span className="sr-only">Select</span></th><th>Mod</th><th className="col-type">Type</th><th>Version</th><th className="col-size">Size</th><th>Status</th><th>On</th></tr></thead>
            <tbody>
              {rows.map((m) => {
                const st = modStatus(m, flagged.has(m.ident), lacks(m, mods).length > 0);
                return (
                  <tr key={m.ident} className={`${selected === m.ident ? "sel" : ""}${fresh.includes(m.ident) ? " just-updated" : ""}`}>
                    <td><input type="checkbox" aria-label={`Select ${m.title}`} checked={checked.includes(m.ident)} onChange={() => toggle(m.ident)} /></td>
                    <td><button type="button" className="row-link" aria-pressed={selected === m.ident} onClick={() => select(m.ident)}><Cover ident={m.ident} size="thumb" /><span><strong>{m.title}</strong><span className="muted small">{m.owner}{m.review === "unreviewed" ? " · not a reviewed release" : ""}</span></span></button></td>
                    <td className="col-type">{m.topic}</td><td className="mono muted">{m.pinnedRev ? `${m.rev} (pinned)` : m.rev}{waiting(m) && <span className="pill pill-warn up-badge">Update</span>}</td><td className="mono muted col-size">{formatBytes(m.size)}</td><td><Status tone={st.tone}>{st.label}</Status></td>
                    <td><Switch label={`${m.title} on`} checked={m.enabled} disabled={running} onChange={(v) => void setEnabled(m.ident, v)} /></td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          {rows.length === 0 && <Empty title="No mods here">{mods.length ? "No mod matches these filters." : "Install from Discover or from a .hzpack file."}</Empty>}
        </section>
        {mods.length > 0 && <p className="small muted">{mods.length} {mods.length === 1 ? "mod" : "mods"} installed, {formatBytes(mods.reduce((n, m) => n + m.size, 0))} on disk.</p>}
      </div>
      <ModPanel mod={mods.find((m) => m.ident === selected)} detailed />
      {check && <CheckFile onClose={() => setCheck(false)} />}
      {confirm && (
        <Confirm title={`Uninstall ${checked.length} ${checked.length === 1 ? "mod" : "mods"}?`} confirmLabel="Uninstall" onClose={() => setConfirm(false)} onConfirm={() => void (async () => { await uninstall(...dependentsFirst(checked, mods)); setChecked([]); })()}>
          <p>{checked.length === 1 ? "Its" : "Their"} files are taken out of the game right away.</p>
          <ul className="small bulk-names">{[...unseen, ...checked.filter((id) => !unseen.includes(id))].map((id) => <li key={id}>{mods.find((m) => m.ident === id)?.title} <span className="mono muted">{id}</span>{unseen.includes(id) && " (not in the list right now)"}</li>)}</ul>
        </Confirm>
      )}
    </div>
  );
}
