import { useApp } from "../state/store";
import { ExternalNeeds } from "./ExternalNeeds";
import { Confirm } from "./ui";

/** Asked before installing when there is something to know: what comes along, what to get yourself, and source nobody can read. */
export function InstallAsk() {
  const ask = useApp((s) => s.installAsks[0]);
  const answer = useApp((s) => s.answerInstall);
  if (!ask) return null;
  const count = ask.needs.length + ask.items.length;
  return (
    <Confirm key={ask.key} title={`Install ${ask.title}?`} confirmLabel={count === 1 ? "Install" : `Install ${count} mods`} danger={false} onClose={() => answer(ask.key, false)} onConfirm={() => answer(ask.key, true)}>
      {ask.closed.length > 0 && <p><strong className="status-warn">{ask.closed.join(", ")}: the source code is not published</strong>, so nobody outside its creator can read what the program does.</p>}
      {ask.needs.length > 0 && <div><p><strong>Installed with it:</strong></p><ul className="mv-list">{ask.needs.map((n) => <li key={n.ident}>{n.title} <span className="muted mono small">{n.ident}</span></li>)}</ul></div>}
      {ask.external.length > 0 && <div>
        <p><strong>You have to get this yourself.</strong> It is not part of HorizonMods and nobody here has checked it. Without it the mod may not work.</p>
        <ExternalNeeds needs={ask.external} />
      </div>}
    </Confirm>
  );
}
