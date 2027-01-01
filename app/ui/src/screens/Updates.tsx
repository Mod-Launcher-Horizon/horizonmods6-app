import { useEffect, useRef, useState } from "react";
import { Link } from "react-router";
import { Confirm, Empty } from "../components/ui";
import { UpdateApp } from "../components/UpdateApp";
import { Icon } from "../components/icons";
import { useOnce } from "../lib/once";
import type { HeldUpdate, UpdatePolicy, UpdateReport } from "../ipc/contract";
import { updatesFound, useApp, useAppStore, useBackend } from "../state/store";

/** Falls back to the mod's name when it is not in the Garage (its title is not known here). */
const nice = (ident: string) => { const s = ident.split("/")[1] ?? ident; return s.replace(/-/g, " ").replace(/^./, (c) => c.toUpperCase()); };

export function Updates() {
  const backend = useBackend();
  const { act, setPolicy, toast } = { act: useApp((s) => s.act), setPolicy: useApp((s) => s.setUpdatePolicy), toast: useApp((s) => s.toast) };
  const [report, setReport] = useState<UpdateReport | null>(null);
  /** Updates that are only done after a yes. "Update all" leaves them out; the backend refuses them there. */
  const [held, setHeld] = useState<HeldUpdate[]>([]);
  const [asking, setAsking] = useState<HeldUpdate | null>(null);
  useEffect(() => { backend.updates.held().then(setHeld, () => undefined); }, [backend, report]);
  const mods = useApp((s) => s.mods);
  const title = (ident: string) => mods.find((x) => x.ident === ident)?.title ?? nice(ident);
  const seen = useAppStore();
  const [failed, setFailed] = useState(false);
  const check = () => { setFailed(false); void act(() => backend.updates.check()).then((r) => { if (!r) { setFailed(true); return; } setReport(r); seen.setState(updatesFound(r)); }); };
  useEffect(check, []); // once on open; check closes over stable store actions only
  // When the downloads this screen started are done, the list is checked again so a finished update leaves it.
  const transfers = useApp((s) => s.transfers);
  const working = transfers.some((t) => ["queued", "active", "paused", "verifying"].includes(t.state));
  const was = useRef(false);
  useEffect(() => { if (was.current && !working) check(); was.current = working; }, [working]); // eslint-disable-line react-hooks/exhaustive-deps

  // What changed since the check: an update that is in by now leaves the list, and one in Transfers is not added a second time.
  const listed = report?.mods.filter((m) => mods.find((x) => x.ident === m.ident)?.rev !== m.to) ?? [];
  const onItsWay = (m: { ident: string; to: string }) => transfers.find((t) => t.ident === m.ident && t.rev === m.to && ["queued", "active", "paused", "verifying"].includes(t.state));
  const coming = listed.filter(onItsWay).length;
  const ready = listed.filter((m) => m.compat === "compatible" && !onItsWay(m));
  // "Update all" leaves mods set to Never alone; the row's own Update button still works for them.
  const all = ready.filter((m) => m.policy !== "never");
  const [, once] = useOnce();
  const updateAll = async () => {
    const done = await Promise.all(all.map((m) => act(() => backend.updates.applyMod(m.ident))));
    const ok = done.filter(Boolean).length;
    if (ok === all.length) toast("ok", ok === 1 ? "1 update added to Transfers" : `${ok} updates added to Transfers`);
    else if (ok > 0) toast("error", `${ok} of ${all.length} updates added to Transfers; the others could not be updated (see above)`);
    check();
  };
  return (
    <div className="page wide">
      <div className="row-between">
        <h1>Updates</h1>
        <div className="toolbar">
          <button type="button" className="btn" onClick={check}>Check now</button>
          <button type="button" className="btn btn-primary" disabled={all.length === 0} title={all.length < ready.length ? "Mods set to Never are left out" : undefined} onClick={() => void once(updateAll, "all")}>Update all compatible</button>
        </div>
      </div>
      {failed && <p className="note note-warn" role="status">Could not check for updates. Look at your connection and choose Check now.</p>}
      {report?.app.failed && <p className="note note-warn" role="status">Could not check for a new version of HorizonMods itself. Try again later.</p>}
      {report === null && !failed && <p className="muted small" role="status">Checking for updates…</p>}
      {report && <p className="page-sub mono small">{listed.length === 0 ? "All mods are current" : `${listed.length} mod ${listed.length === 1 ? "update" : "updates"}${coming ? ` · ${coming} in Transfers` : ""} · ${ready.length} ready to install${ready.length > all.length ? ` · ${ready.length - all.length} set to Never` : ""}`}</p>}
      {report?.app.available && (
        <div className="row-card is-active">
          <div className="grow"><strong>HorizonMods {report.app.available}</strong><br /><span className="muted small">You have {report.app.current}.{report.app.forced ? " This update is required." : ""}</span></div>
          <UpdateApp />
        </div>
      )}
      {report && listed.length === 0 && !report.app.available && <Empty title={report.app.failed ? "Your mods are up to date" : "Everything is up to date"}>Mods set to update automatically are checked about once an hour while HorizonMods is open.</Empty>}
      <ul className="rows">
        {report && listed.map((m) => (
          <li key={m.ident} className="row-card">
            <div className="grow"><strong>{title(m.ident)}</strong> <span className="mono muted small">{m.from} <Icon name="chevron-right" size={12} /> {m.to}</span><br />
              <WhatsNew ident={m.ident} from={m.from} to={m.to} />
              {m.compat === "unknown" ? <span className="status-warn small">HorizonMods does not know your game build yet, so this will not update on its own. You can still update it yourself.</span>
                : m.compat !== "compatible" && <span className="status-warn small">Made for another game build than yours, so it can’t be updated yet.</span>}
              {held.filter((h) => h.ident === m.ident).map((h) => (
                <span key={h.to} className="small">
                  {h.addsCode && <span className="status-warn">This version contains code for the first time. </span>}
                  {h.pinnedRev && <>Pinned to {h.pinnedRev}. </>}
                  It is left out of Update all and automatic updates.
                </span>
              ))}
            </div>
            <label className="small muted">Policy{" "}
              <select value={m.policy} onChange={(e) => { void setPolicy(m.ident, e.target.value as UpdatePolicy); setReport({ ...report, mods: report.mods.map((x) => x.ident === m.ident ? { ...x, policy: e.target.value as UpdatePolicy } : x) }); }}>
                <option value="auto">Update automatically</option><option value="notify">Tell me</option><option value="never">Never</option>
              </select>
            </label>
            {onItsWay(m) ? <Link to="/transfers" className="btn btn-s" aria-label={`${title(m.ident)}: ${onItsWay(m)!.state === "paused" ? "paused" : "on its way"}, open Transfers`}>{onItsWay(m)!.state === "paused" ? "Paused" : "On its way"}</Link>
              : <button type="button" className="btn btn-s btn-primary" disabled={m.compat !== "compatible" && m.compat !== "unknown"} aria-label={`Update ${m.ident.split("/")[1]}`} onClick={() => { const h = held.find((x) => x.ident === m.ident); if (h) setAsking(h); else void once(() => act(() => backend.updates.applyMod(m.ident), "Added to Transfers"), m.ident); }}>Update</button>}
          </li>
        ))}
      </ul>
      {asking && (
        <Confirm title={`Update ${title(asking.ident)} to ${asking.to}?`} confirmLabel={asking.pinnedRev ? "Unpin and update" : "Update"} danger={asking.addsCode} onClose={() => setAsking(null)} onConfirm={() => { const { ident } = asking; setAsking(null); void act(() => backend.updates.applyHeld(ident), "Added to Transfers"); }}>
          {asking.addsCode && <p><strong>This version contains a DLL or program, and the one you have does not.</strong> Code runs with the game and can do more than textures or data. Update only if you expected that from this mod; its page says what changed.</p>}
          {asking.pinnedRev && <p>You pinned version {asking.pinnedRev}. Updating removes the pin, so the game uses {asking.to} from the next launch. You can pin a version again in the Garage.</p>}
        </Confirm>
      )}
    </div>
  );
}

