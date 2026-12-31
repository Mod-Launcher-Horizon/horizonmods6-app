import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import type { ModStats } from "../ipc/contract";
import { useCountUp, useSeen } from "../lib/motion";
import { CopyButton } from "./CopyButton";
import { useBackend } from "../state/store";

/** Another mod of the same creator, to compare with: all-time totals, which the Workshop list already has. */
export type OwnMod = { ident: string; title: string; downloads: number };

const num = new Intl.NumberFormat("en-GB");
/** The days are UTC, so they are written as UTC: a local clock would show some as the day before. */
const date = (day: string) => new Date(`${day.slice(0, 10)}T00:00:00Z`).toLocaleDateString("en-GB", { day: "numeric", month: "short", timeZone: "UTC" });
const plural = (n: number, one: string) => `${num.format(n)} ${one}${n === 1 ? "" : "s"}`;
const sum = (days: ModStats["days"]) => days.reduce((a, d) => a + d.count, 0);
/** How many rows a comparison shows before "Show all". */
const FEW = 6;

/** Every day that is kept, for a spreadsheet: the date, the downloads and what came out. */
export function csv(stats: ModStats): string {
  const out = new Map<string, string[]>();
  for (const v of [...stats.versions].reverse()) if (v.publishedAt) { const d = v.publishedAt.slice(0, 10); out.set(d, [...(out.get(d) ?? []), v.rev]); }
  // the last day is still running, and a spreadsheet must be able to tell
  return ["day,downloads,released,partial", ...stats.days.map((d, i) => `${d.day},${d.count},${(out.get(d.day) ?? []).join(" ")},${i === stats.days.length - 1 ? "yes" : ""}`)].join("\n");
}

/** The change from the period before, in words. A percentage only when there is enough to take one of. */
function changed(now: number, before: number, range: number): { arrow: string; text: string } {
  const diff = now - before;
  if (!diff) return { arrow: "", text: `Same as the ${range} days before` };
  const share = before >= 10 ? ` (${diff > 0 ? "+" : "−"}${Math.round((Math.abs(diff) / before) * 100)}%)` : "";
  return { arrow: diff > 0 ? "▲" : "▼", text: `${num.format(Math.abs(diff))} ${diff > 0 ? "more" : "fewer"} than the ${range} days before${share}` };
}

function Card({ label, value, count, note }: { label: string; value: string; count?: number; note: ReactNode }) {
  const counted = useCountUp(count ?? 0);
  return (
    <div className="cs-tile" role="group" aria-label={label}>
      <span className="muted small">{label}</span>
      <strong>{count === undefined || counted === count ? value : <><span className="sr-only">{value}</span><span aria-hidden="true">{num.format(counted)}</span></>}</strong>
      <span className="small">{note}</span>
    </div>
  );
}

/** A table whose numbers are also drawn as bars: the bar is decoration, the number is what is read. */
function Bars({ title, head, rows }: { title: string; head: string; rows: { key: string; name: string; value: number; note?: string; current?: boolean }[] }) {
  const [all, setAll] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const seen = useSeen(box);
  const top = Math.max(1, ...rows.map((r) => r.value));
  return (
    <div ref={box} className="cs-panelbox" data-unseen={seen ? undefined : ""}>
      <table className="cs-bars">
        <caption>{title}</caption>
        <thead className="sr-only"><tr><th scope="col">{head}</th><th scope="col">Share of the largest</th><th scope="col">Count</th></tr></thead>
        <tbody>{(all ? rows : rows.slice(0, FEW)).map((r, i) => (
          <tr key={r.key} aria-current={r.current || undefined}>
            <th scope="row" title={r.name}>{r.name}{r.note && <span className="muted small"> {r.note}</span>}</th>
            <td aria-hidden="true"><span className="cs-bar" style={{ width: `${(r.value / top) * 100}%`, "--n": Math.min(i, 8) } as CSSProperties} /></td>
            <td>{num.format(r.value)}</td>
          </tr>
        ))}</tbody>
      </table>
      {!all && rows.length > FEW && <button type="button" className="btn btn-s btn-ghost" onClick={() => setAll(true)}>Show all {rows.length}</button>}
    </div>
  );
}

