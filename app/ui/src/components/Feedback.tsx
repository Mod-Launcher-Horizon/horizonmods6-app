import { useSearchParams } from "react-router";
import { useEffect, useState, useRef } from "react";
import type { ModComment, RatingState, Recommendation, ReportReason } from "../ipc/contract";
import { ago } from "../lib/time";
import { useApp, useBackend } from "../state/store";
import type { PageTab, TalkInfo } from "./ModView";
import { Modal } from "./ui";

const REASONS: [ReportReason, string][] = [["spam", "Spam"], ["abuse", "Abuse or harassment"], ["nsfw", "Adult content"], ["malware", "Malware"], ["copyright", "Copyright"], ["other", "Something else"]];
const MAX = 500;

/** Characters that turn the reading direction around, which can make a file name look like another one. */
const TURNING = /[\u200e\u200f\u202a-\u202e\u2066-\u2069]/g;

/** A comment as people read it: no long runs of blank lines, and a long one opens with "Show more". */
export function CommentBody({ text, mentions = [] }: { text: string; mentions?: string[] }) {
  const [open, setOpen] = useState(false);
  const shown = text.replace(TURNING, "").replace(/\s*\n\s*\n\s*/g, "\n\n");
  const long = shown.length > 600 || shown.split("\n").length > 8;
  return (
    <>
      <p className={long && !open ? "fb-body fb-short" : "fb-body"}>
        {mentions.length === 0 ? shown : shown.split(/(@[a-z0-9_]+)/gi).map((part, i) => (part.startsWith("@") && mentions.includes(part.slice(1).toLowerCase()) ? <a key={i} className="fb-mention" href={`#/creator/${part.slice(1).toLowerCase()}`}>{part}</a> : part))}
      </p>
      {long && <button type="button" className="linkish small" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Show less" : "Show more"}</button>}
    </>
  );
}

/** A comment field. Typing "@" offers the people already in the talk; any other name can be typed in full. */
function Write({ label, value, onChange, people, rows = 3, placeholder, max = MAX }: { max?: number; label: string; value: string; onChange(v: string): void; people: string[]; rows?: number; placeholder?: string }) {
  const at = /(?:^|\s)@([a-z0-9_]*)$/i.exec(value)?.[1]?.toLowerCase();
  const offered = at === undefined ? [] : people.filter((p) => p.startsWith(at) && p !== at).slice(0, 5);
  return (
    <>
      <label className="field">{label}<textarea className="input" rows={rows} maxLength={max} value={value} onChange={(e) => onChange(e.target.value)} placeholder={placeholder} /></label>
      {offered.length > 0 && (
        <div className="fb-people" aria-label="People to mention">
          {offered.map((p) => <button key={p} type="button" className="btn btn-s btn-ghost" onClick={() => onChange(`${value.slice(0, value.length - (at?.length ?? 0))}${p} `)}>@{p}</button>)}
        </div>
      )}
    </>
  );
}

/** Tells the moderators about a mod, a comment or a bundle: why, and anything to add. */
export function ReportModal({ kind, id, title, about, onClose }: { kind: "comment" | "mod" | "bundle"; id: string; title: string; about: string; onClose(): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [reason, setReason] = useState<ReportReason>("spam");
  const [detail, setDetail] = useState("");
  const report = async () => {
    if (await act(async () => { await backend.catalog.report(kind, id, reason, detail); return true; }, "Thanks, a moderator will look at it")) onClose();
  };
  return (
    <Modal title={title} onClose={onClose}>
      <p className="muted small">{about}</p>
      <label className="field">Reason<select className="input" value={reason} onChange={(e) => setReason(e.target.value as ReportReason)}>{REASONS.map(([k, v]) => <option key={k} value={k}>{v}</option>)}</select></label>
      <label className="field">Details (optional)<textarea className="input" rows={3} maxLength={1000} value={detail} onChange={(e) => setDetail(e.target.value)} /></label>
      <div className="row-end"><button type="button" className="btn btn-ghost" onClick={onClose}>Cancel</button><button type="button" className="btn btn-primary" onClick={() => void report()}>Send report</button></div>
    </Modal>
  );
}

/** Stars and comments of a mod, at the end of its page. Rating needs play time; the server decides. */
export function Feedback({ ident, part, onInfo, versions = [], rev }: { ident: string; /** The tab of the mod page to draw; without it everything, with its own switch. */ part?: PageTab; onInfo?: (info: TalkInfo) => void; /** Published versions, to say which one fixed a bug. */ versions?: string[]; /** The version this player has, added to a bug report. */ rev?: string }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const account = useApp((s) => s.account);
  const me = account.kind === "member" ? account.handle : null;
  const [rating, setRating] = useState<RatingState | null>(null);
  const [comments, setComments] = useState<ModComment[] | null>(null);
  /** The page with older comments, if there are any. */
  const [next, setNext] = useState<number | null>(null);
  const [drafts, setDrafts] = useState(["", ""]);
  /** The creator closed comments: what was written stays, nothing new is taken. */
  const [closed, setClosed] = useState(false);
  /** Bug reports are read and written apart from comments, and stay open when comments are closed. */
  const [params] = useSearchParams();
  const [bugs, setBugs] = useState(part ? part === "bugs" : params.get("tab") === "bugs");
  const [counts, setCounts] = useState<{ comments: number; openBugs: number } | null>(null);
  const [fixIn, setFixIn] = useState<Record<string, string>>({});
  /** The comment just sent: brought into view, since the list is under the box it was written in. */
  const [fresh, setFresh] = useState<string | null>(null);
  const build = useApp((s) => s.game?.installs.find((i) => i.id === s.game?.activeId)?.build ?? null);
  const context = [build && `game ${build}`, rev && `mod ${rev}`].filter(Boolean).join(", ");
  // each list keeps its own unsent words
  const text = drafts[Number(bugs)]!;
  const setText = (value: string) => setDrafts((d) => d.map((old, i) => (i === Number(bugs) ? value : old)));
  const shownList = useRef(bugs);
  shownList.current = bugs;
  /** A server without bug reports does not say who may mark them. */
  const [hasBugs, setHasBugs] = useState<boolean | null>(null);
  /** Marking a report moves it in the list, so the next page has to be read with the one before it. */
  const moved = useRef(false);
  const [unread, setUnread] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const shownAsked = useRef(false);
  const typed = useRef(new Map<string, string>());
  const [canSolve, setCanSolve] = useState(false);
  const [reporting, setReporting] = useState<{ kind: "comment" | "mod"; id: string; title: string; about: string } | null>(null);
  const [editing, setEditing] = useState<{ id: string; text: string } | null>(null);
  const [replying, setReplying] = useState<{ id: string; text: string } | null>(null);
  /** Null on a server that does not take recommendations yet. */
  const [recommended, setRecommended] = useState<Recommendation | null>(null);
  const load = () => {
    backend.catalog.rating(ident).then(setRating, () => setRating(null));
    backend.catalog.recommend(ident).then(setRecommended, () => setRecommended(null));
    backend.catalog.comments(ident, 1, bugs).then(
      (r) => { if (shownList.current !== bugs) return; setUnread(false); setComments(r.items); setNext(r.next); setClosed(!!r.closed); setCanSolve(!!r.canSolve); setHasBugs(r.canSolve !== undefined); if (r.counts) setCounts(r.counts);
        // a server without bug reports answers with the comments: never offer to "report a bug" into those
        if (bugs && r.canSolve === undefined) { setBugs(false); return; }
        if (!part && bugs && params.get("tab") === "bugs" && !shownAsked.current) { shownAsked.current = true; requestAnimationFrame(() => { heading.current?.scrollIntoView({ block: "start" }); heading.current?.focus({ preventScroll: true }); }); } },
      () => { if (shownList.current !== bugs) return; setUnread(true); setComments([]); setNext(null); setClosed(false); });
  };
  useEffect(load, [backend, ident, me, bugs]); // eslint-disable-line react-hooks/exhaustive-deps

  const show = (b: boolean) => { if (bugs === b) return; setComments(null); setNext(null); if (replying) typed.current.set(replying.id, replying.text); setReplying(null); setBugs(b); };
  useEffect(() => { if (part === "comments" || part === "bugs") show(part === "bugs"); }, [part]); // eslint-disable-line react-hooks/exhaustive-deps -- follows the tab
  useEffect(() => {
    if (hasBugs === null) return;
    onInfo?.({ comments: counts?.comments ?? (!bugs && comments && next === null ? comments.reduce((n, c) => n + 1 + (c.replies?.length ?? 0), 0) : null), openBugs: counts?.openBugs ?? null, bugs: hasBugs });
  }, [counts, hasBugs, comments]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (fresh) document.getElementById(`comment-${fresh}`)?.scrollIntoView?.({ block: "center" }); }, [fresh]);

  const left = rating && rating.minutes !== null ? Math.max(0, rating.needed - rating.minutes) : null;
  const own = rating?.own === true;
  const canRate = me !== null && left === 0 && !own;
  const rate = async (stars: number) => {
    const r = await act(() => backend.catalog.rate(ident, stars), "Thanks for rating");
    if (r) backend.catalog.rating(ident).then(setRating, () => undefined);
  };
  const older = async () => {
    const r = next !== null && await act(async () => {
      const again = moved.current && next > 1 ? (await backend.catalog.comments(ident, next - 1, bugs)).items : [];
      const got = await backend.catalog.comments(ident, next, bugs);
      return { ...got, items: [...again, ...got.items] };
    });
    // a comment posted meanwhile moves one to the next page, so it can come twice
    if (r && shownList.current === bugs) { setComments((l) => [...(l ?? []), ...r.items.filter((c) => !l?.some((x) => x.id === c.id))]); setNext(r.next); }
  };
  const change = (id: string, to: (c: ModComment) => ModComment) => {
    const walk = (c: ModComment): ModComment => (c.id === id ? to(c) : { ...c, replies: c.replies?.map(walk) });
    setComments((l) => (l ?? []).map(walk));
  };
  const reply = async () => {
    if (!replying) return;
    const c = await act(() => backend.catalog.addComment(ident, replying.text, replying.id), "Reply posted");
    if (!c) return;
    setComments((l) => (l ?? []).map((p) => (p.id === replying.id || p.replies?.some((r) => r.id === replying.id) ? { ...p, replies: [...(p.replies ?? []), c] } : p)));
    typed.current.delete(replying.id);
    setReplying(null);
    setFresh(c.id);
    if (!bugs) setCounts((n) => n && { ...n, comments: n.comments + 1 });
  };
  const like = async (c: ModComment) => {
    const r = await act(() => backend.catalog.likeComment(c.id, !c.liked));
    if (r) change(c.id, (x) => ({ ...x, likes: r.likes, liked: r.liked }));
  };
  const recommend = async () => {
    const r = await act(() => backend.catalog.recommend(ident, !recommended?.mine));
    if (r) setRecommended(r);
  };
  const post = async () => {
    const body = bugs && context ? `${text.trim()}\n\n[${context}]` : text;
    const c = await act(() => backend.catalog.addComment(ident, body, undefined, bugs), bugs ? "Bug report sent" : "Comment posted");
    if (c) { setComments((l) => [c, ...(l ?? [])]); setText(""); setFresh(c.id); setCounts((n) => n && (bugs ? { ...n, openBugs: n.openBugs + 1 } : { ...n, comments: n.comments + 1 })); }
  };
  const remove = async (id: string) => {
    const top = comments?.find((c) => c.id === id);
    if (!(await act(async () => { await backend.catalog.deleteComment(id); return true; }, "Comment deleted"))) return;
    setCounts((n) => n && (!bugs ? { ...n, comments: Math.max(0, n.comments - 1) } : top && !top.solved ? { ...n, openBugs: Math.max(0, n.openBugs - 1) } : n));
    // one with replies stays as a placeholder, like the server shows it
    setComments((l) => (l ?? []).flatMap((c) => {
      const replies = c.replies?.filter((r) => r.id !== id);
      if (c.id !== id) return [{ ...c, replies }];
      return replies?.length ? [{ ...c, replies, author: "", body: "This comment was removed.", removed: true, mentions: [] }] : [];
    }));
  };
  const save = async () => {
    if (!editing) return;
    const r = await act(() => backend.catalog.editComment(editing.id, editing.text), "Comment changed");
    if (r) { change(r.id, (c) => ({ ...c, body: r.body, editedAt: r.editedAt })); setEditing(null); }
  };

  // the people a "@" can offer: who already wrote here
  const people = [...new Set((comments ?? []).flatMap((c) => [c, ...(c.replies ?? [])]).map((c) => c.author))].filter((a) => a && a !== me);
  const solve = async (c: ModComment) => {
    const fixedIn = c.solved ? undefined : fixIn[c.id] || undefined;
    if (await act(async () => { await backend.catalog.solveComment(c.id, !c.solved, fixedIn); return true; }, c.solved ? "Report reopened" : "Marked as fixed")) {
      moved.current = true;
      change(c.id, (x) => ({ ...x, solved: !c.solved, fixedIn }));
      setCounts((n) => n && { ...n, openBugs: Math.max(0, n.openBugs + (c.solved ? 1 : -1)) });
    }
  };
  const shut = closed && !bugs;
  // the line with the versions has to fit under the limit too
  const max = bugs && context ? MAX - context.length - 4 : MAX;
  // one reply box at a time; what was typed in another one is kept for when it is opened again
  const answer = (c: ModComment) => {
    if (replying?.id === c.id) return;
    if (replying) typed.current.set(replying.id, replying.text);
    setReplying({ id: c.id, text: typed.current.get(c.id) ?? (c.author === me ? "" : `@${c.author} `) });
  };
  const one = (c: ModComment) => (
    <>
      <div className="row-between"><span><strong>{c.removed ? "Removed" : c.author}</strong> <span className="muted small">{ago(c.createdAt)}{c.editedAt ? " (edited)" : ""}</span>{c.bug && !c.removed && <> <span className={c.solved ? "pill bug-fixed" : "pill"}>{c.solved ? (c.fixedIn ? `Fixed in ${c.fixedIn}` : "Fixed") : "Open"}</span></>}</span>
        {me !== null && !c.removed && (
          <span className="fb-actions">
            {c.author === me && !shut && <button type="button" className="btn btn-s btn-ghost" onClick={() => { if (editing?.id !== c.id) setEditing({ id: c.id, text: c.body }); }}>Edit</button>}
            {c.author !== me && <button type="button" className="btn btn-s btn-ghost" onClick={() => setReporting({ kind: "comment", id: c.id, title: "Report this comment", about: `${c.author}: ${c.body.slice(0, 160)}` })}>Report</button>}
            {c.author === me && <button type="button" className="btn btn-s btn-ghost" onClick={() => void remove(c.id)}>Delete</button>}
          </span>
        )}
      </div>
      {c.bug && !c.removed && canSolve && <p className="small fb-fix">
        {!c.solved && versions.length > 0 && <select className="input" aria-label={`Fixed in which version: report by ${c.author}`} value={fixIn[c.id] ?? ""} onChange={(e) => setFixIn((v) => ({ ...v, [c.id]: e.target.value }))}><option value="">Version not given</option>{versions.map((v) => <option key={v} value={v}>Fixed in {v}</option>)}</select>}
        <button type="button" className="btn btn-s btn-ghost" aria-label={`${c.solved ? "Reopen" : "Mark as fixed"}: report by ${c.author}`} onClick={() => void solve(c)}>{c.solved ? "Reopen" : "Mark as fixed"}</button>
      </p>}
      {editing?.id === c.id ? (
        <div className="fb-form">
          <Write label="Edit your comment" people={people} value={editing.text} onChange={(text) => setEditing({ id: c.id, text })} />
          <div className="row-end"><button type="button" className="btn btn-s btn-ghost" onClick={() => setEditing(null)}>Cancel</button><button type="button" className="btn btn-s btn-primary" disabled={!editing.text.trim() || editing.text.trim() === c.body} onClick={() => void save()}>Save</button></div>
        </div>
      ) : <CommentBody text={c.body} mentions={c.mentions} />}
      {c.likes !== undefined && !c.removed && (
        <div className="fb-social">
          {c.bug && c.author === me ? c.likes > 0 && <span className="muted small">{c.likes === 1 ? "1 player has" : `${c.likes} players have`} this too</span> : <button type="button" className={c.liked ? "btn btn-s btn-ghost on" : "btn btn-s btn-ghost"} aria-pressed={!!c.liked} aria-label={c.bug ? `I have this too, ${c.likes} so far` : `Like, ${c.likes} so far`} disabled={me === null} onClick={() => void like(c)}>{c.bug ? "I have this too ·" : "♥"} {c.likes}</button>}
          {me !== null && !shut && <button type="button" className="btn btn-s btn-ghost" onClick={() => answer(c)}>Reply</button>}
        </div>
      )}
      {replying?.id === c.id && (
        <div className="fb-form">
          <Write label="Your reply" rows={2} people={people} value={replying.text} onChange={(text) => setReplying({ id: c.id, text })} />
          <div className="row-between"><span className="muted small">{replying.text.length}/{MAX}</span><span className="fb-actions"><button type="button" className="btn btn-s btn-ghost" onClick={() => { typed.current.delete(c.id); setReplying(null); }}>Cancel</button><button type="button" className="btn btn-s btn-primary" disabled={!replying.text.trim()} onClick={() => void reply()}>Send reply</button></span></div>
        </div>
      )}
    </>
  );

  return (
    <section className="fb" aria-label="Ratings and comments" hidden={part === "versions"}>
      {(!part || part === "about") && <>
      <h4>Rating</h4>
      <div className="fb-rate">
        {/* on the mod page the average stands with the other facts at the top */}
        {(!part || rating?.average == null) && <span className="fb-avg">{rating?.average != null ? <><strong>{rating.average.toFixed(1)}</strong> <span className="muted small">from {rating.count} {rating.count === 1 ? "player" : "players"}</span></> : <span className="muted">Not rated yet</span>}</span>}
        {!own && (
          <div className="fb-stars" role="radiogroup" aria-label="Your rating">
            {[1, 2, 3, 4, 5].map((n) => (
              <button key={n} type="button" role="radio" aria-checked={rating?.mine === n} aria-label={`${n} ${n === 1 ? "star" : "stars"}`} className={(rating?.mine ?? 0) >= n ? "on" : ""} disabled={!canRate} onClick={() => void rate(n)}>{"★"}</button>
            ))}
          </div>
        )}
      </div>
      {recommended && !recommended.own && (
        <p><button type="button" className={recommended.mine ? "btn btn-s btn-ghost on" : "btn btn-s"} aria-pressed={recommended.mine} disabled={me === null} onClick={() => void recommend()}>{recommended.mine ? "You recommend this" : "Recommend this mod"}</button> {recommended.count > 0 && <span className="muted small">{recommended.count} {recommended.count === 1 ? "player recommends" : "players recommend"} it</span>}</p>
      )}
      <p className="muted small">
        {me === null ? "Sign in to rate, comment and report bugs."
          : own ? "This is your mod: players rate it, its creator doesn't."
          : left === null ? ""
          : left > 0 ? `Play with this mod for ${left} more ${left === 1 ? "minute" : "minutes"} to rate it. Time counts while the game runs with the mod switched on.`
          : rating?.mine ? "Click a star to change your rating." : "You have played this mod. Tell others what you think."}
      </p>

      {me === null && <p className="small"><a href="#/sign-in">Sign in to report this mod</a></p>}
      {me !== null && <p><button type="button" className="btn btn-s btn-ghost" onClick={() => setReporting({ kind: "mod", id: ident, title: "Report this mod", about: ident })}>Report this mod</button></p>}
      </>}
      {(!part || part === "comments" || part === "bugs") && <>
      <h4 ref={heading} tabIndex={-1} className={part ? "sr-only" : undefined}>{bugs ? "Bug reports" : "Comments"}{!part && comments ? ` (${comments.length}${next === null ? "" : "+"})` : ""}</h4>
      {!part && (hasBugs || bugs) && <div className="toolbar" role="group" aria-label="What to read">
        {[false, true].map((b) => <button key={String(b)} type="button" className={bugs === b ? "btn btn-s btn-ghost on" : "btn btn-s btn-ghost"} aria-pressed={bugs === b} onClick={() => show(b)}>{b ? "Bug reports" : "Comments"}</button>)}
      </div>}
      {shut && <p className="muted small">The creator closed comments under this mod.</p>}
      {part && me === null && !shut && <p className="small"><a href="#/sign-in">{bugs ? "Sign in to report a bug" : "Sign in to comment"}</a></p>}
      {me !== null && !shut && (
        <div className="fb-form">
          <Write label={bugs ? "Report a bug" : "Write a comment"} people={people} value={text} onChange={setText} max={max} placeholder={bugs ? (context ? "What happens, and what you did before it." : "What happens, what you did before it, and your game version.") : "What worked, what did not. Be kind."} />
          {bugs && context && <span className="muted small">Added to your report: {context}.</span>}
          <div className="row-between"><span className="muted small">{text.length}/{max}</span><button type="button" className="btn btn-primary btn-s" disabled={!text.trim() || text.length > max} onClick={() => void post()}>{bugs ? "Send report" : "Post"}</button></div>
        </div>
      )}
      {comments === null ? <p className="muted small">Loading</p> : comments.length === 0 ? <p className="muted small">{unread ? "Could not load this list. Open the mod again to retry." : bugs ? "No bug reports." : shut ? "No comments." : "No comments yet."}</p> : (
        <ul className="fb-list">
          {comments.map((c) => (
            <li key={c.id} id={`comment-${c.id}`}>
              {one(c)}
              {!!c.replies?.length && <ul className="fb-list fb-replies">{c.replies.map((r) => <li key={r.id} id={`comment-${r.id}`}>{one(r)}</li>)}</ul>}
            </li>
          ))}
        </ul>
      )}
      {comments !== null && next !== null && <p><button type="button" className="btn btn-s" onClick={() => void older()}>Older comments</button></p>}
      </>}
      {reporting && <ReportModal kind={reporting.kind} id={reporting.id} title={reporting.title} about={reporting.about} onClose={() => setReporting(null)} />}
    </section>
  );
}
