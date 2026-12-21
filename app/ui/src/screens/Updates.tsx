import { useEffect, useRef, useState } from "react";
import { Empty } from "../components/ui";
import { Icon } from "../components/icons";
import type { UpdatePolicy, UpdateReport } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";

/** Falls back to the mod's name when it is not in the Garage (its title is not known here). */
const nice = (ident: string) => { const s = ident.split("/")[1] ?? ident; return s.replace(/-/g, " ").replace(/^./, (c) => c.toUpperCase()); };

export function Updates() {
  const backend = useBackend();
  const { act, setPolicy, toast } = { act: useApp((s) => s.act), setPolicy: useApp((s) => s.setUpdatePolicy), toast: useApp((s) => s.toast) };
  const [report, setReport] = useState<UpdateReport | null>(null);
  const mods = useApp((s) => s.mods);
  const title = (ident: string) => mods.find((x) => x.ident === ident)?.title ?? nice(ident);
  const check = () => void act(() => backend.updates.check()).then((r) => r && setReport(r));
  useEffect(check, []); // once on open; check closes over stable store actions only
  // When the downloads this screen started are done, the list is checked again so a finished update leaves it.
  const transfers = useApp((s) => s.transfers);
  const working = transfers.some((t) => ["queued", "active", "paused", "verifying"].includes(t.state));
  const was = useRef(false);
  useEffect(() => { if (was.current && !working) check(); was.current = working; }, [working]); // eslint-disable-line react-hooks/exhaustive-deps

  const ready = report?.mods.filter((m) => m.compatible) ?? [];
  // "Update all" leaves mods set to Never alone; the row's own Update button still works for them.
  const all = ready.filter((m) => m.policy !== "never");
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
          <button type="button" className="btn btn-primary" disabled={all.length === 0} title={all.length < ready.length ? "Mods set to Never are left out" : undefined} onClick={() => void updateAll()}>Update all compatible</button>
        </div>
      </div>
      {report === null && <p className="muted small" role="status">Checking for updates…</p>}
      {report && <p className="page-sub mono small">{report.mods.length === 0 ? "All mods are current" : `${report.mods.length} mod ${report.mods.length === 1 ? "update" : "updates"} · ${ready.length} ready to install${ready.length > all.length ? ` · ${ready.length - all.length} set to Never` : ""}`}</p>}
      {report?.app.available && (
        <div className="row-card is-active">
          <div className="grow"><strong>HorizonMods {report.app.available}</strong><br /><span className="muted small">You have {report.app.current}.{report.app.forced ? " This update is required." : ""}</span></div>
          <button type="button" className="btn btn-primary btn-s" onClick={() => void act(() => backend.updates.applyApp(), "Updating the app")}>Install and restart</button>
        </div>
      )}
      {report && report.mods.length === 0 && !report.app.available && <Empty title="Everything is up to date">Mods set to update automatically are checked about once an hour while HorizonMods is open.</Empty>}
      <ul className="rows">
        {report?.mods.map((m) => (
          <li key={m.ident} className="row-card">
            <div className="grow"><strong>{title(m.ident)}</strong> <span className="mono muted small">{m.from} <Icon name="chevron-right" size={12} /> {m.to}</span><br />
              {!m.compatible && <span className="status-warn small">Not compatible with your game build, so it will not update on its own.</span>}
            </div>
            <label className="small muted">Policy{" "}
              <select value={m.policy} onChange={(e) => { void setPolicy(m.ident, e.target.value as UpdatePolicy); setReport({ ...report, mods: report.mods.map((x) => x.ident === m.ident ? { ...x, policy: e.target.value as UpdatePolicy } : x) }); }}>
                <option value="auto">Update automatically</option><option value="notify">Tell me</option><option value="never">Never</option>
              </select>
            </label>
            <button type="button" className="btn btn-s btn-primary" disabled={!m.compatible} aria-label={`Update ${m.ident.split("/")[1]}`} onClick={() => void act(() => backend.updates.applyMod(m.ident), "Added to Transfers")}>Update</button>
          </li>
        ))}
      </ul>
    </div>
  );
}
