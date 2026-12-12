import { useEffect, useState } from "react";
import { Empty } from "../components/ui";
import type { UpdatePolicy, UpdateReport } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";

export function Updates() {
  const backend = useBackend();
  const { act, setPolicy, toast } = { act: useApp((s) => s.act), setPolicy: useApp((s) => s.setUpdatePolicy), toast: useApp((s) => s.toast) };
  const [report, setReport] = useState<UpdateReport | null>(null);
  const check = () => void act(() => backend.updates.check()).then((r) => r && setReport(r));
  useEffect(check, []); // once on open; check closes over stable store actions only

  const ready = report?.mods.filter((m) => m.compatible) ?? [];
  return (
    <div className="page">
      <div className="row-between">
        <h1>Updates</h1>
        <div className="toolbar">
          <button type="button" className="btn" onClick={check}>Check now</button>
          <button type="button" className="btn btn-primary" disabled={ready.length === 0} onClick={() => void Promise.all(ready.map((m) => act(() => backend.updates.applyMod(m.ident)))).then(() => toast("ok", "Updates added to Transfers"))}>Update all compatible</button>
        </div>
      </div>
      {report?.app.available && (
        <div className="row-card">
          <div className="grow"><strong>HorizonMods {report.app.available}</strong><br /><span className="muted small">You have {report.app.current}.{report.app.forced ? " This update is required." : ""}</span></div>
          <button type="button" className="btn btn-primary btn-s" onClick={() => void act(() => backend.updates.applyApp(), "Updating the app")}>Install and restart</button>
        </div>
      )}
      {report && report.mods.length === 0 && <Empty title="Everything is up to date" />}
      <ul className="rows">
        {report?.mods.map((m) => (
          <li key={m.ident} className="row-card">
            <div className="grow"><strong>{m.ident.split("/")[1]}</strong> <span className="mono muted small">{m.from} to {m.to}</span><br />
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
