import { useApp, useBackend } from "../state/store";

/** Plain words for what a mod's code may do (pack.json `permissions`). */
export const PERMISSION_TEXT: Record<string, string> = {
  hook: "Hooks into the game's code",
  "memory.read": "Reads the game's memory",
  "memory.write": "Changes the game's memory",
  frame: "Runs code every frame",
  menu: "Adds its own in-game menu",
};

/** Plain words for what a mod does that players should know (pack.json `features`). */
export const FEATURE_TEXT: Record<string, string> = {
  menu: "Has an in-game menu",
  spawns: "Spawns people, vehicles or objects",
  playerState: "Changes your character (health, money, weapons, wanted level)",
  economy: "Changes prices or money in the game",
  network: "Connects to the internet on its own",
};

/**
 * What a mod says about itself in its pack.json, shown before installing and in the Garage. Older packs only have a
 * licence; packs made with schema 2 also say what their code may do and where their source is.
 */
export function WhatItDoes({ licence, permissions, features, source }: {
  licence?: string | undefined; permissions?: string[] | undefined; features?: string[] | Record<string, boolean> | undefined;
  source?: { repo: string; commit: string } | undefined;
}) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const on = Array.isArray(features) ? features : Object.entries(features ?? {}).filter(([, v]) => v).map(([k]) => k);
  const said = (permissions?.length ?? 0) > 0 || on.length > 0 || !!source;
  if (!licence && !said) return null;
  return (
    <section aria-label="What this mod does" className="what-it-does small">
      {said && <h3>What this mod does</h3>}
      {said && (
        <ul>
          {(permissions ?? []).map((p) => <li key={`p-${p}`}>{PERMISSION_TEXT[p] ?? p}</li>)}
          {on.map((f) => <li key={`f-${f}`} className={f === "network" ? "status-warn" : undefined}>{FEATURE_TEXT[f] ?? f}</li>)}
        </ul>
      )}
      <p className="muted">
        {licence && <>Licence <span className="mono">{licence}</span></>}
        {source && <>{licence && " · "}Source <button type="button" className="btn btn-s btn-ghost" onClick={() => void act(() => backend.system.openUrl(source.repo))}>{source.repo.replace(/^https:\/\//, "")}</button> at <span className="mono">{source.commit.slice(0, 8)}</span></>}
      </p>
    </section>
  );
}
