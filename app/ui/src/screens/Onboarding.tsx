import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import { TOUR_KEY } from "../components/Tour";
import { ChooseGameFolder, Cover, GameIcon } from "../components/ui";
import { IS_DESKTOP, WindowControls } from "../components/WindowControls";
import { FindSaves } from "../components/FindSaves";
import { SavesDrop, SavesFound } from "../components/SaveFound";
import { Toasts } from "../components/Toasts";
import type { Saves } from "../ipc/contract";
import { formatBytes } from "../lib/status";
import { useApp, useBackend } from "../state/store";

const STEPS = ["Welcome", "Your game", "Your saves", "How launching works"] as const;

export function Onboarding() {
  const backend = useBackend();
  const navigate = useNavigate();
  const { game, account, update, refresh, act } = {
    game: useApp((s) => s.game), account: useApp((s) => s.account), update: useApp((s) => s.updateSettings),
    refresh: useApp((s) => s.refresh), act: useApp((s) => s.act),
  };
  const [step, setStep] = useState(0);
  const [saves, setSaves] = useState<Saves | null>(null);
  useEffect(() => { backend.saves.get().then(setSaves, () => undefined); }, [backend]);
  const chooseSaves = async (found?: string) => {
    const dir = found ?? (await backend.system.pickFolder());
    if (!dir) return;
    const s = await act(() => backend.saves.protect(dir), "Save folder chosen");
    if (s) setSaves(s);
  };
  // the tour is offered here instead of starting by itself on top of the first screen
  const finish = async (tour: boolean) => { if (!tour) globalThis.localStorage?.setItem(TOUR_KEY, "1"); await update({ onboarded: true }); navigate("/"); };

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
            <p className="muted small">Mods in Discover are scanned for viruses and approved by a moderator first. We are people and can make mistakes: a virus or another problem may slip past us. We try to deal with everything as soon as we can. HorizonMods is an unofficial project made by volunteers.</p>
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
                  <label key={i.id} className="row-card"><input type="radio" name="install" checked={game.activeId === i.id} onChange={() => void act(() => backend.game.selectInstall(i.id)).then(refresh)} />
                    <GameIcon src={i.icon} size={40} /><span><strong>{i.store}</strong> build {i.build ?? "unknown"}<br /><span className="mono muted small">{i.path}</span></span></label>
                ))}
              </fieldset>
            ) : <p>We did not find the game. Choose its folder below, or continue and set it up later.</p>}
            <div className="row-end start"><button type="button" className="btn" onClick={() => void act(() => backend.game.rescan()).then(refresh)}>Look again</button></div>
            <ChooseGameFolder />
            {game?.installs.some((i) => i.id === game.activeId && (i.needsLauncher ?? i.consoleBuild)) && <p className="note note-info" role="note">This copy of the game does not start by itself on this PC. You need a game port or your own launcher: after setup, Home offers a port with one button.</p>}
            {!game?.installs.length && <p className="muted small">Look for the folder that holds the game’s program. Steam keeps games under steamapps/common, Epic under the folder you chose when you installed it.</p>}
            {game?.installs.length && game.atlas === "unknown-build" ? <p className="muted small">HorizonMods does not know this game build yet. Mods that contain code may not work until it does.</p> : null}
          </div>
        )}
        {step === 2 && (
          <div className="stack">
            <p>Your progress stays where it is: the game reads the same folder whether you play with mods or without. A mod can break a save, so HorizonMods makes a copy now and before every launch with mods.</p>
            {saves?.dir ? (
              <p className="status-ok" role="status">Copies are on for <span className="mono small">{saves.dir}</span>
                {saves.snapshots[0] && <><br /><span className="small">Latest copy: {saves.snapshots[0].files} files, {formatBytes(saves.snapshots[0].bytes)}.</span></>}</p>
            ) : <><SavesFound onProtect={(d) => void chooseSaves(d)} /><FindSaves onChoose={chooseSaves} /></>}
            <div className="row-end start"><button type="button" className="btn" onClick={() => void chooseSaves()}>{saves?.dir ? "Choose another folder" : "Choose save folder"}</button></div>
            <SavesDrop onSaves={setSaves} onUseFolder={(d) => void chooseSaves(d)} />
            {!saves?.dir && <p className="muted small">You can also skip this and choose it later in Settings.</p>}
          </div>
        )}
        {step === 3 && (
          <dl className="stack">
            <div><dt><strong>Your first mod</strong></dt><dd>Open Discover and press Get on a mod, check that it is turned on in the Garage, then launch.</dd></div>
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
            : <><button type="button" className="btn" onClick={() => void finish(true)}>Show me around</button><button type="button" className="btn btn-primary" onClick={() => void finish(false)}>Finish</button></>}
        </div>
        </div>
      </div>
    </div>
    <Toasts />
    </div>
  );
}
