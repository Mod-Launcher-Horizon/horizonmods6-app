import { useApp } from "../state/store";
import { ExternalNeeds } from "./ExternalNeeds";
import { Confirm } from "./ui";

/** Asked before a mod that needs something else is installed: what comes along, and what the person has to get themselves. */
export function InstallAsk() {
  const ask = useApp((s) => s.installAsk);
  const answer = useApp((s) => s.answerInstall);
  if (!ask) return null;
  const count = ask.needs.length;
  return (
    <Confirm key={ask.ident} title={`${ask.title} needs more`} confirmLabel={count === 0 ? "Install" : `Install ${count + 1} mods`} danger={false} onClose={() => answer(false)} onConfirm={() => answer(true)}>
      {count > 0 && <div><p><strong>Installed with it:</strong></p><ul className="mv-list">{ask.needs.map((n) => <li key={n.ident}>{n.title} <span className="muted mono small">{n.ident}</span></li>)}</ul></div>}
      {ask.external.length > 0 && <div>
        <p><strong>You have to get this yourself.</strong> It is not part of HorizonMods and nobody here has checked it. Without it the mod may not work.</p>
        <ExternalNeeds needs={ask.external} />
      </div>}
    </Confirm>
  );
}