/** What the versions between the installed one and the new one changed, read when asked for. */
function WhatsNew({ ident, from, to }: { ident: string; from: string; to: string }) {
  const backend = useBackend();
  const [notes, setNotes] = useState<{ rev: string; changelog: string }[] | "failed" | null>(null);
  const load = () => void backend.catalog.detail(ident).then((d) => {
    // newest first: from the offered version down to the one before the installed one
    const start = d.versions.findIndex((v) => v.rev === to), end = d.versions.findIndex((v) => v.rev === from);
    setNotes(start < 0 ? [] : d.versions.slice(start, end < 0 ? start + 1 : end).map((v) => ({ rev: v.rev, changelog: v.changelog })));
  }, () => setNotes("failed"));
  return (
    <details className="small" onToggle={(e) => { if (e.currentTarget.open && (notes === null || notes === "failed")) load(); }}>
      <summary aria-label={`What changed in ${ident.split("/")[1]}`}>What changed</summary>
      {notes === null && <p className="muted" role="status">Loading…</p>}
      {notes === "failed" && <p className="status-warn">Could not read the changes. Close and open this to try again.</p>}
      {Array.isArray(notes) && notes.length === 0 && <p className="muted">The notes for this version are not available.</p>}
      {Array.isArray(notes) && notes.length > 0 && (notes.every((n) => !n.changelog.trim()) ? <p className="muted">The creator wrote nothing about it.</p> : notes.map((n) => <p key={n.rev} className="notes-body"><span className="mono">{n.rev}</span> {n.changelog}</p>))}
    </details>
  );
}
