import { useState } from "react";
import type { WorkshopVersion } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";

/** After a game update: the creator says a released version still works, without sending a new one. */
export function WorksOn({ ident, version, onChange }: { ident: string; version: WorkshopVersion; onChange(): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const build = useApp((s) => s.game?.installs.find((i) => i.id === s.game?.activeId)?.build ?? null);
  const [added, setAdded] = useState(false);
  if (!build || !version.builds?.length) return null;
  const listed = version.builds.includes(build);
  const set = (works: boolean) => void act(async () => { await backend.workshop.setWorks(ident, version.rev, build, works); return true; }, works ? "Players on this build now see it as compatible" : "Taken back").then((ok) => { if (ok) { setAdded(works); onChange(); } });
  return (
    <div className="small muted">
      Works on game build <span className="mono">{version.builds.join(", ")}</span>.
      {!listed && <> <button type="button" className="btn btn-s btn-ghost" title="Say this only after you tried it. The files stay the same, so there is no new review." onClick={() => set(true)}>It also works on {build}</button></>}
      {listed && added && <> <button type="button" className="btn btn-s btn-ghost" onClick={() => set(false)}>Take {build} back</button></>}
    </div>
  );
}
