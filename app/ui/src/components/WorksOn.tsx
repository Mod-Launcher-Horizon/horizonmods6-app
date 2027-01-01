import type { WorkshopVersion } from "../ipc/contract";
import { madeFor } from "../lib/builds";
import { useApp, useBackend } from "../state/store";

/** After a game update: the creator says a released version still works, without sending a new one. */
export function WorksOn({ ident, version, onChange }: { ident: string; version: WorkshopVersion; onChange(): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const build = useApp((s) => s.game?.installs.find((i) => i.id === s.game?.activeId)?.build ?? null);
  if (!build || !version.builds?.length) return null;
  const listed = madeFor(version.builds, build);
  const set = (on: string, works: boolean) => void act(async () => { await backend.workshop.setWorks(ident, version.rev, on, works); return true; }, works ? "Players on this build now see it as compatible" : "Taken back").then((ok) => { if (ok) onChange(); });
  return (
    <div className="small muted">
      Works on game build <span className="mono">{version.builds.join(", ")}</span>.
      {!listed && <> <button type="button" className="btn btn-s btn-ghost" title="Say this only after you tried it. The files stay the same, so there is no new review." onClick={() => set(build, true)}>It also works on {build}</button></>}
      {version.alsoBuilds?.map((b) => <span key={b}> <button type="button" className="btn btn-s btn-ghost" onClick={() => set(b, false)}>Take {b} back</button></span>)}
    </div>
  );
}
