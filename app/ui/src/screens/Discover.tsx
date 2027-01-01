import { compareRev } from "../lib/version";
import { useChanged, useFlip } from "../lib/motion";
import { InstallText } from "../components/InstallText";
import type { Discover as DiscoverData, ModDetail, ModSummary, SearchResult } from "@horizon/contracts";
import { WhatItDoes } from "../components/WhatItDoes";
import { useEffect, useRef, useState } from "react";
import { useNavigate, useSearchParams } from "react-router";
import { Cover, Empty, Modal } from "../components/ui";
import { ModTile, ModView, compact, modLook as look } from "../components/ModView";
import { Feedback } from "../components/Feedback";
import { useInstallState, useModUpdate } from "../lib/installState";
import { SITE, typedBundleCode } from "../lib/share";
import { formatBytes } from "../lib/status";
import { useApp, useBackend } from "../state/store";




type Sort = "trending" | "new" | "updated" | "rating";
const HIDE_KEY = "hz.discover.hideInstalled";
/** Two lists, each in the order asked for, taken in turn: one after the other would put every plugin above every hook. */
const inTurn = <T,>([a = [], b = []]: T[][]): T[] => Array.from({ length: Math.max(a.length, b.length) }, (_, i) => [a[i], b[i]]).flat().filter((x): x is Awaited<T> => x !== undefined) as T[];

/** From how many mods the page has a featured one, and from how many it also has shelves. Below that, one list says it all. */
const SPOTLIGHT_FROM = 6;
const SHELVES_FROM = 12;
const SHELF_MIN = 3;

/** The featured mod and the shelves, each mod in one place only. */
function shelve(sections: DiscoverData["sections"], total: number) {
  const spot = total >= SPOTLIGHT_FROM ? sections[0]?.items[0] : undefined;
  const shown = new Set(spot ? [spot.ident] : []);
  const shelves = total < SHELVES_FROM ? [] : sections.flatMap((s) => {
    const items = s.items.filter((m) => !shown.has(m.ident));
    if (items.length < SHELF_MIN) return [];
    items.forEach((m) => shown.add(m.ident));
    return [{ ...s, items }];
  });
  return { spot, shelves, shown };
}

function Card({ mod, build, onOpen }: { mod: ModSummary; build: string | null; onOpen(): void }) {
  const install = useApp((s) => s.installFromCatalog);
  const state = useInstallState()(mod.ident);
  const fits = build && mod.builds.length ? mod.builds.includes(build) : null; // a mod that lists no builds is not "another build"
  return (
    <ModTile flip={mod.ident} mod={look(mod)} open={onOpen} flag={fits === false ? "Other build" : undefined}
      foot={<button type="button" className={state === "available" ? "btn btn-primary btn-s" : "btn btn-s"} disabled={state !== "available" || fits === false} title={fits === false ? "This mod is not for your game build" : undefined} onClick={() => void install(mod.ident)}>
        <InstallText ident={mod.ident} state={state}>{state === "installed" ? "Installed" : state === "queued" ? "Queued" : fits === false ? "Other build" : "Get"}</InstallText>
      </button>} />
  );
}

function Spotlight({ mod, onOpen }: { mod: ModSummary; onOpen(): void }) {
  const install = useApp((s) => s.installFromCatalog);
  const other = useOtherBuild(mod.builds);
  const state = useInstallState()(mod.ident);
  return (
    <section className="spotlight" aria-label="Featured mod">
      <div className="spot-art" aria-hidden="true"><Cover ident={mod.ident} /></div>
      <div className="spot-copy">
        <span className="eyebrow">FEATURED THIS WEEK</span>
        <h2>{mod.title}</h2>
        <p>{mod.blurb}</p>
        <span className="muted small">{mod.owner} · {mod.topics[0] ?? mod.class} · {compact(mod.installs)} installs{(mod as ModSummary & { recommends?: number }).recommends ? ` · ♥ ${compact((mod as ModSummary & { recommends: number }).recommends)}` : ""}{mod.rating ? ` · ★ ${mod.rating.toFixed(1)}` : ""}</span>
        <div className="spot-actions">
          <button type="button" className={state === "available" ? "btn btn-primary" : "btn"} disabled={state !== "available" || other} title={other ? OTHER_BUILD : undefined} onClick={() => void install(mod.ident)}><InstallText ident={mod.ident} state={state}>{state === "installed" ? "Installed" : state === "queued" ? "Queued" : other ? "Other build" : "Get"}</InstallText></button>
          <button type="button" className="btn btn-ghost" onClick={onOpen}>Details</button>
        </div>
      </div>
    </section>
  );
}

