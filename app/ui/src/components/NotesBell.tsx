import { useCallback, useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router";
import type { Note, Notice } from "../ipc/contract";
import { useBackend } from "../state/store";

/** A team message about a mod starts with its identifier: the Workshop then opens on that mod. */
const workshopAt = (title: string) => { const ident = /^[\w-]+\/[\w-]+/.exec(title)?.[0]; return ident ? `/workshop?mod=${ident}` : "/workshop"; };

function ago(iso: string) {
  const m = Math.max(0, Math.round((Date.now() - Date.parse(iso)) / 60_000));
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  if (m < 1440) return `${Math.round(m / 60)} h ago`;
  return `${Math.round(m / 1440)} d ago`;
}

type Row = Note | Notice;
const isNotice = (n: Row): n is Notice => "body" in n;

/** Notices about something written under a mod: they open its comments, not the top of its page. */
const TALK = new Set(["comment", "reply", "mention", "like"]);

/** Releases from creators the person follows, and what the team tells them about their account and reports. Checked a few seconds after start, each time the menu opens, on
 * coming back to the window and every 10 minutes: that is also how an open launcher finds out that its session ended. */
export function NotesBell() {
  const backend = useBackend();
  const navigate = useNavigate();
  const [items, setItems] = useState<Row[]>([]);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const unread = items.filter((n) => !n.read).length;
  const asked = useRef(0);
  const load = useCallback(() => { asked.current = Date.now(); void backend.catalog.notes().then((r) => setItems([...(r.notices ?? []), ...r.items].sort((a, b) => b.createdAt.localeCompare(a.createdAt))), () => undefined); }, [backend]);
  useEffect(() => {
    const t = setTimeout(load, 5000);
    const every = setInterval(load, 10 * 60_000);
    const back = () => { if (Date.now() - asked.current > 60_000) load(); };
    window.addEventListener("focus", back);
    return () => { clearTimeout(t); clearInterval(every); window.removeEventListener("focus", back); };
  }, [load]);
  useEffect(() => {
    if (!open) return;
    load();
    const away = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") setOpen(false); };
    document.addEventListener("mousedown", away);
    document.addEventListener("keydown", esc);
    return () => { document.removeEventListener("mousedown", away); document.removeEventListener("keydown", esc); };
  }, [open, load]);
  const read = (ids?: string[]) => {
    setItems((l) => l.map((n) => (!ids || ids.includes(n.id) ? { ...n, read: true } : n)));
    void backend.catalog.notesRead(ids).catch(() => undefined);
  };
  return (
    <div className="notes" ref={box}>
      <button type="button" className="icon-btn notes-btn" aria-label={unread ? `Notifications, ${unread} unread` : "Notifications"} aria-expanded={open} title="Releases from creators and mods you follow, and messages from the team" onClick={() => setOpen((o) => !o)}>
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" aria-hidden="true"><path d="M6 9a6 6 0 1 1 12 0c0 6 2 7 2 7H4s2-1 2-7M10 20a2 2 0 0 0 4 0" /></svg>
        {unread > 0 && <span className="notes-count" aria-hidden="true">{unread > 9 ? "9+" : unread}</span>}
      </button>
      {open && (
        <div className="notes-menu" role="dialog" aria-label="Notifications">
          <div className="notes-head"><strong>Notifications</strong>{unread > 0 && <button type="button" className="btn btn-s btn-ghost" onClick={() => read()}>Mark all as read</button>}</div>
          {items.length === 0 ? (
            <p className="notes-empty muted">Nothing yet. Follow a creator or a mod and new releases show up here.</p>
          ) : (
            <ul className="notes-list">
              {items.map((n) => isNotice(n) ? (
                <li key={n.id} className={n.read ? "" : "unread"}>
                  <button type="button" onClick={() => { read([n.id]); if (n.kind === "team" || /^(release|description|changelog|application|gallery)_/.test(n.kind)) { setOpen(false); navigate(workshopAt(n.title) + (n.kind.startsWith("changelog_") ? "&tab=versions" : "")); } else if (n.ident) { setOpen(false); navigate(`/discover?mod=${n.ident}${n.kind === "bug" || n.bug ? "&tab=bugs" : TALK.has(n.kind) ? "&tab=comments" : ""}`); } }}>
                    <b>{n.title}</b>
                    {n.body && <span className="notes-body">{n.body}</span>}
                    <small className="muted">{ago(n.createdAt)}</small>
                  </button>
                </li>
              ) : (
                <li key={n.id} className={n.read ? "" : "unread"}>
                  <button type="button" onClick={() => { read([n.id]); setOpen(false); navigate(`/discover?mod=${n.ident}`); }}>
                    <span><b>{n.creator}</b> {n.kind === "new" ? "published" : "released an update to"} <b>{n.title}</b>{n.kind === "update" && <span className="mono"> {n.rev}</span>}</span>
                    <small className="muted">{ago(n.createdAt)}</small>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </div>
  );
}