/** `today`: the last of `days`, still running, so its bar is marked as partial. */
function Chart({ days, releases, summary, today }: { days: ModStats["days"]; releases: Map<string, string[]>; summary: string; today: string }) {
  const [at, setAt] = useState<number | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const seen = useSeen(box);
  const top = Math.max(...days.map((d) => d.count));
  const peak = days.findIndex((d) => d.count === top);
  const shown = at === null ? null : days[at];
  const released = days.filter((d) => releases.has(d.day));
  return (
    <div ref={box} className="cs-panelbox" data-unseen={seen ? undefined : ""}>
      <h4>Downloads per day</h4>
      {/* what is under the pointer; keyboard and screen readers have the table below */}
      <p className="muted small" aria-hidden="true">{shown ? `${date(shown.day)}${shown.day === today ? " (today so far)" : ""}: ${plural(shown.count, "download")}${releases.has(shown.day) ? `, ${releases.get(shown.day)!.join(" and ")} released` : ""}` : "Point at a bar to see its day."}</p>
      <div className="cs-chart" role="img" aria-label={`Downloads per day. ${summary}`} onPointerLeave={() => setAt(null)}>
        {days.map((d, i) => (
          <div key={d.day} className={`cs-col${releases.has(d.day) ? " cs-release" : ""}${d.day === today ? " cs-today" : ""}`} onPointerEnter={() => setAt(i)}>
            {top > 0 && i === peak && <span className="cs-peak" style={{ [i < days.length / 2 ? "left" : "right"]: 0 }}>{num.format(top)}</span>}
            {d.count > 0 && <span className="cs-bar" style={{ height: `${(d.count / top) * 100}%`, "--d": `${Math.round((i / days.length) * 300)}ms` } as CSSProperties} />}
          </div>
        ))}
      </div>
      <div className="cs-axis muted small" aria-hidden="true"><span>{date(days[0]!.day)}</span><span>{date(days[Math.floor(days.length / 2)]!.day)}</span><span>{date(days[days.length - 1]!.day)}</span></div>
      {days.some((d) => d.day === today && d.count > 0) && <p className="muted small">The faded bar at the end is today so far.</p>}
      {released.length > 0 && <p className="small ws-legend"><span className="cs-mark" aria-hidden="true" /> Releases: {released.map((d) => `${releases.get(d.day)!.join(" and ")} on ${date(d.day)}`).join(", ")}</p>}
      <details>
        <summary>Daily numbers as a table</summary>
        <p className="ws-hint">Days with no downloads and no release are left out. Days are counted in UTC.</p>
        <table className="cs-numbers">
          <thead><tr><th scope="col">Day</th><th scope="col">Downloads</th><th scope="col">Released</th></tr></thead>
          <tbody>{days.filter((d) => d.count > 0 || releases.has(d.day)).reverse().map((d) => <tr key={d.day}><th scope="row">{date(d.day)}{d.day === today && " (today so far)"}</th><td>{num.format(d.count)}</td><td>{releases.get(d.day)?.join(", ")}</td></tr>)}</tbody>
        </table>
      </details>
    </div>
  );
}