const OTHER_BUILD = "This mod is not for your game build";
/** True when the mod names the game builds it works with and the player's is not one of them. */
function useOtherBuild(builds: string[] | undefined): boolean {
  const build = useApp((s) => s.game?.installs.find((i) => i.id === s.game?.activeId)?.build ?? null);
  return !!build && !!builds?.length && !builds.includes(build);
}

/** Following one mod: its new versions show up in the notifications. Signed-in people only, and not on their own mods. */
function FollowMod({ ident, owner }: { ident: string; owner: string }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const account = useApp((s) => s.account);
  const me = account.kind === "member" ? account.handle : null;
  const [on, setOn] = useState<boolean | "unknown" | null>(null);
  const [asked, setAsked] = useState(0);
  useEffect(() => {
    let live = true;
    setOn(null);
    if (me) backend.catalog.following().then((f) => { if (live) setOn(f.mods.includes(ident)); }, () => { if (live) setOn("unknown"); });
    return () => { live = false; };
  }, [backend, ident, me, asked]);
  if (!me || me === owner) return null;
  if (on === "unknown") return <button type="button" className="btn btn-ghost" title="We could not load whether you follow this mod" onClick={() => setAsked((n) => n + 1)}>Check Follow again</button>;
  const toggle = async () => {
    const next = !on;
    if (await act(async () => { await (next ? backend.catalog.follow(ident) : backend.catalog.unfollow(ident)); return true; }, next ? "Following: new versions show up under the bell" : "No longer following this mod")) setOn(next);
  };
  return <button type="button" className="btn btn-ghost" disabled={on === null} aria-pressed={on ?? false} title={on ? "Stop following this mod" : "Hear about new versions of this mod"} onClick={() => void toggle()}>{on ? "Following" : "Follow"}</button>;
}

