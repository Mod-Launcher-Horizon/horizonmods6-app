import type { ModSummary } from "@horizon/contracts";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { formatBytes } from "../lib/status";
import { Carousel } from "./Gallery";
import { Tabs } from "./Tabs";
import { Compare, comparisons, unpaired } from "./Compare";
import { Markdown } from "./Markdown";
import { ExternalNeeds } from "./ExternalNeeds";
import type { ExternalNeed } from "../lib/externalNeeds";
import { useApp, useBackend } from "../state/store";
import { Cover } from "./ui";

/** "1 install", "2 installs", "1.2K installs". */
export const counted = (n: number, one: string) => `${compact(n)} ${n === 1 ? one : `${one}s`}`;

/** "950", "1.2K", "12K", "3.4M": the next unit as soon as rounding reaches it. */
export const compact = (n: number) => new Intl.NumberFormat("en", { notation: "compact" }).format(n);

/** What a mod looks like to players. Discover and the Workshop preview both draw it, so a creator sees the real thing. */
export type ModLook = {
  ident: string;
  title: string;
  blurb: string;
  class: string;
  nsfw: boolean;
  owner: string;
  coauthors?: string[];
  rev: string;
  builds: string[];
  topics: string[];
  licence?: string;
  description?: string;
  needs?: { ident: string; range: string }[];
  externalNeeds?: ExternalNeed[];
  installs?: number;
  rating?: number | null;
  /** First approved screenshot (an address or a data URL); the tile shows it instead of the generated art. */
  cover?: string | null;
  versions?: { rev: string; channel: string; size: number; changelog: string; publishedAt?: string }[];
  /** Where the files go, shown as a list under "What it installs". */
  installsTo?: string[];
};

export const modLook = (m: ModSummary): ModLook => ({ ident: m.ident, title: m.title, blurb: m.blurb, class: m.class, nsfw: m.nsfw, owner: m.owner, rev: m.latestRev, builds: m.builds, topics: m.topics, installs: m.installs, rating: m.rating, cover: m.cover });

/** The picture on a tile: the mod's first screenshot when it has one that loads, else the generated art. */
function TileArt({ ident, cover }: { ident: string; cover?: string | null }) {
  const [failed, setFailed] = useState<string | null>(null);
  if (cover && failed !== cover) return <img className="cover cover-card cover-img" src={cover} alt="" loading="lazy" decoding="async" onError={() => setFailed(cover)} />;
  return <Cover ident={ident} />;
}

/** The tile in Discover. `open` makes the artwork a button; `foot` is the right-hand end of the bottom line. */
export function ModTile({ mod, open, flag, foot, flip }: { mod: ModLook; open?: () => void; flag?: string; foot: ReactNode; flip?: string }) {
  const art = (
    <>
      <TileArt ident={mod.ident} cover={mod.cover} />
      <span className="card-class">{mod.class}</span>
      {mod.nsfw && <span className="card-adult" title="For people aged 18 and over">18+</span>}
      {flag && <span className="card-flag">{flag}</span>}
    </>
  );
  return (
    <article className="card" data-flip={flip}>
      {open ? <button type="button" className="card-open" onClick={open} aria-label={`Open ${mod.title}`}>{art}</button> : <div className="card-open">{art}</div>}
      <div className="card-body">
        <div className="row-between"><strong className="card-title" title={mod.title}>{mod.title || "Untitled mod"}</strong>{mod.rating ? <span className="stars" title={`${mod.rating.toFixed(1)} out of 5`}>★ {mod.rating.toFixed(1)}</span> : <span className="muted small">New</span>}</div>
        {mod.owner && <span className="muted small card-owner" title={mod.owner}>by {mod.owner}</span>}
        <p className="card-blurb">{mod.blurb}</p>
        <div className="row-between card-foot">
          <span className="muted small">{mod.installs === undefined ? "" : counted(mod.installs, "install")}</span>
          {foot}
        </div>
      </div>
    </article>
  );
}

/** The day something was published, or nothing when it is not known. */
export function day(iso: string | undefined): string {
  const t = iso ? Date.parse(iso) : NaN;
  return Number.isNaN(t) ? "" : new Date(t).toLocaleDateString("en-US", { year: "numeric", month: "short", day: "numeric" });
}

