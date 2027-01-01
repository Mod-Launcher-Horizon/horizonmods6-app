import { useApp } from "../state/store";
import { ExternalNeeds } from "./ExternalNeeds";
import { Confirm } from "./ui";

/** Asked before installing when there is something to know: a program, what comes along, what to get yourself, and source nobody can read. */
export function InstallAsk() {
  const ask = useApp((s) => s.installAsks[0]);
  const answer = useApp((s) => s.answerInstall);
  if (!ask) return null;
  const count = ask.needs.length + ask.items.length;
  return (
    <Confirm key={ask.key} title={`Install ${ask.title}?`} confirmLabel={count === 1 ? "Install" : `Install ${count} mods`} danger={false} onClose={() => answer(ask.key, false)} onConfirm={() => answer(ask.key, true)}>
      {ask.code.length > 0 && <p><strong>{ask.code.join(", ")}</strong> {ask.code.length === 1 ? "contains a program that runs" : "contain programs that run"} with your game, so {ask.code.length === 1 ? "it" : "they"} can do more than textures or sounds. It was scanned for viruses and approved by a moderator. We are people and can make mistakes: a virus or another problem may slip past us. We try to deal with everything as soon as we can.</p>}
      {ask.closed.length > 0 && <p><strong className="status-warn">{ask.closed.join(", ")}: the source code is not published</strong>, so nobody outside its creator can read what the program does.</p>}
      {ask.needs.length > 0 && <div><p><strong>Installed with it:</strong></p><ul className="mv-list">{ask.needs.map((n) => <li key={n.ident}>{n.title} <span className="muted mono small">{n.ident} {n.rev}</span></li>)}</ul></div>}
      {ask.adult > 0 && <p><strong>It also needs {ask.adult === 1 ? "a mod" : `${ask.adult} mods`} for adults</strong>, shown only to people who are signed in, 18 or over and have such mods switched on in Settings. Until you have {ask.adult === 1 ? "it" : "them"}, the game does not start with this mod on.</p>}
      {ask.external.length > 0 && <div>
        <p><strong>You have to get this yourself.</strong> It is not part of HorizonMods and nobody here has checked it. Without it the mod may not work.</p>
        <ExternalNeeds needs={ask.external} />
      </div>}
    </Confirm>
  );
}
