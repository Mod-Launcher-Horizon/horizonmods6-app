import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { Link, useNavigate } from "react-router";
import type { Backend, Notes, Notice } from "../ipc/contract";
import { useSeen } from "../lib/motion";
import { noticeTarget } from "../lib/notices";
import { ago } from "../lib/time";
import { useApp, useBackend } from "../state/store";
import { useAgain } from "../lib/again";

const VISIT_KEY = "hz.visit";
const visits = new WeakMap<Backend, string | null>();
/** When the person was last here: read once per run of the app, so going back to Home does not empty the panel. */
function lastVisit(backend: Backend): string | null {
  if (!visits.has(backend)) {
    visits.set(backend, globalThis.localStorage?.getItem(VISIT_KEY) ?? null);
    globalThis.localStorage?.setItem(VISIT_KEY, new Date().toISOString());
  }
  return visits.get(backend)!;
}

/** The rows arrive one after another the first time they are seen in a run, not on every return to Home. */
const arrived = new WeakSet<Backend>();
const SHOWN = 3;

function Group({ title, from, rows }: { title: string; from: number; rows: { key: string; text: ReactNode; meta: string; action: string; run(): void }[] }) {
  if (rows.length === 0) return null;
  return (
    <section className="since-group" aria-label={title}>
      <h3>{title} <span className="since-count">{rows.length}</span></h3>
      <ul>
        {rows.slice(0, SHOWN).map((r, i) => (
          <li key={r.key} style={{ "--n": from + i } as CSSProperties}><span className="grow">{r.text}<span className="muted small"> {r.meta}</span></span><button type="button" className="btn btn-s" onClick={r.run}>{r.action}</button></li>
        ))}
      </ul>
      {rows.length > SHOWN && <p className="muted small">and {rows.length - SHOWN} more.</p>}
    </section>
  );
}

/** What happened while the person was away: updates for their mods, what was written to them, and releases from those they follow. */
export function SinceLastVisit() {
  const backend = useBackend();
  const navigate = useNavigate();
  const member = useApp((s) => s.account.kind === "member");
  const mods = useApp((s) => s.mods);
  const updatable = useApp((s) => s.updatable);
  const [since] = useState(() => lastVisit(backend));
  /** undefined while asking, null when the server could not be asked. */
  const [notes, setNotes] = useState<Notes | null | undefined>(undefined);
  useEffect(() => {
    setNotes(undefined);
    if (!member) return;
    let live = true;
    void backend.catalog.notes().then((r) => live && setNotes(r), () => live && setNotes(null));
    return () => { live = false; };
  }, [member, backend]);
  useAgain(() => { if (member) void backend.catalog.notes().then(setNotes, () => undefined); });

  const fresh = <T extends { read: boolean; createdAt: string }>(list: T[]) => list.filter((n) => !n.read || (since !== null && n.createdAt > since)).sort((a, b) => b.createdAt.localeCompare(a.createdAt));
  const seen = (id: string) => {
    setNotes((r) => r && { ...r, items: r.items.map((n) => (n.id === id ? { ...n, read: true } : n)), notices: r.notices?.map((n) => (n.id === id ? { ...n, read: true } : n)) });
    void backend.catalog.notesRead([id]).catch(() => undefined);
  };
  const message = (n: Notice) => ({ key: n.id, text: <b>{n.title}</b>, meta: ago(n.createdAt), action: noticeTarget(n) ? "Open" : "Got it", run: () => { seen(n.id); const to = noticeTarget(n); if (to) navigate(to); } });

  const updates = updatable.flatMap((u) => {
    const m = mods.find((x) => x.ident === u.ident);
    return m && m.rev !== u.to ? [{ key: u.ident, text: <b>{m.title}</b>, meta: `${m.rev} → ${u.to}`, action: "Review", run: () => navigate("/updates") }] : [];
  });
  const notices = fresh(notes?.notices ?? []);
  const replies = notices.filter((n) => n.kind === "reply" || n.kind === "mention" || n.kind === "comment" || n.kind === "like" || n.kind === "bug").map(message);
  const team = notices.filter((n) => !replies.some((r) => r.key === n.id)).map(message);
  const releases = fresh(notes?.items ?? []).map((n) => ({
    key: n.id, text: <><b>{n.creator}</b> {n.kind === "new" ? "published" : "released an update to"} <b>{n.title}</b></>, meta: ago(n.createdAt), action: "View",
    run: () => { seen(n.id); navigate(`/discover?mod=${n.ident}`); },
  }));
  const nothing = updates.length + replies.length + team.length + releases.length === 0;
  const [first] = useState(() => !arrived.has(backend));
  const ready = !member || notes !== undefined;
  // the cascade waits until the card is on screen
  const box = useRef<HTMLElement>(null);
  const onScreen = useSeen(box);
  useEffect(() => { if (ready && !nothing && onScreen) arrived.add(backend); }, [ready, nothing, onScreen, backend]);
  // where each group starts in the one cascade
  const at = (...before: unknown[][]) => before.reduce((n, g) => n + Math.min(g.length, SHOWN), 0);

  return (
    <section ref={box} data-unseen={onScreen || !first ? undefined : ""} className={`home-card since${first ? " since-arrive" : ""}`} aria-label="Since your last visit">
      <div className="row-between"><strong className="display">Since your last visit</strong>{since && <span className="muted small">{ago(since)}</span>}</div>
      <Group title="Updates for your mods" from={0} rows={updates} />
      <Group title="Replies to you" from={at(updates)} rows={replies} />
      <Group title="From the team" from={at(updates, replies)} rows={team} />
      <Group title="New from creators you follow" from={at(updates, replies, team)} rows={releases} />
      {member && notes === null && <p className="muted small" role="status">Could not check for replies and new releases.</p>}
      {member && notes && nothing && <p className="muted small">Nothing new. Follow a creator or a mod in <Link className="band-link" to="/discover">Discover</Link> and their releases show up here.</p>}
      {!member && <p className="muted small"><Link className="band-link" to="/sign-in">Sign in</Link> to see replies and new releases from people you follow.</p>}
    </section>
  );
}
