import type { Discover as DiscoverData, ModDetail, ModSummary, SearchResult } from "@horizon/contracts";
import { WhatItDoes } from "../components/WhatItDoes";
import { useEffect, useState } from "react";
import { useSearchParams } from "react-router";
import { Cover, Empty, Modal } from "../components/ui";
import { ModTile, ModView, compact, modLook as look } from "../components/ModView";
import { Feedback } from "../components/Feedback";
import { formatBytes } from "../lib/status";
import { useApp, useBackend } from "../state/store";



type Sort = "trending" | "new" | "updated" | "rating";

function useInstallState() {
  const mods = useApp((s) => s.mods);
  const transfers = useApp((s) => s.transfers);
  return (ident: string): "installed" | "queued" | "available" =>
    mods.some((m) => m.ident === ident) ? "installed" : transfers.some((t) => t.ident === ident && ["queued", "active", "paused", "verifying"].includes(t.state)) ? "queued" : "available";
}

function Card({ mod, build, onOpen }: { mod: ModSummary; build: string | null; onOpen(): void }) {
  const install = useApp((s) => s.installFromCatalog);
  const state = useInstallState()(mod.ident);
  const fits = build && mod.builds.length ? mod.builds.includes(build) : null; // a mod that lists no builds is not "another build"
  return (
    <ModTile mod={look(mod)} open={onOpen} flag={fits === false ? "Other build" : undefined}
      foot={<button type="button" className={state === "available" ? "btn btn-primary btn-s" : "btn btn-s"} disabled={state !== "available" || fits === false} title={fits === false ? "This mod is not for your game build" : undefined} onClick={() => void install(mod.ident)}>
        {state === "installed" ? "Installed" : state === "queued" ? "Queued" : fits === false ? "Other build" : "Get"}
      </button>} />
  );
}

function Spotlight({ mod, onOpen }: { mod: ModSummary; onOpen(): void }) {
  const install = useApp((s) => s.installFromCatalog);
  const state = useInstallState()(mod.ident);
  return (
    <section className="spotlight" aria-label="Featured mod">
      <div className="spot-art" aria-hidden="true"><Cover ident={mod.ident} /></div>
      <div className="spot-copy">
        <span className="eyebrow">FEATURED THIS WEEK</span>
        <h2>{mod.title}</h2>
        <p>{mod.blurb}</p>
        <span className="muted small">{mod.owner} · {mod.topics[0] ?? mod.class} · {compact(mod.installs)} installs{mod.rating ? ` · ★ ${mod.rating.toFixed(1)}` : ""}</span>
        <div className="spot-actions">
          <button type="button" className={state === "available" ? "btn btn-primary" : "btn"} disabled={state !== "available"} onClick={() => void install(mod.ident)}>{state === "installed" ? "Installed" : state === "queued" ? "Queued" : "Get"}</button>
          <button type="button" className="btn btn-ghost" onClick={onOpen}>Details</button>
        </div>
      </div>
    </section>
  );
}

function Detail({ ident, onClose }: { ident: string; onClose(): void }) {
  const backend = useBackend();
  const install = useApp((s) => s.installFromCatalog);
  const act = useApp((s) => s.act);
  const state = useInstallState()(ident);
  const [d, setD] = useState<ModDetail | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [shots, setShots] = useState<string[]>([]);
  useEffect(() => { backend.catalog.gallery(ident).then(setShots, () => setShots([])); }, [backend, ident]);
  useEffect(() => { setD(null); setErr(null); backend.catalog.detail(ident).then(setD, (e: Error) => setErr(e.message)); }, [backend, ident]);
  return (
    <Modal title="Mod details" onClose={onClose} wide>
      {err && <p role="alert" className="status-bad">{err}</p>}
      {!d && !err && <div className="gallery-stage mv-skel" role="status" aria-label="Loading" />}
      {d && (
        <div className="stack">
          <ModView mod={{ ...look(d), description: d.description, needs: d.needs, versions: d.versions }} sources={shots} />
          <WhatItDoes licence={d.licence} permissions={d.permissions} features={d.features} source={d.source} />
          <Feedback ident={d.ident} />
          <div className="mv-action">
            <span className="muted small mono">{d.latestRev}{d.versions.find((v) => v.rev === d.latestRev) ? ` · ${formatBytes(d.versions.find((v) => v.rev === d.latestRev)!.size)}` : ""} · {compact(d.installs)} installs</span>
            <span className="mv-actions">
            <button type="button" className="btn btn-ghost" onClick={() => void act(async () => { await navigator.clipboard.writeText(`horizon://mod/${d.ident}`); return true; }, "Link copied")}>Copy link</button>
            <button type="button" className="btn btn-primary" disabled={state !== "available"} onClick={() => void install(d.ident)}>
              {state === "installed" ? "Installed" : state === "queued" ? "Queued in Transfers" : "Get"}
            </button>
            </span>
          </div>
        </div>
      )}
    </Modal>
  );
}

