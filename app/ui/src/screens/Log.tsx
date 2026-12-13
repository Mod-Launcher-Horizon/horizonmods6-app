import { useCallback, useEffect, useState } from "react";
import { Icon, type IconName } from "../components/icons";
import { Empty, Segmented } from "../components/ui";
import type { LogEntry } from "../ipc/contract";
import { dayLabel } from "../lib/time";
import { useBackend } from "../state/store";

type Tone = "good" | "bad" | "plain";
/** How each recorded action reads in the timeline. */
const WHAT: Record<string, { verb: string; icon: IconName; tone: Tone }> = {
  "application.approve": { verb: "approved the application of", icon: "user-plus", tone: "good" },
  "application.reject": { verb: "rejected the application of", icon: "user-minus", tone: "bad" },
  "version.approve": { verb: "published", icon: "package", tone: "good" },
  "version.reject": { verb: "rejected", icon: "package", tone: "bad" },
  "version.yank": { verb: "pulled", icon: "package", tone: "bad" },
  "role.creator": { verb: "made creator:", icon: "key", tone: "plain" },
  "role.modder": { verb: "made modder:", icon: "shield", tone: "plain" },
  "role.admin": { verb: "made admin:", icon: "shield", tone: "plain" },
  "role.remove": { verb: "removed the role of", icon: "user-minus", tone: "bad" },
  "user.suspend": { verb: "suspended", icon: "ban", tone: "bad" },
  "user.unsuspend": { verb: "lifted the suspension of", icon: "check", tone: "good" },
  "mod.adult": { verb: "marked as 18+", icon: "lock", tone: "plain" },
  "mod.general": { verb: "removed the 18+ mark from", icon: "lock", tone: "plain" },
  "user.birth": { verb: "corrected the date of birth of", icon: "user-plus", tone: "plain" },
  "comment.delete": { verb: "deleted", icon: "message", tone: "bad" },
  "report.handled": { verb: "marked as handled the report on", icon: "flag", tone: "good" },
  "report.dismiss": { verb: "dismissed the report on", icon: "flag", tone: "plain" },
};
const KINDS = [["", "Everything"], ["application", "Applications"], ["version", "Versions"], ["role", "Roles"], ["user", "Accounts"],
  ["mod", "18+ marks"], ["report", "Reports"], ["comment", "Comments"]] as const;
const PAGE = 100; // the server's page size

/** What staff did, newest first. Only admins and the owner can open it; the server refuses everyone else. */
export function Log() {
  const backend = useBackend();
  const [items, setItems] = useState<LogEntry[] | null>(null);
  const [more, setMore] = useState(false);
  const [denied, setDenied] = useState(false);
  const [actor, setActor] = useState("");
  const [kind, setKind] = useState("");
  const load = useCallback(
    (who: string, what: string) => backend.staff.log(who.trim(), what, "").then((r) => { setItems(r); setMore(r.length >= PAGE); }, () => setDenied(true)),
    [backend],
  );
  useEffect(() => { void load(actor, kind); }, [kind]); // the name applies on submit; actor is read at that moment
  const older = () => {
    const last = items?.[items.length - 1];
    if (last) void backend.staff.log(actor.trim(), kind, last.at).then((r) => { setItems([...(items ?? []), ...r]); setMore(r.length >= PAGE); });
  };

  if (denied) return <div className="page"><h1>Log</h1><Empty title="Admins only">Only admins and the owner can read the log.</Empty></div>;
  const days = (items ?? []).reduce<{ day: string; rows: LogEntry[] }[]>((acc, e) => {
    const day = dayLabel(e.at);
    const last = acc[acc.length - 1];
    if (last?.day === day) last.rows.push(e);
    else acc.push({ day, rows: [e] });
    return acc;
  }, []);
  return (
    <div className="page staff log">
      <header className="staff-top">
        <div>
          <h1>Log</h1>
          <p className="muted small">Every action by staff, newest first. Entries cannot be edited or deleted.</p>
        </div>
        <form className="toolbar" onSubmit={(e) => { e.preventDefault(); void load(actor, kind); }}>
          <label className="tm-find"><Icon name="search" size={14} /><input className="input" aria-label="Person" placeholder="Filter by person" value={actor} onChange={(e) => setActor(e.target.value)} /></label>
        </form>
      </header>
      <Segmented<string> label="Kind" value={kind} options={KINDS.map(([id, label]) => ({ id, label }))} onChange={setKind} />

      {items === null && <p className="muted" role="status">Loading</p>}
      {items?.length === 0 && <Empty title="Nothing logged">{kind || actor ? "No entries match this filter." : "Actions by staff show up here."}</Empty>}
      {days.map((d) => (
        <section key={d.day} aria-label={d.day} className="lg-day">
          <h2 className="qi-group">{d.day}</h2>
          <ul className="lg-rows">
            {d.rows.map((e) => {
              const w = WHAT[e.action] ?? { verb: e.action, icon: "shield" as IconName, tone: "plain" as Tone };
              return (
                <li key={e.id} className="lg-row">
                  <span className={`lg-icon lg-${w.tone}`}><Icon name={w.icon} /></span>
                  <div className="lg-text">
                    <p><strong>{e.actor}</strong> <span className="pill">{e.level}</span> {w.verb} <strong className="mono">{e.target}</strong></p>
                    {e.reason && <p className="lg-reason muted small">Reason: {e.reason}</p>}
                  </div>
                  <time className="muted small" dateTime={e.at} title={new Date(e.at).toLocaleString()}>{new Date(e.at).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })}</time>
                </li>
              );
            })}
          </ul>
        </section>
      ))}
      {more && <button type="button" className="btn btn-s" onClick={older}>Show older</button>}
    </div>
  );
}