/** Totals for one mod, read when this is shown: its owner and accepted co-authors only, and never who. */
export function CreatorStats({ ident, others = [] }: { ident: string; others?: OwnMod[] }) {
  const backend = useBackend();
  const [stats, setStats] = useState<ModStats | null | "failed">(null);
  const [range, setRange] = useState<30 | 90>(30);
  const load = () => { setStats(null); backend.workshop.stats(ident).then(setStats, () => setStats("failed")); };
  useEffect(load, [backend, ident]); // eslint-disable-line react-hooks/exhaustive-deps
  if (stats === null) return <p className="muted small" role="status">Loading</p>;
  if (stats === "failed") return <p className="ws-help" role="alert">Could not load the statistics. <button type="button" className="btn btn-s btn-ghost" onClick={load}>Retry</button></p>;

  const { average, count, stars } = stats.rating;
  if (!stats.downloads && !stats.followers && !count && !sum(stats.days)) return (
    <div className="cs-empty">
      <strong>Nothing to count yet</strong>
      <p className="ws-help">Downloads, followers and ratings show up here once players have them to give. A release has to be approved first, and players need 15 minutes with the mod before they can rate it.</p>
    </div>
  );

  // comparisons take full days only: the last one is today, which is not over, and would make every period look like a drop. Today is
  // shown beside them, so a release of this morning is not "no downloads"
  const full = stats.days.slice(0, -1);
  const today = stats.days[stats.days.length - 1]!;
  const days = full.slice(-range);
  const before = full.slice(-2 * range, -range);
  const total = sum(days);
  const releases = new Map<string, string[]>();
  for (const v of [...stats.versions].reverse()) if (v.publishedAt) { const d = v.publishedAt.slice(0, 10); releases.set(d, [...(releases.get(d) ?? []), v.rev]); }
  // only against a period the mod was already out for in full: before that there was nothing to download
  const first = [...releases.keys()].sort()[0];
  const delta = first && before.length === range && first <= before[0]!.day ? changed(total, sum(before), range) : null;
  const top = days.reduce((a, d) => (d.count > a.count ? d : a), days[0]!);
  const soFar = today.count ? ` Today so far: ${plural(today.count, "download")}.` : "";
  const summary = (total ? `${plural(total, "download")} in the last ${range} days, at most ${num.format(top.count)} on ${date(top.day)}.` : `No downloads in the last ${range} ${today.count ? "full days" : "days"}.`) + soFar;

  // One plain sentence, and only when there is something to say: a clear move (not noise in small numbers), or a release in the period.
  const previous = sum(before);
  const latest = days.filter((d) => releases.has(d.day)).at(-1);
  const release = releases.has(today.day) ? `${releases.get(today.day)!.join(" and ")} came out today.` : latest ? `${releases.get(latest.day)!.join(" and ")} came out on ${date(latest.day)}.` : "";
  const moved = delta && total + previous >= 10 && Math.abs(total - previous) >= Math.max(3, previous * 0.2);
  const headline = [moved ? `Downloads are ${total > previous ? "up" : "down"}: ${num.format(total)} in the last ${range} days, ${num.format(previous)} in the ${range} before.` : "", release].filter(Boolean).join(" ") + soFar;

  const fresh = range === 30 ? stats.newFollowers.d30 : stats.newFollowers.d90;
  const recent = range === 30 ? stats.rating.recent.d30 : stats.rating.recent.d90;
  const mods = others.length > 1 ? others.map((m) => ({ key: m.ident, name: m.title, value: m.ident === ident ? stats.downloads : m.downloads, current: m.ident === ident, ...(m.ident === ident ? { note: "(this mod)" } : {}) })).sort((a, b) => b.value - a.value) : [];
  return (
    <div className="cs-stats">
      {headline.trim() && <p className="cs-headline">{headline.trim()}</p>}
      <div className="toolbar" role="group" aria-label="Period">
        {([30, 90] as const).map((n) => <button key={n} type="button" className={`btn btn-s${range === n ? "" : " btn-ghost"}`} aria-pressed={range === n} onClick={() => setRange(n)}>Last {n} days</button>)}
      </div>
      <CopyButton className="btn btn-s btn-ghost" copy={() => navigator.clipboard.writeText(csv(stats)).then(() => true, () => false)}>Copy daily numbers as CSV</CopyButton>
      <div className="cs-tiles">
        <Card label={`Downloads, last ${range} days`} value={num.format(total)} count={total} note={<>{delta ? <><span aria-hidden="true">{delta.arrow} </span>{delta.text}</> : "Nothing to compare with yet"}{today.count > 0 && <>. {num.format(today.count)} more today so far</>}</>} />
        <Card label="Downloads, all time" value={num.format(stats.downloads)} count={stats.downloads} note={plural(stats.versions.length, "released version")} />
        <Card label="Followers" value={num.format(stats.followers)} count={stats.followers} note={fresh ? `${num.format(fresh)} of them began in the last ${range} days` : `No new ones in the last ${range} days`} />
        <Card label="Rating" value={count ? `${average} of 5` : "None yet"} note={count ? `${plural(count, "rating")}, ${recent ? `${num.format(recent)} given or changed in the last ${range} days` : `none given or changed in the last ${range} days`}` : "Players rate after 15 minutes"} />
      </div>
      {total > 0 || latest || today.count > 0 || releases.has(today.day) ? <Chart days={[...days, today]} today={today.day} releases={releases} summary={summary} /> : <p className="ws-help">{summary}</p>}
      {stats.comments !== undefined && <p className="small">{plural(stats.recommends ?? 0, "recommendation")} · {plural(stats.comments, "comment")} · {plural(stats.openBugs ?? 0, "open bug report")}</p>}
      <div className="cs-compare">
        {stats.versions.length > 0 && <Bars title="Downloads per version, all time" head="Version" rows={stats.versions.map((v) => ({ key: v.rev, name: v.rev, value: v.downloads, ...(v.channel === "release" ? {} : { note: v.channel }) }))} />}
        {mods.length > 0 && <Bars title="Your mods, all time" head="Mod" rows={mods} />}
        {count > 0 && <Bars title="Ratings" head="Stars" rows={[5, 4, 3, 2, 1].map((s) => ({ key: String(s), name: plural(s, "star"), value: stars[s - 1] ?? 0 }))} />}
      </div>
      <p className="ws-hint">Periods are full days (UTC): today is shown apart and counted once it is over. A download counts once per person, version and day, so it is not the number of players. Daily numbers are kept for the mod as a whole, so versions have all-time totals only. Nobody can see who downloaded, followed or rated.</p>
    </div>
  );
}