/** A needed mod by its name; the address stays in the tooltip. */
function NeedName({ ident }: { ident: string }) {
  const backend = useBackend();
  const installed = useApp((s) => s.mods.find((m) => m.ident === ident)?.title);
  const [title, setTitle] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setTitle(null);
    if (!installed) backend.catalog.detail(ident).then((d) => { if (live) setTitle(d.title); }, () => undefined);
    return () => { live = false; };
  }, [backend, ident, installed]);
  return <span title={ident}>{installed ?? title ?? ident}</span>;
}

/** How many versions a mod page lists before "Show all": the text and the comments come after them. */
const NEWEST = 5;

export type PageTab = "about" | "versions" | "comments" | "bugs";
/** What the comments know: how many there are (null until the server said), and whether it takes bug reports. */
export type TalkInfo = { comments: number | null; openBugs: number | null; bugs: boolean };

/** The mod page: pictures, who made it, the facts players check before installing, then the text. */
export function ModView({ mod, sources, emptyAbout, children, versionAction, community, aboutExtra, badges, initialTab = "about" }: { mod: ModLook; sources: string[]; emptyAbout?: string; children?: ReactNode; /** What can be done with one version, beside its size. */ versionAction?: (v: { rev: string; channel: string }) => ReactNode; /** Rating and comments. With it the page is split into tabs. */ community?: (tab: PageTab, tell: (info: TalkInfo) => void) => ReactNode; /** Shown under the About tab. */ aboutExtra?: ReactNode; /** Short answers under the title, as list items. */ badges?: ReactNode; initialTab?: PageTab }) {
  const backend = useBackend();
  const navigate = useNavigate();
  const about = (mod.description ?? "").trim();
  const [everyVersion, setEveryVersion] = useState(false);
  const versions = mod.versions ?? [];
  const [picked, setTab] = useState<PageTab>(initialTab);
  const [talk, setTalk] = useState<TalkInfo | null>(null);
  const tab = picked === "bugs" && talk && !talk.bugs ? "comments" : picked;
  const top = useRef<HTMLDivElement>(null);
  const id = useId();
  // opened from a notice about a bug: take the person there, not to the pictures
  useEffect(() => {
    setTab(initialTab);
    if (initialTab === "about") return;
    top.current?.scrollIntoView?.({ block: "start" });
    top.current?.querySelector<HTMLElement>(`[id$="-tab-${initialTab}"]`)?.focus({ preventScroll: true });
  }, [initialTab]);
  const counted = (name: string, n: number | null | undefined) => (n == null ? name : `${name} (${n})`);
  const facts: [string, ReactNode][] = [
    ["Version", <span className="mono">{mod.rev || "not set"}</span>],
    ["Game builds", mod.builds.length ? <span className="mono">{mod.builds.join(", ")}</span> : "not set"],
    ["Type", mod.class],
  ];
  const updated = day(versions.find((v) => v.rev === mod.rev)?.publishedAt);
  if (updated) facts.splice(1, 0, ["Updated", updated]);
  if (mod.licence !== undefined) facts.splice(2, 0, ["Licence", mod.licence || "not set"]);
  if (mod.installs !== undefined) facts.push(["Installs", compact(mod.installs)]);
  if (mod.rating != null && !community) facts.push(["Rating", `★ ${mod.rating.toFixed(1)}`]);
  return (
    <div className="mv">
      {/* the pictures belong to About: the other tabs start at what they list, without scrolling past them */}
      <div className="mv-shots" hidden={!!community && tab !== "about"}>{sources.length > 0 ? <Carousel sources={unpaired(sources)} label="Screenshots" /> : <Cover ident={mod.ident} size="panel" />}</div>
      <header className="mv-head">
        <h3>{mod.title || "Untitled mod"}{mod.nsfw && <span className="pill adult-pill">18+</span>}</h3>
        <span className="muted small">by <button type="button" className="linkish" title="See this creator's profile" onClick={() => navigate(`/creator/${mod.owner}`)}>{mod.owner}</button>{!!mod.coauthors?.length && <> with {mod.coauthors.map((h, i, all) => <span key={h}>{i > 0 && (i === all.length - 1 ? " and " : ", ")}<button type="button" className="linkish" onClick={() => navigate(`/creator/${h}`)}>{h}</button></span>)}</>}</span>
        {badges && <ul className="mv-badges" aria-label="At a glance">{badges}</ul>}
        {mod.blurb && <p className="mv-lead">{mod.blurb}</p>}
      </header>
      {community && <div ref={top}><Tabs<PageTab> id={id} panel={() => `${id}-panel`} label="Parts of the mod page" value={tab} onChange={setTab} tabs={[["about", "About"], ["versions", counted("Versions", versions.length || null)], ["comments", counted("Comments", talk?.comments)], ...((talk ? talk.bugs : picked === "bugs") ? [["bugs", talk?.openBugs ? `Bug reports (${talk.openBugs} open)` : "Bug reports"] as const] : [])]} /></div>}
      <div className={community ? "mv-panel" : "mv-plain"} id={community ? `${id}-panel` : undefined} role={community ? "tabpanel" : undefined} aria-labelledby={community ? `${id}-tab-${tab}` : undefined}>
      <div className={community && tab !== "about" ? "mv-cols one" : "mv-cols"} hidden={!!community && (tab === "comments" || tab === "bugs")}>
      <div className="mv-aside" hidden={!!community && tab !== "about"}>
      <dl className="mv-facts">{facts.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
      {children}
      {mod.topics.length > 0 && <div className="ws-chips">{mod.topics.map((t) => <span key={t} className="pill">{t}</span>)}</div>}
      {((mod.needs?.length ?? 0) > 0 || (mod.externalNeeds?.length ?? 0) > 0) && <section><h4>Requires</h4>
        {(mod.needs?.length ?? 0) > 0 && <ul className="mv-list">{mod.needs!.map((n) => <li key={n.ident}><NeedName ident={n.ident} /> <span className="muted mono">{n.range}</span></li>)}</ul>}
        {(mod.externalNeeds?.length ?? 0) > 0 && <><p className="small">Not part of HorizonMods and not checked by it. You get these yourself.</p><ExternalNeeds needs={mod.externalNeeds!} /></>}
      </section>}
      {mod.installsTo && mod.installsTo.length > 0 && (
        <details className="mv-more"><summary>What it installs ({mod.installsTo.length})</summary>
          <ul className="mv-list mono">{mod.installsTo.slice(0, 8).map((p) => <li key={p}>{p}</li>)}{mod.installsTo.length > 8 && <li className="muted">and {mod.installsTo.length - 8} more</li>}</ul>
        </details>
      )}
      </div>
      <div className="mv-main">
      {(!community || tab === "about") && <>
      {comparisons(sources).map((pair, i, all) => <Compare key={pair.before} {...pair} label={all.length > 1 ? `Before and after ${i + 1}` : "Before and after"} />)}
      {about ? <section><h4>About</h4><Markdown text={about} top={5} /></section> : emptyAbout && <section><h4>About</h4><p className="muted small">{emptyAbout}</p></section>}
      </>}
      {versions.length > 0 && (!community || tab === "versions") && (
        <section><h4>Versions</h4>
          <ol className="mv-versions">{(everyVersion ? versions : versions.slice(0, NEWEST)).map((v) => (
            <li key={v.rev}><div className="row-between"><span className="mv-vname"><strong className="mono">{v.rev}</strong>{v.rev === mod.rev && <span className="pill">latest</span>}</span><span className="muted small">{day(v.publishedAt) && `${day(v.publishedAt)} · `}{v.channel} · {formatBytes(v.size)} {versionAction?.(v)}</span></div>{v.changelog && <div className="small"><Markdown text={v.changelog} top={5} /></div>}</li>
          ))}</ol>
          {!everyVersion && versions.length > NEWEST && <button type="button" className="btn btn-s" onClick={() => setEveryVersion(true)}>Show all {versions.length} versions</button>}
        </section>
      )}
      </div>
      </div>
      {(!community || tab === "about") && aboutExtra}
      {community?.(tab, setTalk)}
      </div>
    </div>
  );
}

/** A person's mods as the same tiles Discover shows: picture, blurb, installs and rating, not just a name. */
export function ProfileMods({ mods, open }: { mods: ModSummary[]; open(ident: string): void }) {
  return (
    <ul className="profile-mods">
      {mods.map((m) => <li key={m.ident}><ModTile mod={modLook(m)} open={() => open(m.ident)} foot={<span className="muted small mono">v{m.latestRev}</span>} /></li>)}
    </ul>
  );
}