export function Discover() {
  const backend = useBackend();
  const build = useApp((s) => s.game?.installs.find((i) => i.id === s.game?.activeId)?.build ?? null);
  const online = useApp((s) => s.online);
  const [q, setQ] = useState("");
  const [topic, setTopic] = useState<string | null>(null);
  const [fits, setFits] = useState(false);
  const [code, setCode] = useState(false);
  const [sort, setSort] = useState<Sort>("trending");
  const [debounced, setDebounced] = useState("");
  const [data, setData] = useState<{ result: SearchResult; sections: DiscoverData["sections"] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [params] = useSearchParams();
  const [open, setOpen] = useState<string | null>(params.get("mod"));
  const linked = params.get("mod");
  useEffect(() => { if (linked) setOpen(linked); }, [linked]);
  const [retry, setRetry] = useState(0);

  useEffect(() => { const t = setTimeout(() => setDebounced(q), 150); return () => clearTimeout(t); }, [q]);
  useEffect(() => {
    let alive = true;
    Promise.all([backend.catalog.search({ q: debounced || undefined, topic: topic ?? undefined, build: fits && build ? build : undefined, sort }), backend.catalog.discover()])
      .then(([result, d]) => { if (alive) { setData({ result, sections: d.sections }); setError(null); } })
      .catch((e: Error) => { if (alive) setError(e.message); });
    return () => { alive = false; };
  }, [backend, debounced, topic, fits, build, sort, retry, online]);

  const browsing = !debounced && !topic && !fits && !code;
  const isCode = (m: ModSummary) => m.class === "plugin" || m.class === "hook";
  const items = (data?.result.items ?? []).filter((m) => !code || isCode(m));

  return (
    <div className="discover">
      <aside aria-label="Filters" className="filters">
        <label className="search"><span className="sr-only">Search mods</span>
          <input className="input" type="search" placeholder="Search mods" value={q} onChange={(e) => setQ(e.target.value)} />
        </label>
        <div className="stack-s">
          <span className="eyebrow">CATEGORY</span>
          <button type="button" className="facet" aria-pressed={topic === null} onClick={() => setTopic(null)}>All</button>
          {data?.result.facets.topic.map((f) => (
            <button key={f.value} type="button" className="facet" aria-pressed={topic === f.value} onClick={() => setTopic(f.value)}><span style={{ textTransform: "capitalize" }}>{f.value}</span><span className="muted small">{f.count}</span></button>
          ))}
        </div>
        <fieldset className="stack-s"><legend className="eyebrow">SHOW</legend>
          <label className="check"><input type="checkbox" checked={fits} onChange={(e) => setFits(e.target.checked)} disabled={!build} /> Fits my build</label>
          <label className="check"><input type="checkbox" checked={code} onChange={(e) => setCode(e.target.checked)} /> Contains code</label>
        </fieldset>
      </aside>
      <section className="discover-main" aria-label="Results">
        <div className="row-between">
          <h1>Discover</h1>
          <label className="small muted">Sort{" "}
            <select value={sort} onChange={(e) => setSort(e.target.value as Sort)}>
              <option value="trending">Trending</option><option value="new">New</option><option value="updated">Updated</option><option value="rating">Rating</option>
            </select>
          </label>
        </div>
        {error && (
          <div role="alert" className="note note-warn">{error} <button type="button" className="btn btn-s" onClick={() => setRetry((n) => n + 1)}>Try again</button></div>
        )}
        {!data && !error && <div className="grid" aria-busy="true" aria-label="Loading mods">{Array.from({ length: 6 }, (_, i) => <div key={i} className="card skeleton" />)}</div>}
        {browsing && !error && data?.sections[0]?.items[0] && <Spotlight mod={data.sections[0].items[0]} onOpen={() => setOpen(data.sections[0]!.items[0]!.ident)} />}
        {browsing && !error && data?.sections.map((s, si) => (
          <section key={s.id} aria-labelledby={`sec-${s.id}`}>
            <div className="sec-head"><h2 id={`sec-${s.id}`}>{s.title}</h2><span className="muted small">{s.items.length} mods</span></div>
            <div className="rail">{(si === 0 ? s.items.slice(1) : s.items).map((m) => <Card key={m.ident} mod={m} build={build} onOpen={() => setOpen(m.ident)} />)}</div>
          </section>
        ))}
        {!browsing && !error && (items.length ? <div className="grid">{items.map((m) => <Card key={m.ident} mod={m} build={build} onOpen={() => setOpen(m.ident)} />)}</div> : <Empty title="Nothing matches">Try fewer filters or another spelling.</Empty>)}
      </section>
      {open && <Detail ident={open} onClose={() => setOpen(null)} />}
    </div>
  );
}
