import { useState } from "react";
import { readHave, setHave, type ExternalNeed } from "../lib/externalNeeds";
import { useApp, useBackend } from "../state/store";

/** What a mod needs from outside HorizonMods, with where its creator says to get it. */
export function ExternalNeeds({ needs }: { needs: ExternalNeed[] }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [have, setMine] = useState(readHave);
  return (
    <ul className="mv-list">
      {needs.map((n) => (
        <li key={n.url}>
          <strong>{n.name}</strong> {n.version && <span className="muted">{n.version}</span>}{" "}
          <button type="button" className="btn btn-s btn-ghost" onClick={() => void act(() => backend.system.openUrl(n.url))}>{n.url.replace(/^https:\/\//, "")}</button>
          <label className="small"><input type="checkbox" aria-label={`I already have ${n.name}`} checked={have.includes(n.url)} onChange={(e) => { setHave(n.url, e.target.checked); setMine(readHave()); }} /> I already have it</label>
          {n.note && <div className="muted small">{n.note}</div>}
        </li>
      ))}
    </ul>
  );
}
