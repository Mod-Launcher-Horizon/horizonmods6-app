import { useNavigate } from "react-router";
import { useApp, useBackend } from "../state/store";

/** What can be done after a launch that went wrong, as buttons instead of advice. */
export function TroubleActions({ findBroken, playStock, disabled }: { findBroken(): void; playStock(): void; disabled: boolean }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const navigate = useNavigate();
  return (
    <span className="ws-row">
      <button type="button" className="btn btn-s btn-primary" disabled={disabled} onClick={findBroken}>Find the broken mod</button>
      <button type="button" className="btn btn-s" disabled={disabled} onClick={playStock}>Play without mods</button>
      <button type="button" className="btn btn-s btn-ghost" onClick={() => navigate("/settings?section=saves")}>Restore my save</button>
      <button type="button" className="btn btn-s btn-ghost" onClick={() => void act(async () => { await navigator.clipboard.writeText(await backend.system.report()); return true; }, "Details copied")}>Copy details</button>
    </span>
  );
}
