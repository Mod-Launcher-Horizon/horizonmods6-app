import { ChooseGameFolder, Confirm, GameIcon, Segmented, Switch } from "../components/ui";
import type { DeployMethod, GameInstall, NoticeLevel, Settings as S, UpdatePolicy } from "../ipc/contract";
import { useEffect, useState } from "react";
import { THEMES, applyTheme, getTheme, type Theme } from "../lib/theme";
import { useApp, useBackend } from "../state/store";
import { TOUR_EVENT } from "../components/Tour";
import { GamePorts } from "../components/GamePorts";
import { SavesSetting } from "../components/SavesSetting";
import { BirthGate } from "../components/BirthGate";

const SHORTCUTS = [["Ctrl+K", "Command palette"], ["Ctrl+,", "Settings"], ["F5", "Refresh"], ["Alt+Left / Alt+Right", "Back / forward"], ["Alt+Up / Alt+Down", "Move a row in Sequence"]];

export function Settings() {
  const settings = useApp((s) => s.settings);
  const update = useApp((s) => s.updateSettings);
  const game = useApp((s) => s.game);
  const age = useApp((s) => s.age);
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const refresh = useApp((s) => s.refresh);
  const [removing, setRemoving] = useState<GameInstall | null>(null);
  const setAge = useApp((s) => s.setAge);
  const toast = useApp((s) => s.toast);
  const member = useApp((s) => s.account.kind === "member");
  const [askBirth, setAskBirth] = useState(false);
  const [theme, setTheme] = useState<Theme>(getTheme);
  // Kept on the account, not on this PC. Null while signed out, and on a server that has no such setting yet.
  const [level, setLevel] = useState<NoticeLevel | null>(null);
  useEffect(() => {
    if (member) backend.catalog.noticeLevel().then((r) => setLevel(r.level), () => setLevel(null));
    else setLevel(null);
  }, [backend, member]);
  const choose = async (to: NoticeLevel) => {
    const r = await act(() => backend.catalog.noticeLevel(to));
    if (r) setLevel(r.level);
  };
  if (!settings) return null;
  const open = (url: string) => void act(() => backend.system.openUrl(url).then(() => true));
  const flag = (key: "nsfw" | "streamerMode", label: string, help: string, locked = false, change?: (v: boolean) => void, on = settings[key]) => (
    <label className="row-between setting"><span><strong>{label}</strong><br /><span className="muted small">{help}</span></span><Switch label={label} checked={on} disabled={locked} onChange={change ?? ((v) => void update({ [key]: v } as Partial<S>))} /></label>
  );
  // 18+ content: the date of birth is asked the first time someone turns it on, not at sign-in.
  const adultHelp = !member ? "Sign in to see mods marked 18+."
    : !age ? "Checking your account."
    : age.adult ? "Mods marked 18+. Hidden unless you opt in."
    : age.birthSet ? "Only for accounts aged 18 or older."
    : "Mods marked 18+. Turning this on asks for your month and year of birth, once.";
  const adultLocked = !member || !age || (age.birthSet && !age.adult);
  const setAdult = (on: boolean) => {
    if (on && age && !age.birthSet) setAskBirth(true);
    else void update({ nsfw: on });
  };
  const born = (a: NonNullable<typeof age>) => {
    setAskBirth(false);
    setAge(a);
    if (a.adult) void update({ nsfw: true });
    else toast("error", "Mods marked 18+ are only for people aged 18 and over.");
  };
  return (
    <div className="page settings">
      <h1>Settings</h1>
      <section className="stack card-section"><h2>Game</h2>
        <div className="setting stack-s">
          {game?.installs.map((i) => (
            <div key={i.id} className="row-card"><GameIcon src={i.icon} size={40} /><span className="grow"><strong>Game</strong> · {i.store}{i.id === game.activeId ? " · active" : ""}<br /><span className="mono muted small" style={{ overflowWrap: "anywhere" }}>{settings.streamerMode ? "hidden in streamer mode" : i.path}</span></span>
                {i.id !== game.activeId && <button type="button" className="btn btn-s" aria-label={`Use this one: ${i.store}`} onClick={() => void act(() => backend.game.selectInstall(i.id)).then(refresh)}>Use this one</button>}
                {i.store === "manual" && <button type="button" className="btn btn-s btn-ghost" onClick={() => setRemoving(i)}>Remove from the list</button>}
            </div>
          ))}
          {removing && (
            <Confirm title="Remove this game folder from the list?" confirmLabel="Remove" onConfirm={() => void act(() => backend.game.removeInstall(removing.id), "Removed from the list").then(refresh)} onClose={() => setRemoving(null)}>
              <p>The mods HorizonMods put in it are taken out first, and the loadouts made for it are deleted. The game itself stays where it is.</p>
              {!settings.streamerMode && <p className="mono small">{removing.path}</p>}
            </Confirm>
          )}
          {!game?.installs.length && <p className="muted">No game found yet.</p>}
          <div><ChooseGameFolder label={game?.installs.length ? "Add a game folder" : "Choose game folder"} /></div>
        </div>
        <div className="setting"><strong>Data folder</strong><br /><span className="mono muted small">{settings.streamerMode ? "hidden in streamer mode" : settings.dataDir}</span></div>
        <div className="setting"><strong>Deploy method</strong><br /><Segmented<DeployMethod> label="Deploy method" value={settings.deploy} onChange={(deploy) => void update({ deploy })} options={[{ id: "hardlink", label: "Hardlink" }, { id: "copy", label: "Copy" }]} />
          <span className="muted small" style={{ display: "block", marginTop: 8 }}>Hardlink is fast and uses no extra space. Copy takes more space, but nothing that changes a file in the game folder can then change the copy HorizonMods keeps. It applies from the next launch.</span></div>
      </section>
      <section className="stack card-section"><h2>Game ports</h2>
        <p className="muted small">A port lets the game run on this PC and starts it with your mods in place. Install one or several, and pick the one in use.</p>
        <GamePorts />
      </section>
      <section className="stack card-section"><h2>Saves</h2>
        <SavesSetting />
      </section>
      <section className="stack card-section"><h2>Appearance</h2>
        <div className="setting"><strong>Theme</strong><br /><Segmented<Theme> label="Theme" value={theme} onChange={(t) => { applyTheme(t, true); setTheme(t); }} options={THEMES.map((t) => ({ id: t.id, label: t.label }))} /></div>
      </section>
      <section className="stack card-section"><h2>Updates</h2>
        <label className="setting"><strong>Default mod update policy</strong><br />
          <select value={settings.updatePolicy} onChange={(e) => void update({ updatePolicy: e.target.value as UpdatePolicy })}>
            <option value="auto">Update automatically</option><option value="notify">Tell me</option><option value="never">Never</option>
          </select>
        </label>
      </section>
      <section className="stack card-section"><h2>Help</h2>
        <p className="muted small">A short guided tour of Home, Discover, Garage, Sequence and Launch.</p>
        <div><button type="button" className="btn" onClick={() => window.dispatchEvent(new Event(TOUR_EVENT))}>Show the tutorial</button></div>
        <p className="muted small">Something went wrong? Copy the details and paste them into your report. They hold the version, your system and the latest messages, without your home folder name.</p>
        <div><button type="button" className="btn" onClick={() => void act(async () => { await navigator.clipboard.writeText(await backend.system.report()); return true; }, "Details copied")}>Copy details for a report</button></div>
        <p className="muted small">Removing HorizonMods from this PC? On Windows the uninstaller takes the mods out of the game. On Linux use Reset to stock on Home first, or mod files stay in the game folder.</p>
      </section>
      <section className="stack card-section"><h2>Privacy and content</h2>
        <p className="muted small">No usage statistics or crash reports are sent. While you are signed in, the server gets how many minutes you played with each mod, which decides whether you can rate it. As a guest nothing is counted.</p>
        {/* The setting belongs to this PC, not to an account: it only shows as on for an account allowed to see 18+ mods. */}
        {flag("nsfw", "Show adult content in Discover", adultHelp, adultLocked, setAdult, settings.nsfw && !!age?.adult)}
        {askBirth && <BirthGate onDone={born} onCancel={() => setAskBirth(false)} />}
        {flag("streamerMode", "Streamer mode", "Hides paths and file names in the interface.")}
      </section>
      {level && (
        <section className="stack card-section"><h2>Notifications</h2>
          <Segmented label="Notifications about comments, likes and ratings" value={level} onChange={(v) => void choose(v)} options={[{ id: "all", label: "All" }, { id: "important", label: "Important only" }, { id: "off", label: "Off" }]} />
          <p className="muted small">{level === "all" ? "Replies, mentions, new comments on your mods, likes and ratings." : level === "important" ? "Only replies, mentions and new comments on your mods." : "Nothing about comments, likes or ratings."} Messages from the team always arrive.</p>
        </section>
      )}
      <section className="stack card-section"><h2>Keyboard</h2>
        <dl className="shortcuts">{SHORTCUTS.map(([k, d]) => <div key={k}><dt className="mono">{k}</dt><dd>{d}</dd></div>)}</dl>
      </section>
      <section className="stack card-section"><h2>Support HorizonMods</h2>
        <div className="support-us"><img src="/logo.png" width="56" height="56" alt="" />
          <p className="muted small">HorizonMods is free and made by volunteers. Donations pay for the domain, code signing and servers. They are voluntary and do not unlock anything.</p></div>
        <div className="row"><button type="button" className="btn" onClick={() => open("https://horizonmods.horizon-gateway.workers.dev/donate")}>Donate</button>
          <button type="button" className="btn btn-ghost" onClick={() => open("https://opencollective.com/horizonmods")}>See where the money goes</button></div>
      </section>
    </div>
  );
}