function Detail({ ident, onClose }: { ident: string; onClose(): void }) {
  const backend = useBackend();
  const install = useApp((s) => s.installFromCatalog);
  const act = useApp((s) => s.act);
  const state = useInstallState()(ident);
  const arrived = useChanged(state, (_, now) => now === "installed");
  const [params] = useSearchParams();
  const navigate = useNavigate();
  const select = useApp((s) => s.select);
  const newer = useModUpdate(ident);
  const off = useApp((s) => s.mods.some((m) => m.ident === ident && !m.enabled));
  const setEnabled = useApp((s) => s.setEnabled);
  const installed = useApp((s) => s.mods.find((m) => m.ident === ident)?.rev);
  const [d, setD] = useState<ModDetail | null>(null);
  const other = useOtherBuild(d?.builds);
  const code = d?.class === "plugin" || d?.class === "hook" || (d?.permissions?.length ?? 0) > 0;
  const [err, setErr] = useState<string | null>(null);
  const [shots, setShots] = useState<string[]>([]);
  const [tries, setTries] = useState(0);
  // an answer about the mod that was open before is dropped
  useEffect(() => {
    let live = true;
    setD(null); setErr(null); setShots([]);
    backend.catalog.gallery(ident).then((s) => live && setShots(s), () => undefined);
    backend.catalog.detail(ident).then((m) => live && setD(m), (e: Error) => live && setErr(e.message));
    return () => { live = false; };
  }, [backend, ident, tries]);
  const build = useApp((s) => s.game?.installs.find((i) => i.id === s.game?.activeId)?.build ?? null);
  const size = d?.versions.find((v) => v.rev === d.latestRev)?.size;
  return (
    <Modal title="Mod details" onClose={onClose} wide>
      {err && <div role="alert" className="stack"><p className="status-bad">{err}</p><p><button type="button" className="btn" onClick={() => setTries((n) => n + 1)}>Try again</button></p></div>}
      {!d && !err && <div className="gallery-stage mv-skel" role="status" aria-label="Loading" />}
      {d && (
        <div className="stack">
          <ModView mod={{ ...look(d), description: d.description, coauthors: (d as { coauthors?: string[] }).coauthors, needs: d.needs, externalNeeds: d.externalNeeds, versions: d.versions }} sources={shots}
            versionAction={(v) => state !== "queued" && (v.channel !== "release" ? <button type="button" className="btn btn-s" aria-label={`Get test version ${v.rev}`} onClick={() => void install(d.ident, v.rev, `Test version ${v.rev} added to Transfers`)}>Get</button> : v.rev !== d.latestRev && v.rev !== installed && <button type="button" className="btn btn-s" aria-label={`Get older version ${v.rev}`} onClick={() => void install(d.ident, v.rev, installed && compareRev(installed, v.rev) > 0 ? `${v.rev} added to Transfers. To play it, choose it under Version in the Garage.` : `Version ${v.rev} added to Transfers`)}>Get</button>)}
            badges={<>
              <li className="pill pill-ok" title="Scanned for viruses and approved by a moderator">✓ Checked</li>
              {code && <li className="pill pill-warn" title="It runs with your game, so it can do more than textures or sounds">Contains a program</li>}
              {build && d.builds.length > 0 && <li className={other ? "pill pill-warn" : "pill pill-ok"}>{other ? "Not for your game build" : "Fits your game"}</li>}
              {size !== undefined && <li className="pill">{formatBytes(size)}</li>}
            </>}
            initialTab={params.get("tab") === "bugs" ? "bugs" : params.get("tab") === "comments" ? "comments" : "about"}
            aboutExtra={<>
              <p className="mv-safe small"><strong>Checked before release.</strong> Scanned for viruses and approved by a moderator.{code ? " It contains a program that runs with your game, so it can do more than textures or sounds." : ""}{(d as ModDetail & { closedSource?: boolean }).closedSource ? <strong className="status-warn"> Its source code is not published, so nobody outside its creator can read what it does.</strong> : ""}</p>
              <WhatItDoes licence={d.licence} permissions={d.permissions} features={d.features} source={d.source} />
            </>}
            community={(tab, tell) => <Feedback ident={d.ident} part={tab} onInfo={tell} rev={installed} versions={d.versions.map((v) => v.rev)} />} />
          {other && state === "available" && <p className="note note-info small" role="note">This mod is made for game build {d.builds.join(", ")}, and your copy is {build}. It can be installed once its author adds your build.</p>}
          <div className="mv-action">
            <span className="muted small mono">{installed ? `You have ${installed} · newest ${d.latestRev}` : d.latestRev}{size !== undefined ? ` · ${formatBytes(size)}` : ""} · {compact(d.installs)} installs</span>
            <span className="mv-actions">
            <FollowMod ident={d.ident} owner={d.owner} />
            <button type="button" className="btn btn-ghost" onClick={() => void act(async () => { await navigator.clipboard.writeText(`${SITE}/mods/${d.ident}`); return true; }, "Link copied")}>Copy link</button>
            {state === "installed" ? <>
              {off && <><span className="muted small">Installed · off</span><button type="button" className="btn btn-primary" onClick={() => void setEnabled(d.ident, true)}>Turn on</button></>}
              <button type="button" className={newer.to || off ? "btn" : "btn btn-primary"} onClick={() => { select(d.ident); navigate("/garage"); }}>{arrived > 0 && <span className="copied-mark" aria-hidden="true">✓ </span>}Open in Garage</button>
              {newer.to && <button type="button" className="btn btn-primary" disabled={newer.queued} onClick={newer.update}>{newer.label}</button>}
            </> : <button type="button" className="btn btn-primary" disabled={state !== "available" || other} title={other ? OTHER_BUILD : undefined} onClick={() => void install(d.ident)}>
              <InstallText ident={ident} state={state}>{state === "queued" ? "Queued in Transfers" : other ? "Other build" : "Get"}</InstallText>
            </button>}
            </span>
          </div>
        </div>
      )}
    </Modal>
  );
}

