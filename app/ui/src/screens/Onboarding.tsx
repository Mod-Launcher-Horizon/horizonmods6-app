import { useState } from "react";
import { useNavigate } from "react-router";
import { ChooseGameFolder, Cover, GameIcon, Segmented } from "../components/ui";
import { IS_DESKTOP, WindowControls } from "../components/WindowControls";
import type { DeployMethod } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";

const STEPS = ["Welcome", "Your game", "Deploy method", "Hooks", "How launching works"] as const;

export function Onboarding() {
  const backend = useBackend();
  const navigate = useNavigate();
  const { game, settings, account, update, refresh, act } = {
    game: useApp((s) => s.game), settings: useApp((s) => s.settings), account: useApp((s) => s.account), update: useApp((s) => s.updateSettings),
    refresh: useApp((s) => s.refresh), act: useApp((s) => s.act),
  };
  const [step, setStep] = useState(0);
  const finish = async () => { await update({ onboarded: true }); navigate("/"); };

  return (
    <div className="onboard-shell">
      <div className="onboard-bar" data-tauri-drag-region>
        <span className="brand" data-tauri-drag-region><span>Horizon<b>Mods</b></span></span>
        {IS_DESKTOP && <WindowControls />}
      </div>
    <div className="onboard">
      <div className="onboard-card">
        <Cover ident={`horizonmods/step-${step}`} size="panel" />
        <div className="onboard-body">
        <div className="steps" aria-hidden="true">{STEPS.map((_, i) => <i key={i} className={i <= step ? "on" : ""} />)}</div>
        <p className="mono muted small" aria-live="polite">Step {step + 1} of {STEPS.length}</p>
        <h1>{STEPS[step]}</h1>
        {step === 0 && (
          <div className="stack">
            <p>HorizonMods installs mods for your game and always keeps your original files safe. You do not need an account.</p>
            {account.kind === "guest"
              ? <button type="button" className="btn" onClick={() => void act(() => backend.account.signIn()).then(refresh)}>Sign in (optional)</button>
              : <p className="status-ok">Signed in as {account.handle}.</p>}
          </div>
        )}
        {step === 1 && (
          <div className="stack">
            {game?.installs.length ? (
              <fieldset className="stack-s"><legend className="sr-only">Game installation</legend>
                {game.installs.map((i) => (
                  <label key={i.id} className="row-card"><input type="radio" name="install" checked={game.activeId === i.id} onChange={() => void backend.game.selectInstall(i.id).then(refresh)} />
                    <GameIcon src={i.icon} size={40} /><span><strong>{i.store}</strong> build {i.build ?? "unknown"}<br /><span className="mono muted small">{i.path}</span></span></label>
                ))}
              </fieldset>
            ) : <p>We did not find the game. Pick its .exe file below, or continue and set it up later.</p>}
            <div className="row-end start"><button type="button" className="btn" onClick={() => void backend.game.rescan().then(refresh)}>Look again</button></div>
            <ChooseGameFolder />
          </div>
        )}
        {step === 2 && settings && (
          <div className="stack">
            <p>How mod files get into the game folder.</p>
            <Segmented<DeployMethod> label="Deploy method" value={settings.deploy} onChange={(deploy) => void update({ deploy })} options={[{ id: "hardlink", label: "Hardlink" }, { id: "copy", label: "Copy" }]} />
            <p className="muted small">Hardlink is fast and uses no extra space; on another drive it copies by itself. Copy always takes more space, but keeps the files HorizonMods stores separate from the ones in the game folder.</p>
          </div>
        )}
        {step === 3 && (
          <div className="stack">
            <p>Some mods need a loader (a hook) to run. For your build the Atlas lists:</p>
            {game?.hooks.length ? <ul>{game.hooks.map((h) => <li key={h} className="mono">{h}</li>)}</ul> : <p className="muted">{game?.installs.length ? (game.atlas === "unknown-build" ? "HorizonMods does not know this game build yet, so it cannot say which hooks it needs. Mods that contain code may not work until it does." : "No hooks are needed for this build.") : "No game found yet, so there is nothing to list. Pick your game folder in Settings."}</p>}
            <p className="muted small">Hook packs install like any other mod from Discover.</p>
          </div>
        )}
        {step === 4 && (
          <dl className="stack">
            <div><dt><strong>Launch</strong></dt><dd>Applies your enabled mods, checks the files, then starts the game.</dd></div>
            <div><dt><strong>Launch stock</strong></dt><dd>Puts every original file back first, then starts the game without mods.</dd></div>
            <div><dt><strong>Safe launch</strong></dt><dd>If the game crashes, turns mods off in halves to find the one that broke it.</dd></div>
            <div><dt><strong>Reset to stock</strong></dt><dd>An emergency button that restores the original files. Always one click away.</dd></div>
          </dl>
        )}
        <div className="row-end">
          {step > 0 && <button type="button" className="btn btn-ghost" onClick={() => setStep(step - 1)}>Back</button>}
          {step < STEPS.length - 1
            ? <button type="button" className="btn btn-primary" onClick={() => setStep(step + 1)}>Next</button>
            : <button type="button" className="btn btn-primary" onClick={() => void finish()}>Finish</button>}
        </div>
        </div>
      </div>
    </div>
    </div>
  );
}
