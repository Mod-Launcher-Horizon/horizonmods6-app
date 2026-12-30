import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import { TOUR_KEY } from "../components/Tour";
import { ChooseGameFolder, Cover, GameIcon } from "../components/ui";
import { IS_DESKTOP, WindowControls } from "../components/WindowControls";
import { FindSaves } from "../components/FindSaves";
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
  const [saves, setSaves] = useState("");
  useEffect(() => { backend.saves.get().then((s) => setSaves(s.dir), () => undefined); }, [backend]);
  const chooseSaves = async (found?: string) => {
    const dir = found ?? (await backend.system.pickFolder());
    if (!dir) return;
    const s = await act(async () => backend.saves.set(dir, (await backend.saves.get()).keep), "Save folder chosen");
    if (s) setSaves(s.dir);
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
                  <label key={i.id} className="row-card"><input type="radio" name="install" checked={game.activeId === i.id} onChange={() => void backend.game.selectInstall(i.id).then(refresh)} />
                    <GameIcon src={i.icon} size={40} /><span><strong>{i.store}</strong> build {i.build ?? "unknown"}<br /><span className="mono muted small">{i.path}</span></span></label>
                ))}
              </fieldset>
            ) : <p>We did not find the game. Choose its folder below, or continue and set it up later.</p>}
            <div className="row-end start"><button type="button" className="btn" onClick={() => void backend.game.rescan().then(refresh)}>Look again</button></div>
            <ChooseGameFolder />
            {game?.installs.length && game.atlas === "unknown-build" ? <p className="muted small">HorizonMods does not know this game build yet. Mods that contain code may not work until it does.</p> : null}
          </div>
        )}
        {step === 2 && (
          <div className="stack">
            <p>A mod can break a save. Choose the folder with your saves and HorizonMods copies it before every launch with mods, so you can go back.</p>
            <div className="row-end start"><button type="button" className="btn" onClick={() => void chooseSaves()}>{saves ? "Choose another folder" : "Choose save folder"}</button></div>
            {!saves && <FindSaves onChoose={chooseSaves} />}
            {saves ? <p className="status-ok">Copies are on for <span className="mono small">{saves}</span></p> : <p className="muted small">Not sure where they are? Skip this and choose it later in Settings.</p>}
          </div>
        )}
        {step === 3 && (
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
            : <><button type="button" className="btn" onClick={() => void finish(true)}>Show me around</button><button type="button" className="btn btn-primary" onClick={() => void finish(false)}>Finish</button></>}
        </div>
        </div>
      </div>
    </div>
    </div>
  );
}
