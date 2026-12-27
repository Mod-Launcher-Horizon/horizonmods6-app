import { useApp } from "../state/store";
import { Confirm } from "./ui";

/** Asked once per version before a program that no moderator reviewed is switched on, by hand or by a loadout. */
export function CodeAsk() {
  const ask = useApp((s) => s.codeAsk[0]);
  const answer = useApp((s) => s.answerCode);
  if (!ask) return null;
  return (
    <Confirm key={ask.ident} title={ask.isOn ? `Keep ${ask.title} on?` : `Turn on ${ask.title}?`} confirmLabel={ask.isOn ? "Keep it on" : "Turn on"} danger onClose={() => answer(ask.ident, false)} onConfirm={() => answer(ask.ident, true)}>
      <p><strong>{ask.code.join(" and ")} {ask.code.length === 1 ? "contains" : "contain"} a program that HorizonMods moderators have not reviewed.</strong> It runs with the game and can do anything you can do on this PC. {ask.isOn ? "This loadout has it on. Keep it on only if you trust where it came from; Cancel turns it off." : "Turn it on only if you trust where it came from."}</p>
    </Confirm>
  );
}
