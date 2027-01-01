import { useCallback, useEffect, useState } from "react";
import type { TeamDecision } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";
import { useAgain } from "../lib/again";

const day = (iso: string) => new Date(iso).toLocaleDateString("en-US", { dateStyle: "medium" });
const MIN = 10;
const MAX = 2000;

/**
 * What the HorizonMods team decided about this account and its mods, each with "Ask for another look": a private message that only
 * admins read. Once per decision; the answer stays here.
 */
export function DecisionsPanel({ suspended }: { suspended: boolean }) {
  const backend = useBackend();
  const [items, setItems] = useState<TeamDecision[] | null>(null);
  const [failed, setFailed] = useState(false);
  const load = useCallback(() => backend.account.decisions().then((d) => { setItems(d); setFailed(false); }, () => setFailed(true)), [backend]);
  useEffect(() => { if (!suspended) void load(); }, [load, suspended]);
  useAgain(() => { if (!suspended) void backend.account.decisions().then((d) => { setItems(d); setFailed(false); }, () => undefined); });

  if (suspended) return <p className="small">Your account is suspended. To ask for another look, sign out and sign in again: the page in your browser tells you why, and has a form for it.</p>;
  if (failed) return <p className="small muted" role="alert">Could not load the decisions about you. <button type="button" className="linkish" onClick={() => void load()}>Try again</button></p>;
  if (!items) return <div className="skel-row" aria-busy="true" />;
  if (items.length === 0) return <p className="small muted">The team made no decisions about you or your mods. If it ever does and you disagree, you can ask for another look here.</p>;
  return (
    <div className="sec">
      <p className="small muted">Think one of these is wrong? Ask for another look. Only admins read it, and one who had no part in the decision answers.</p>
      <ul className="decisions">{items.map((d) => <Decision key={`${d.kind} ${d.ref}`} d={d} onSent={load} />)}</ul>
    </div>
  );
}

function Decision({ d, onSent }: { d: TeamDecision; onSent: () => Promise<void> }) {
  const backend = useBackend();
  const toast = useApp((s) => s.toast);
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const send = async () => {
    setBusy(true);
    try {
      await backend.account.appeal(d.kind, d.ref, text.trim());
      toast("ok", "Sent. The answer comes as a notification and stays here.");
      setOpen(false);
    } catch (e) {
      toast("error", e instanceof Error ? e.message : String(e));
      return;
    } finally {
      setBusy(false);
    }
    await onSent();
  };
  return (
    <li>
      <strong>{d.what}</strong>
      <p className="small muted">{day(d.at)}{d.reason && <> · {d.reason}</>}</p>
      {d.appeal ? (
        <div className="decision-asked">
          <p className="small">{d.appeal.status === "open" ? <><span className="pill">Waiting for an answer</span> You asked {day(d.appeal.at)}: {d.appeal.text}</> : <><span className="pill">{d.appeal.status === "changed" ? "Changed" : "It stays"}</span> {d.appeal.answer}</>}</p>
        </div>
      ) : !open ? <button type="button" className="btn btn-s" onClick={() => setOpen(true)}>Ask for another look…</button> : (
        <form className="stack" aria-label={`Ask for another look: ${d.what}`} onSubmit={(e) => { e.preventDefault(); void send(); }}>
          <label className="field"><span>Why should we look again? You can ask once.</span><textarea className="input" rows={4} maxLength={MAX} value={text} autoFocus onChange={(e) => setText(e.target.value)} /></label>
          <div className="row-end">
            <span className="muted small">{text.trim().length < MIN ? `At least ${MIN} characters` : `${text.length}/${MAX}`}</span>
            <button type="button" className="btn" onClick={() => setOpen(false)}>Cancel</button>
            <button type="submit" className="btn btn-primary" disabled={busy || text.trim().length < MIN}>Send</button>
          </div>
        </form>
      )}
    </li>
  );
}
