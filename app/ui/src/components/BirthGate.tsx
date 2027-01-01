import { useState } from "react";
import type { AgeStatus } from "../ipc/contract";
import { MONTHS } from "../lib/time";
import { useApp, useBackend } from "../state/store";
import { Modal } from "./ui";

/**
 * Asked only when someone turns on 18+ content in Settings, and only once: it decides who may open mods marked 18+.
 * Cancelling leaves the switch off and asks again the next time.
 */
export function BirthGate({ onDone, onCancel }: { onDone(age: AgeStatus): void; onCancel(): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [busy, setBusy] = useState(false);
  const [month, setMonth] = useState("");
  const [year, setYear] = useState("");
  const now = new Date();
  const y = Number(year);
  const ok = month !== "" && /^\d{4}$/.test(year) && y >= 1920 && y <= now.getFullYear() - 5 && y * 12 + Number(month) <= now.getFullYear() * 12 + now.getMonth() + 1;
  const save = (e: React.FormEvent) => {
    e.preventDefault();
    if (busy) return; // it can be set only once: a second press would be told that it is set already
    setBusy(true);
    void act(() => backend.account.setBirth(y, Number(month))).then((a) => { setBusy(false); if (a) onDone(a); });
  };
  return (
    <Modal title="When were you born?" onClose={onCancel}>
      <form onSubmit={save}>
        <div className="stack">
          <p>Mods marked 18+ are only for people aged 18 and over. HorizonMods asks once. Only the month and the year are saved, and nobody else sees them.</p>
          <div className="birth-fields">
            <label className="field">Month
              <select className="input" value={month} onChange={(e) => setMonth(e.target.value)} data-autofocus>
                <option value="" disabled>Choose</option>
                {MONTHS.map((m, i) => <option key={m} value={i + 1}>{m}</option>)}
              </select>
            </label>
            <label className="field">Year
              <input className="input" inputMode="numeric" maxLength={4} placeholder="1998" value={year} onChange={(e) => setYear(e.target.value.replace(/\D/g, ""))} />
            </label>
          </div>
          {year.length === 4 && month !== "" && !ok && <p className="status-bad small" role="alert">That date does not look right. Check the month and the year.</p>}
          <p className="muted small">You cannot change this yourself later. If you make a mistake, an admin can fix it.</p>
        </div>
        <div className="row-end">
          <button type="button" className="btn btn-ghost" onClick={onCancel}>Cancel</button>
          <button type="submit" className="btn btn-primary" disabled={!ok || busy}>Save</button>
        </div>
      </form>
    </Modal>
  );
}
