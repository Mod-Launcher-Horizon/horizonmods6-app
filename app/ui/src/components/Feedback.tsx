import { useEffect, useState } from "react";
import type { ModComment, RatingState, ReportReason } from "../ipc/contract";
import { ago } from "../lib/time";
import { useApp, useBackend } from "../state/store";
import { Modal } from "./ui";

const REASONS: [ReportReason, string][] = [["spam", "Spam"], ["abuse", "Abuse or harassment"], ["nsfw", "Adult content"], ["malware", "Malware"], ["copyright", "Copyright"], ["other", "Something else"]];
const MAX = 2000;

/** Characters that turn the reading direction around, which can make a file name look like another one. */
const TURNING = /[\u200e\u200f\u202a-\u202e\u2066-\u2069]/g;

/** A comment as people read it: no long runs of blank lines, and a long one opens with "Show more". */
export function CommentBody({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  const shown = text.replace(TURNING, "").replace(/\s*\n\s*\n\s*/g, "\n\n");
  const long = shown.length > 600 || shown.split("\n").length > 8;
  return (
    <>
      <p className={long && !open ? "fb-body fb-short" : "fb-body"}>{shown}</p>
      {long && <button type="button" className="linkish small" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Show less" : "Show more"}</button>}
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
export function Feedback({ ident }: { ident: string }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const account = useApp((s) => s.account);
  const me = account.kind === "member" ? account.handle : null;
  const [rating, setRating] = useState<RatingState | null>(null);
  const [comments, setComments] = useState<ModComment[] | null>(null);
  /** The page with older comments, if there are any. */
  const [next, setNext] = useState<number | null>(null);
  const [text, setText] = useState("");
  const [reporting, setReporting] = useState<{ kind: "comment" | "mod"; id: string; title: string; about: string } | null>(null);
  const [editing, setEditing] = useState<{ id: string; text: string } | null>(null);
  const load = () => {
    backend.catalog.rating(ident).then(setRating, () => setRating(null));
    backend.catalog.comments(ident).then((r) => { setComments(r.items); setNext(r.next); }, () => { setComments([]); setNext(null); });
  };
  useEffect(load, [backend, ident, me]); // eslint-disable-line react-hooks/exhaustive-deps

  const left = rating && rating.minutes !== null ? Math.max(0, rating.needed - rating.minutes) : null;
  const own = rating?.own === true;
  const canRate = me !== null && left === 0 && !own;
  const rate = async (stars: number) => {
    const r = await act(() => backend.catalog.rate(ident, stars), "Thanks for rating");
    if (r) backend.catalog.rating(ident).then(setRating, () => undefined);
  };
  const older = async () => {
    const r = next !== null && await act(() => backend.catalog.comments(ident, next));
    // a comment posted meanwhile moves one to the next page, so it can come twice
    if (r) { setComments((l) => [...(l ?? []), ...r.items.filter((c) => !l?.some((x) => x.id === c.id))]); setNext(r.next); }
  };
  const post = async () => {
    const c = await act(() => backend.catalog.addComment(ident, text), "Comment posted");
    if (c) { setComments((l) => [c, ...(l ?? [])]); setText(""); }
  };
  const remove = async (id: string) => {
    if (await act(async () => { await backend.catalog.deleteComment(id); return true; }, "Comment deleted")) setComments((l) => (l ?? []).filter((c) => c.id !== id));
  };
  const save = async () => {
    if (!editing) return;
    const r = await act(() => backend.catalog.editComment(editing.id, editing.text), "Comment changed");
    if (r) { setComments((l) => (l ?? []).map((c) => (c.id === r.id ? { ...c, body: r.body, editedAt: r.editedAt } : c))); setEditing(null); }
  };

  return (
    <section className="fb" aria-label="Ratings and comments">
      <h4>Rating</h4>
      <div className="fb-rate">
        <span className="fb-avg">{rating?.average != null ? <><strong>{rating.average.toFixed(1)}</strong> <span className="muted small">from {rating.count} {rating.count === 1 ? "player" : "players"}</span></> : <span className="muted">Not rated yet</span>}</span>
        {!own && (
          <div className="fb-stars" role="radiogroup" aria-label="Your rating">
            {[1, 2, 3, 4, 5].map((n) => (
              <button key={n} type="button" role="radio" aria-checked={rating?.mine === n} aria-label={`${n} ${n === 1 ? "star" : "stars"}`} className={(rating?.mine ?? 0) >= n ? "on" : ""} disabled={!canRate} onClick={() => void rate(n)}>{"★"}</button>
            ))}
          </div>
        )}
      </div>
      <p className="muted small">
        {me === null ? "Sign in to rate and comment."
          : own ? "This is your mod: players rate it, its creator doesn't."
          : left === null ? ""
          : left > 0 ? `Play with this mod for ${left} more ${left === 1 ? "minute" : "minutes"} to rate it. Time counts while the game runs with the mod switched on.`
          : rating?.mine ? "Click a star to change your rating." : "You have played this mod. Tell others what you think."}
      </p>

      {me === null && <p className="small"><a href="#/sign-in">Sign in to report this mod</a></p>}
      {me !== null && <p><button type="button" className="btn btn-s btn-ghost" onClick={() => setReporting({ kind: "mod", id: ident, title: "Report this mod", about: ident })}>Report this mod</button></p>}
      <h4>Comments{comments ? ` (${comments.length}${next === null ? "" : "+"})` : ""}</h4>
      {me !== null && (
        <div className="fb-form">
          <label className="field">Write a comment<textarea className="input" rows={3} maxLength={MAX} value={text} onChange={(e) => setText(e.target.value)} placeholder="What worked, what did not. Be kind." /></label>
          <div className="row-between"><span className="muted small">{text.length}/{MAX}</span><button type="button" className="btn btn-primary btn-s" disabled={!text.trim()} onClick={() => void post()}>Post</button></div>
        </div>
      )}
      {comments === null ? <p className="muted small">Loading</p> : comments.length === 0 ? <p className="muted small">No comments yet.</p> : (
        <ul className="fb-list">
          {comments.map((c) => (
            <li key={c.id}>
              <div className="row-between"><span><strong>{c.author}</strong> <span className="muted small">{ago(c.createdAt)}{c.editedAt ? " (edited)" : ""}</span></span>
                {me !== null && (
                  <span className="fb-actions">
                    {c.author === me && <button type="button" className="btn btn-s btn-ghost" onClick={() => setEditing({ id: c.id, text: c.body })}>Edit</button>}
                    {c.author !== me && <button type="button" className="btn btn-s btn-ghost" onClick={() => setReporting({ kind: "comment", id: c.id, title: "Report this comment", about: `${c.author}: ${c.body.slice(0, 160)}` })}>Report</button>}
                    {c.author === me && <button type="button" className="btn btn-s btn-ghost" onClick={() => void remove(c.id)}>Delete</button>}
                  </span>
                )}
              </div>
              {editing?.id === c.id ? (
                <div className="fb-form">
                  <label className="field">Edit your comment<textarea className="input" rows={3} maxLength={MAX} value={editing.text} onChange={(e) => setEditing({ id: c.id, text: e.target.value })} /></label>
                  <div className="row-end"><button type="button" className="btn btn-s btn-ghost" onClick={() => setEditing(null)}>Cancel</button><button type="button" className="btn btn-s btn-primary" disabled={!editing.text.trim() || editing.text.trim() === c.body} onClick={() => void save()}>Save</button></div>
                </div>
              ) : <CommentBody text={c.body} />}
            </li>
          ))}
        </ul>
      )}
      {comments !== null && next !== null && <p><button type="button" className="btn btn-s" onClick={() => void older()}>Older comments</button></p>}
      {reporting && <ReportModal kind={reporting.kind} id={reporting.id} title={reporting.title} about={reporting.about} onClose={() => setReporting(null)} />}
    </section>
  );
}
