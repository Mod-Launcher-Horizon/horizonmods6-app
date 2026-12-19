import { useState } from "react";
import type { AgeStatus } from "../ipc/contract";
import { MONTHS } from "../lib/time";
import { useApp, useBackend } from "../state/store";

/**
 * Asked only when someone turns on 18+ content in Settings, and only once: it decides who may open mods marked 18+.
 * Cancelling leaves the switch off and asks again the next time.
 */
export function BirthGate({ onDone, onCancel }: { onDone(age: AgeStatus): void; onCancel(): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [month, setMonth] = useState("");
  const [year, setYear] = useState("");
  const now = new Date();
  const y = Number(year);
  const ok = month !== "" && /^\d{4}$/.test(year) && y >= 1920 && y <= now.getFullYear() - 5 && y * 12 + Number(month) <= now.getFullYear() * 12 + now.getMonth() + 1;
  const save = (e: React.FormEvent) => {
    e.preventDefault();
    void act(() => backend.account.setBirth(y, Number(month))).then((a) => a && onDone(a));
  };
  return (
    <div className="scrim">
      <form role="dialog" aria-modal="true" aria-labelledby="birth-h" className="dialog birth" onSubmit={save} onKeyDown={(e) => { if (e.key === "Escape") onCancel(); }}>
        <div className="dialog-head"><h2 id="birth-h">When were you born?</h2></div>
        <div className="dialog-body">
        <div className="stack">
          <p>Mods marked 18+ are only for people aged 18 and over. HorizonMods asks once. Only the month and the year are saved, and nobody else sees them.</p>
          <div className="birth-fields">
            <label className="field">Month
              <select className="input" value={month} onChange={(e) => setMonth(e.target.value)} autoFocus>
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
          <button type="submit" className="btn btn-primary" disabled={!ok}>Save</button>
        </div>
        </div>
      </form>
    </div>
  );
}