export function Discover() {
  const grid = useRef<HTMLDivElement>(null);
  useFlip(grid, true);
  const backend = useBackend();
  const build = useApp((s) => s.game?.installs.find((i) => i.id === s.game?.activeId)?.build ?? null);
  const online = useApp((s) => s.online);
  const act = useApp((s) => s.act);
  const [q, setQ] = useState("");
  const [topic, setTopic] = useState<string | null>(null);
  const [fits, setFits] = useState(false);
  const [code, setCode] = useState(false);
  const [hideInstalled, setHide] = useState(() => localStorage.getItem(HIDE_KEY) === "1");
  const setHideInstalled = (on: boolean) => { setHide(on); localStorage.setItem(HIDE_KEY, on ? "1" : "0"); };
  const installed = useApp((s) => s.mods);
  const [sort, setSort] = useState<Sort>("trending");
  const [debounced, setDebounced] = useState("");
  const [data, setData] = useState<{ result: SearchResult; sections: DiscoverData["sections"] } | null>(null);
  /** The last page shown, and whether the server has nothing after it. */
  const [page, setPage] = useState<{ n: number; end: boolean }>({ n: 1, end: false });
  const [loading, setLoading] = useState(false);
  const query = useRef("");
  const [error, setError] = useState<string | null>(null);
  const [params, setParams] = useSearchParams();
  const [open, setOpen] = useState<string | null>(params.get("mod"));
  const linked = params.get("mod");
  useEffect(() => { if (linked) setOpen(linked); }, [linked]);
  // the address lets go of the mod too, or following the same link again would change nothing
  const close = () => { setOpen(null); if (linked) setParams((p) => { p.delete("mod"); p.delete("tab"); return p; }, { replace: true }); };
  const [retry, setRetry] = useState(0);
  const navigate = useNavigate();
  const shared = typedBundleCode(q);

  useEffect(() => { const t = setTimeout(() => setDebounced(q), 150); return () => clearTimeout(t); }, [q]);
  /** One page of what is asked for. Code is two types of mod, and the server filters by one type at a time. */
  const find = async (n: number): Promise<SearchResult> => {
    const ask = { q: debounced || undefined, topic: topic ?? undefined, build: fits && build ? build : undefined, sort, page: n };
    if (!code) return backend.catalog.search(ask);
    const found = await Promise.all((["plugin", "hook"] as const).map((c) => backend.catalog.search({ ...ask, class: c })));
    const topics = new Map<string, number>();
    for (const f of found.flatMap((r) => r.facets.topic)) topics.set(f.value, (topics.get(f.value) ?? 0) + f.count);
    return { items: inTurn(found.map((r) => r.items)), total: found.reduce((t, r) => t + r.total, 0), facets: { class: found[0]!.facets.class, topic: [...topics].map(([value, count]) => ({ value, count })) } };
  };
  const key = JSON.stringify([debounced, topic, fits && build, code, sort, retry, online]);
  useEffect(() => {
    let alive = true;
    query.current = key;
    Promise.all([find(1), backend.catalog.discover()])
      .then(([result, d]) => { if (alive) { setData({ result, sections: d.sections }); setPage({ n: 1, end: false }); setError(null); } })
      .catch((e: Error) => { if (alive) setError(e.message); });
    return () => { alive = false; };
  }, [backend, key]); // eslint-disable-line react-hooks/exhaustive-deps
  const more = async () => {
    setLoading(true);
    const next = await act(() => find(page.n + 1));
    setLoading(false);
    if (!next || query.current !== key) return; // something else was asked for in the meantime
    setPage({ n: page.n + 1, end: next.items.length === 0 });
    setData((d) => d && { ...d, result: { ...d.result, total: next.total, items: [...d.result.items, ...next.items.filter((m) => !d.result.items.some((x) => x.ident === m.ident))] } });
  };

  const browsing = !debounced && !topic && !fits && !code && !hideInstalled;
  const items = data?.result.items ?? [];
  const total = data?.result.total ?? 0;
  const top = browsing && data ? shelve(data.sections, total) : null;
  const rest = (top ? items.filter((m) => !top.shown.has(m.ident)) : items).filter((m) => !hideInstalled || !installed.some((x) => x.ident === m.ident));
  const restTitle = !browsing ? "Matches" : top?.shown.size ? "More mods" : "All mods";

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
          <label className="check"><input type="checkbox" checked={hideInstalled} onChange={(e) => setHideInstalled(e.target.checked)} /> Hide installed</label>
        </fieldset>
      </aside>
      <section className="discover-main" aria-label="Results">
        <div className="row-between">
          <h1>Discover</h1>
          <button type="button" className="btn btn-ghost" onClick={() => navigate("/bundles")}>Browse bundles</button>
          <label className="small muted">Sort{" "}
            <select value={sort} onChange={(e) => setSort(e.target.value as Sort)}>
              <option value="trending">Trending</option><option value="new">New</option><option value="updated">Updated</option><option value="rating">Rating</option>
            </select>
          </label>
        </div>
        {error && (
          <div role="alert" className="note note-warn">{error} <button type="button" className="btn btn-s" onClick={() => setRetry((n) => n + 1)}>Try again</button></div>
        )}
        {shared && <p className="note">Is <span className="mono">{shared}</span> a bundle code somebody gave you? <button type="button" className="btn btn-s" onClick={() => navigate(`/bundle/${shared}`)}>Open the bundle</button></p>}
        {!data && !error && <div className="grid" aria-busy="true" aria-label="Loading mods">{Array.from({ length: 6 }, (_, i) => <div key={i} className="card skeleton" />)}</div>}
        {!error && top?.spot && <Spotlight mod={top.spot} onOpen={() => setOpen(top.spot!.ident)} />}
        {!error && top?.shelves.map((s) => (
          <section key={s.id} aria-labelledby={`sec-${s.id}`}>
            <div className="sec-head"><h2 id={`sec-${s.id}`}>{s.title}</h2><span className="muted small">{s.items.length} mods</span></div>
            <div className="rail">{s.items.map((m) => <Card key={m.ident} mod={m} build={build} onOpen={() => setOpen(m.ident)} />)}</div>
          </section>
        ))}
        {data && !error && (items.length ? (
          <section aria-label={browsing ? restTitle : "Matching mods"}>
            <div className="sec-head"><h2>{restTitle}</h2><span className="muted small" role="status">{total} {total === 1 ? "mod" : "mods"}{restTitle === "More mods" || hideInstalled ? " in all" : ""}</span></div>
            {hideInstalled && rest.length === 0 && <p className="muted small">All of these are installed already.</p>}
            <div ref={grid} className="grid">{rest.map((m) => <Card key={m.ident} mod={m} build={build} onOpen={() => setOpen(m.ident)} />)}</div>
            {!page.end && items.length < total && <p className="more-row"><button type="button" className="btn" disabled={loading} onClick={() => void more()}>{loading ? "Loading" : "Show more"}</button> <span className="muted small">{items.length} of {total} {hideInstalled ? "loaded, installed ones hidden" : "shown"}</span></p>}
          </section>
        ) : !browsing && !shared && <Empty title="Nothing matches">Try fewer filters or another spelling. <button type="button" className="btn btn-s" onClick={() => { setQ(""); setDebounced(""); setTopic(null); setFits(false); setCode(false); setHideInstalled(false); }}>Clear filters</button></Empty>)}
      </section>
      {open && <Detail key={open} ident={open} onClose={close} />}
    </div>
  );
}
