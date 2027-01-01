import { Words } from "../components/Words";
import { ChooseGameFolder, Confirm, GameIcon, Segmented, Switch } from "../components/ui";
import type { DeployMethod, GameInstall, NoticeLevel, Settings as S, UpdatePolicy } from "../ipc/contract";
import { useEffect, useRef, useState } from "react";
import { useSearchParams } from "react-router";
import { NEW_ISSUE } from "../lib/issue";
import { SIZES, THEMES, applyTextSize, applyTheme, getTextSize, getTheme, type Theme } from "../lib/theme";
import { useInk } from "../lib/motion";
import { useApp, useBackend } from "../state/store";
import { TOUR_EVENT } from "../components/Tour";
import { GamePorts } from "../components/GamePorts";
import { SavesSetting } from "../components/SavesSetting";
import { BirthGate } from "../components/BirthGate";

const SITE = "https://horizonmods.horizon-gateway.workers.dev";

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
  const online = useApp((s) => s.online);
  const [askBirth, setAskBirth] = useState(false);
  // The account was asked about at the start, maybe before there was a connection: asked again here, and when it is back.
  const [ageFailed, setAgeFailed] = useState(false);
  const ageUnknown = member && age === null;
  useEffect(() => {
    if (!ageUnknown) return setAgeFailed(false);
    let live = true;
    backend.account.age().then((a) => { if (live) setAge(a); }, () => { if (live) setAgeFailed(true); });
    return () => { live = false; };
  }, [backend, ageUnknown, online, setAge]);
  const [theme, setTheme] = useState<Theme>(getTheme);
  const [size, setSize] = useState(getTextSize);
  const [startsWithPc, setStartsWithPc] = useState(false);
  useEffect(() => { void backend.system.autostart().then(setStartsWithPc, () => undefined); }, [backend]);
  const startWithPc = (on: boolean) => void act(async () => { await backend.system.setAutostart(on); return true; }).then((ok) => { if (ok) setStartsWithPc(on); });
  // Kept on the account, not on this PC. Null while signed out, and on a server that has no such setting yet.
  const [level, setLevel] = useState<NoticeLevel | null>(null);
  useEffect(() => {
    if (member) backend.catalog.noticeLevel().then((r) => setLevel(r.level), () => undefined);
    else setLevel(null);
  }, [backend, member, online]);
  const choose = async (to: NoticeLevel) => {
    const r = await act(() => backend.catalog.noticeLevel(to));
    if (r) setLevel(r.level);
  };
  const [params, setParams] = useSearchParams();
  const asked = params.get("section");
  const [here, setHere] = useState<string>("game");
  const page = useRef<HTMLDivElement>(null);
  const nav = useRef<HTMLElement>(null);
  useInk(nav, "[aria-current]");
  const ready = !!settings;
  const show = (id: string) => page.current?.querySelector<HTMLElement>(`#set-${id}`)?.scrollIntoView?.({ block: "start" });
  // a link may name the section; what loads above it moves it, so look once more
  useEffect(() => {
    if (!ready || !asked) return;
    setHere(asked);
    show(asked);
    const t = setTimeout(() => show(asked), 300);
    return () => clearTimeout(t);
  }, [ready]); // eslint-disable-line react-hooks/exhaustive-deps -- once, when the page is there
  // the list marks the section being read
  useEffect(() => {
    const main = page.current?.closest("main");
    if (!main) return;
    const look = () => {
      if (!page.current) return; // a last scroll can come after the page is gone
      const all = [...page.current.querySelectorAll<HTMLElement>("section[id^=set-]")];
      const line = main.getBoundingClientRect().top + 80;
      const end = main.scrollTop > 0 && main.scrollTop + main.clientHeight >= main.scrollHeight - 2;
      const at = end ? all.at(-1) : all.filter((s) => s.getBoundingClientRect().top <= line).at(-1) ?? all[0];
      if (at) setHere(at.id.slice(4));
    };
    main.addEventListener("scroll", look, { passive: true });
    return () => main.removeEventListener("scroll", look);
  }, [ready]);
  if (!settings) return null;
  const sections: [string, string][] = [["game", "Game"], ["ports", "Game ports"], ["saves", "Saves"], ["background", "Background"], ["appearance", "Appearance"], ["updates", "Updates"], ["privacy", "Privacy and content"], ...(level ? [["notifications", "Notifications"] as [string, string]] : []), ["help", "Help"], ["keyboard", "Keyboard"]];
  const jump = (id: string) => {
    setHere(id);
    setParams({ section: id }, { replace: true });
    show(id);
    page.current?.querySelector<HTMLElement>(`#set-${id} h2`)?.focus({ preventScroll: true });
  };
  const head = (id: string, title: string) => <h2 id={`set-${id}-h`} tabIndex={-1}>{title}</h2>;
  const flag = (key: "nsfw" | "streamerMode" | "background", label: string, help: string, locked = false, change?: (v: boolean) => void, on = settings[key]) => (
    <label className="row-between setting"><span><strong>{label}</strong><br /><span className="muted small" id={`set-${key}-help`}>{help}</span></span><Switch describedBy={`set-${key}-help`} label={label} checked={!!on} disabled={locked} onChange={change ?? ((v) => void update({ [key]: v } as Partial<S>))} /></label>
  );
  // 18+ content: the date of birth is asked the first time someone turns it on, not at sign-in.
  const adultHelp = !member ? "Sign in to see mods marked 18+."
    : !age ? (ageFailed ? "Your account could not be checked, so this can't be changed right now." : "Checking your account.")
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
    <div className="page settings" ref={page}>
      <h1>Settings</h1>
      <nav ref={nav} className="set-nav" aria-label="Settings sections">
        {sections.map(([id, title]) => <button key={id} type="button" aria-current={here === id ? "true" : undefined} onClick={() => jump(id)}>{title}</button>)}
      </nav>
      <div className="set-body">
      <section id="set-game" aria-labelledby="set-game-h" className="stack card-section">{head("game", "Game")}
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
      <section id="set-ports" aria-labelledby="set-ports-h" className="stack card-section">{head("ports", "Game ports")}
        <p className="muted small">A port lets the game run on this PC and starts it with your mods in place. Install one or several, and pick the one in use.</p>
        <GamePorts />
      </section>
      <section id="set-saves" aria-labelledby="set-saves-h" className="stack card-section">{head("saves", "Saves")}
        <SavesSetting />
      </section>
      <section id="set-background" aria-labelledby="set-background-h" className="stack card-section">{head("background", "Background")}
        {flag("background", "Keep running in the background", "Closing the window leaves an icon in the tray, and new replies, comments and releases show as system notifications while you are signed in. Quit from the tray icon; where the desktop shows no tray, open the launcher again, or press Quit HorizonMods below.")}
        <label className="row-between setting"><span><strong>Start with the computer</strong><br /><span className="muted small" id="set-autostart-help">Starts without a window when the setting above is on.</span></span><Switch describedBy="set-autostart-help" label="Start with the computer" checked={startsWithPc} onChange={startWithPc} /></label>
        <div><button type="button" className="btn btn-ghost" onClick={() => void act(() => backend.system.quit())}>Quit HorizonMods</button></div>
      </section>
      <section id="set-appearance" aria-labelledby="set-appearance-h" className="stack card-section">{head("appearance", "Appearance")}
        <div className="setting"><strong>Theme</strong><br /><Segmented<Theme> label="Theme" value={theme} onChange={(t) => { applyTheme(t, true); setTheme(t); }} options={THEMES.map((t) => ({ id: t.id, label: t.label }))} /></div>
        <label className="setting"><strong>Text size</strong><br />
          <select value={size} onChange={(e) => { const n = Number(e.target.value); setSize(n); applyTextSize(n); }}>{SIZES.map((n) => <option key={n} value={n}>{n}%</option>)}</select>
        </label>
      </section>
      <section id="set-updates" aria-labelledby="set-updates-h" className="stack card-section">{head("updates", "Updates")}
        <label className="setting"><strong>Default mod update policy</strong><br />
          <select value={settings.updatePolicy} onChange={(e) => void update({ updatePolicy: e.target.value as UpdatePolicy })}>
            <option value="auto">Update automatically</option><option value="notify">Tell me</option><option value="never">Never</option>
          </select>
        </label>
      </section>
      <section id="set-privacy" aria-labelledby="set-privacy-h" className="stack card-section">{head("privacy", "Privacy and content")}
        <p className="muted small">No usage statistics or crash reports are sent. While you are signed in, the server gets how many minutes you played with each mod, which decides whether you can rate it. As a guest nothing is counted.</p>
        {/* The setting belongs to this PC, not to an account: it only shows as on for an account allowed to see 18+ mods. */}
        {flag("nsfw", "Show adult content in Discover", adultHelp, adultLocked, setAdult, settings.nsfw && !!age?.adult)}
        {ageFailed && <div><button type="button" className="btn btn-s" onClick={() => void act(() => backend.account.age()).then((a) => a && setAge(a))}>Check my account again</button></div>}
        {askBirth && <BirthGate onDone={born} onCancel={() => setAskBirth(false)} />}
        {flag("streamerMode", "Streamer mode", "Hides paths and file names in the interface.")}
      </section>
      {level && (
        <section id="set-notifications" aria-labelledby="set-notifications-h" className="stack card-section">{head("notifications", "Notifications")}
          <Segmented label="Notifications about comments, likes and ratings" value={level} onChange={(v) => void choose(v)} options={[{ id: "all", label: "All" }, { id: "important", label: "Important only" }, { id: "off", label: "Off" }]} />
          <p className="muted small">{level === "all" ? "Replies, mentions, new comments on your mods, likes and ratings." : level === "important" ? "Only replies, mentions and new comments on your mods." : "Nothing about comments, likes or ratings."} Messages from the team always arrive.</p>
        </section>
      )}
      <section id="set-help" aria-labelledby="set-help-h" className="stack card-section">{head("help", "Help")}
        <p className="muted small">A short guided tour of Home, Discover, Garage, Sequence and Launch.</p>
        <div><button type="button" className="btn" onClick={() => window.dispatchEvent(new Event(TOUR_EVENT))}>Show the tutorial</button></div>
        <Words />
        <p className="muted small">Something went wrong? Copy the details and paste them into your report. They hold the version, your system, the names of the mods switched on (18+ ones too) and the latest messages, without your home folder name. Read them before you post them.</p>
        <div><button type="button" className="btn" onClick={() => void act(async () => { await navigator.clipboard.writeText(await backend.system.report()); return true; }, "Details copied")}>Copy details for a report</button></div>
        <p className="muted small">
          <button type="button" className="linkish" onClick={() => void act(() => backend.system.openUrl(NEW_ISSUE))}>Report a problem with the launcher</button> (needs a GitHub account) · <button type="button" className="linkish" onClick={() => void act(() => backend.system.openUrl(`${SITE}/legal`))}>Terms and privacy</button>
        </p>
        <p className="muted small">Removing HorizonMods from this PC? On Windows the uninstaller takes the mods out of the game. On Linux use Reset to stock on Home first, or mod files stay in the game folder, and use Export my saves under Saves: removing the app cannot ask you. Your game’s own saves are never removed.</p>
      </section>
      <section id="set-keyboard" aria-labelledby="set-keyboard-h" className="stack card-section">{head("keyboard", "Keyboard")}
        <dl className="shortcuts">{SHORTCUTS.map(([k, d]) => <div key={k}><dt className="mono">{k}</dt><dd>{d}</dd></div>)}</dl>
      </section>
      </div>
    </div>
  );
}
