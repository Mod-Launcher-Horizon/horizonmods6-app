import { TroubleActions } from "../components/LaunchTrouble";
import { useChanged } from "../lib/motion";
import { Link, useNavigate } from "react-router";
import { useEffect, useState } from "react";
import { LAUNCH_LABEL } from "../components/Shell";
import { PORTS_EVENT } from "../components/GamePorts";
import { LAUNCHER_EVENT } from "../components/LauncherSetting";
import { ChooseGameFolder, Cover, Modal, OrbitRing, Segmented, Status, Switch } from "../components/ui";
import type { ApplyPreview, LaunchMode } from "../ipc/contract";
import { SinceLastVisit } from "../components/SinceLastVisit";
import { horizonSegments } from "../lib/sequence";
import { lacks } from "../lib/needs";
import { useOpenClashes } from "../lib/settled";
import { modStatus } from "../lib/status";
import { FindSaves } from "../components/FindSaves";
import { useApp, useBackend } from "../state/store";

/** "bisecting" is not one of them: a Safe launch round is over then, and the next one starts with this same button. */
const BUSY = ["applying", "verifying", "starting"];
/** How full the Launch button is at each step. */
const LAUNCH_AT: Record<string, number> = { applying: 33, verifying: 66, starting: 92 };
const ORBIT: Record<string, number> = { applying: 0.25, verifying: 0.55, starting: 0.85, running: 1 };

const OFFER_KEY = "hz.portOfferDismissed";

/** A game port the person already installed themselves, found on this PC: offered once at start, so they do not have to look in Settings. */
function FoundPort({ onUsed, onShown }: { onUsed(): void; onShown(shown: boolean): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [found, setFound] = useState<{ name: string; url: string; path: string } | null>(null);
  useEffect(() => {
    let live = true;
    void (async () => {
      const dismissed: string[] = JSON.parse(localStorage.getItem(OFFER_KEY) ?? "[]");
      for (const p of (await backend.ports.list()).items.filter((i) => i.installable && !dismissed.includes(i.url))) {
        const path = await backend.ports.detect(p.url);
        if (path) { if (live) { setFound({ name: p.name, url: p.url, path }); onShown(true); } return; }
      }
    })().catch(() => undefined);
    return () => { live = false; };
  }, [backend, onShown]);
  if (!found) return null;
  const later = () => { localStorage.setItem(OFFER_KEY, JSON.stringify([...JSON.parse(localStorage.getItem(OFFER_KEY) ?? "[]"), found.url])); setFound(null); onShown(false); };
  return (
    <section className="notice" aria-label="Port found">
      <strong>Found {found.name} on this PC</strong>
      <p className="muted small">It is at <code>{found.path}</code>. Use it to start the game, where it is: its settings and saves stay untouched.</p>
      <div className="row">
        <button type="button" className="btn btn-primary" onClick={() => void act(() => backend.ports.useExisting(found.name, found.url, found.path), `${found.name} is set as your launcher`).then((r) => { if (r) { setFound(null); onShown(false); onUsed(); } })}>Use {found.name}</button>
        <button type="button" className="btn" onClick={later}>Not now</button>
      </div>
    </section>
  );
}

const SEGMENTS = [["ok", "fine"], ["clash", "in a conflict"], ["warn", "to check"], ["off", "off"]] as const;

const SAVES_KEY = "hz.saves-later";
/** Shown until a save folder is chosen or the person says no. A port that names its save folder switches copies on by itself. */
function SavesReminder() {
  const backend = useBackend();
  const [off, setOff] = useState(false);
  const act = useApp((s) => s.act);
  const choose = async (found?: string) => {
    const dir = found ?? (await backend.system.pickFolder());
    if (dir && (await act(() => backend.saves.protect(dir), "Save folder chosen"))) setOff(false);
  };
  useEffect(() => {
    if (globalThis.localStorage?.getItem(SAVES_KEY)) return;
    let live = true;
    backend.saves.get().then((s) => { if (live) setOff(s.dir === ""); }, () => undefined);
    return () => { live = false; };
  }, [backend]);
  if (!off) return null;
  return (
    <section className="notice save-ask" aria-label="Save copies">
      <FindSaves onChoose={choose}
        lead={<><strong>Your saves are not copied yet.</strong>
          <p className="muted small">A mod can break a save. Choose your save folder and HorizonMods copies it before every launch with mods.</p></>}
        actions={<><button type="button" className="btn btn-s" onClick={() => void choose()}>Choose save folder</button>
          <button type="button" className="btn btn-s btn-ghost" onClick={() => { globalThis.localStorage?.setItem(SAVES_KEY, "1"); setOff(false); }}>No, thanks</button></>} />
    </section>
  );
}

export function LoadHorizon() {
  const { mods, sequence } = { mods: useApp((s) => s.mods), sequence: useApp((s) => s.sequence) };
  const clashes = useOpenClashes();
  const segs = horizonSegments(sequence.order, mods, clashes);
  const legend = SEGMENTS.map(([k, label]) => ({ k, text: `${segs.filter((s) => s === k).length} ${label}` })).filter((l) => !l.text.startsWith("0 "));
  return (
    <section aria-label="Your loadout">
      <div className="row-between"><strong className="display">Your loadout</strong><span className="muted small">one block per mod, in load order</span></div>
      <div className="horizon" role="img" aria-label={`Loadout health: ${legend.map((l) => l.text).join(", ") || "no mods"}`}>
        {segs.length ? segs.map((s, i) => <span key={sequence.order[i]} className={`seg seg-${s}`} />) : Array.from({ length: 12 }, (_, i) => <span key={i} className="seg seg-off seg-idle" />)}
      </div>
      <div className="seg-legend" aria-hidden="true">{legend.map((l) => <span key={l.k}><i className={`seg-${l.k}`} />{l.text}</span>)}</div>
    </section>
  );
}

export function Home() {
  const backend = useBackend();
  const navigate = useNavigate();
  const act = useApp((s) => s.act);
  const refresh = useApp((s) => s.refresh);
  const empty = useApp((s) => s.mods.length === 0);
  // development builds start with demo mods once, so the lists are never blank while designing
  useEffect(() => {
    if (!import.meta.env.DEV || !empty || localStorage.getItem("hz.demoSeeded")) return;
    localStorage.setItem("hz.demoSeeded", "1");
    void backend.library.demoSeed().then(refresh);
  }, [backend, empty, refresh]);
  const { game, mods, sequence, loadouts, launch, selected, select, launchGame, setEnabled, resetToStock } = {
    game: useApp((s) => s.game), mods: useApp((s) => s.mods), sequence: useApp((s) => s.sequence), loadouts: useApp((s) => s.loadouts),
    launch: useApp((s) => s.launch), selected: useApp((s) => s.selected), select: useApp((s) => s.select), launchGame: useApp((s) => s.launchGame),
    setEnabled: useApp((s) => s.setEnabled), resetToStock: useApp((s) => s.resetToStock),
  };
  const [mode, setMode] = useState<LaunchMode>("modded");
  const [hero, setHero] = useState<string | null>(null);
  const [preview, setPreview] = useState<ApplyPreview | null>(null);
  const install = game?.installs.find((i) => i.id === game.activeId);
  useEffect(() => {
    let live = true;
    setHero(null);
    if (install) void backend.game.hero().then((h) => live && setHero(h)).catch(() => undefined);
    return () => { live = false; };
  }, [backend, install?.id]);
  // the Xbox Series build cannot start by itself: point the person to ports before they hit the Windows errors
  const [launcherSet, setLauncherSet] = useState(true);
  const [custom, setCustom] = useState(false); // something else starts the game, so a crash may look like a normal exit
  const [asking, setAsking] = useState<"crash?" | "crashed" | null>(null);
  const played = useApp((s) => s.modsPlayed);
  const answered = useApp((s) => s.answeredCrash);
  useEffect(() => {
    if (custom && played) { setAsking("crash?"); answered(); }
    else if (launch.phase !== "idle") setAsking(null);
  }, [custom, played, launch.phase, answered]);
  const [portOffered, setPortOffered] = useState(false); // a port found on the PC is on offer, so "install a port" would only confuse
  useEffect(() => {
    const look = () => void backend.launcher.get().then((l) => { setLauncherSet(l.exe !== ""); setCustom(l.exe !== ""); }, () => undefined);
    look();
    window.addEventListener(LAUNCHER_EVENT, look);
    return () => window.removeEventListener(LAUNCHER_EVENT, look);
  }, [backend, install?.id]);
  const needsPort = !!(install?.needsLauncher ?? install?.consoleBuild) && !launcherSet && !mods.some((m) => m.enabled && m.startsGame);
  const active = loadouts.find((l) => l.active);
  const on = mods.filter((m) => m.enabled).length;
  const code = mods.filter((m) => m.enabled && m.nativeCode).map((m) => m.title);
  const open = useOpenClashes();
  const flagged = new Set(open.flatMap((c) => c.idents));
  const titleOf = (id: string) => mods.find((m) => m.ident === id)?.title ?? id;
  const suspect = mods.find((m) => m.ident === launch.suspect);
  const busy = BUSY.includes(launch.phase);
  const started = useChanged(launch.phase, (was, now) => now === "running" && was !== "idle");
  const running = game?.running ?? false;
  const waiting = mods.map((m) => ({ m, why: lacks(m, mods) })).filter((x) => x.why.length > 0);
  const stale = mods.filter((m) => m.enabled && (m.compat === "needs-update" || m.compat === "incompatible")).length;
  const broken = mods.filter((m) => m.enabled && (m.damaged || m.codeChanged)).length;
  const toCheck = mode === "stock" ? [] : [waiting.length > 0 ? `${waiting.length} ${waiting.length === 1 ? "mod is" : "mods are"} missing something` : "", broken > 0 ? `${broken} ${broken === 1 ? "mod is" : "mods are"} damaged or ${broken === 1 ? "has" : "have"} changed files` : "", open.length > 0 ? `${open.length} conflict${open.length === 1 ? "" : "s"}` : "", stale > 0 ? `${stale} ${stale === 1 ? "mod needs" : "mods need"} an update` : ""].filter(Boolean);
  // the strip below counts more than these warnings (a mod for an unknown game build), and the two must not disagree
  const calm = toCheck.length === 0 && (mode === "stock" || horizonSegments(sequence.order, mods, open).every((s) => s === "ok" || s === "off"));
  const nothingOn = !!install && !running && on === 0 && mode !== "stock";
  const title = running ? "Game is running" : !install ? "No game found" : ((waiting.length > 0 || mods.some((m) => m.enabled && (m.codeChanged || m.damaged))) && mode !== "stock") || needsPort ? "Not ready yet" : nothingOn ? "No mods on" : toCheck.length > 0 ? "Ready, with warnings" : "Ready to drive";

  const trouble = <TroubleActions disabled={busy || running || !install} findBroken={() => { setAsking(null); setMode("safe"); void launchGame("safe"); }} playStock={() => { setAsking(null); setMode("stock"); void launchGame("stock"); }} />;

  return (
    <div className="home">
      <div className="home-main">
        {needsPort && <FoundPort onUsed={() => setLauncherSet(true)} onShown={setPortOffered} />}
        {needsPort && !portOffered && (
          <section className="notice" aria-label="Port needed">
            <strong>{install?.consoleBuild ? "This is the Xbox Series build of the game." : "The game is a Windows program, so Linux needs something to run it."}</strong>
            <p className="muted small">It does not start by itself. {install?.consoleBuild ? "" : "Wine or a Proton wrapper works as a launcher. "}Install a game port that matches your graphics card, or set your own launcher in Settings.</p>
            <button type="button" className="btn" onClick={() => window.dispatchEvent(new Event(PORTS_EVENT))}>Install a game port</button>
          </section>
        )}
        <section className={hero ? "hero has-art" : "hero"} aria-label="Game status">
          {hero && <div className="hero-art" style={{ backgroundImage: `url(${hero})` }} aria-hidden="true" />}
          <div className="hero-text">
            <span className="hero-game">{install && <OrbitRing value={ORBIT[launch.phase] ?? null} size={76}><img className="game-icon" src="/logo.png" width={48} height={48} alt="HorizonMods" /></OrbitRing>}<span className="mono muted small">{install ? "Game" : "Game · NOT DETECTED"}</span></span>
            <h1>{title}</h1>
            <span className="small">{active ? `Loadout “${active.name}” · ` : ""}{on} {on === 1 ? "mod" : "mods"} on{calm ? " · nothing to check" : ""}</span>
            {install && !running && toCheck.length > 0 && <span className="small status-warn">Check before you play: {toCheck.join(" and ")}.</span>}
            {install && !running && game?.modsPlaced && <span className="small">Mod files are in the game folder and stay there when the game closes. Before you start the game from somewhere else without mods, use Reset to stock.</span>}
            {game?.drift && <span className="small status-warn">Game files changed outside HorizonMods. Launch will put your mods back in; settings you changed in a mod's text files stay.</span>}
            {install && !running && game && !game.modsPlaced && on > 0 && mode !== "stock" && <span className="small">The game folder has no mod files now. Launching puts your {on === 1 ? "mod" : `${on} mods`} in.</span>}
            {nothingOn && <span className="small">{mods.length > 0 ? <>No mods are on. Turn one on below, </> : <>You have no mods yet. </>}<Link to="/discover">{mods.length > 0 ? "find one in Discover" : "Find one in Discover"}</Link>, or choose Stock.</span>}
          </div>
          <div className="hero-actions">
            <button type="button" className={`btn btn-launch btn-lg${started > 0 ? " done" : ""}`} disabled={busy || running || !install || nothingOn} onClick={() => void launchGame(mode)}>{busy && <span className="btn-fill" style={{ width: `${LAUNCH_AT[launch.phase] ?? 0}%` }} aria-hidden="true" />}{started > 0 ? <><span className="copied-mark" aria-hidden="true">✓</span> Running</> : busy ? launch.message : LAUNCH_LABEL[mode]}</button>
            <Segmented<LaunchMode> label="Launch mode" value={mode} onChange={setMode} options={[{ id: "modded", label: "Modded" }, { id: "stock", label: "Stock" }, { id: "safe", label: "Safe" }]} />
            <span className="break" /><button type="button" className="btn" onClick={() => void act(() => backend.apply.preview(mode)).then((p) => p && setPreview(p))}>Preview changes</button>
            <button type="button" className="btn" disabled={running} onClick={() => void resetToStock()}>Reset to stock</button>
          </div>
        </section>
        <div role="status" className={(launch.phase === "running" || launch.phase === "idle") && launch.message ? "note note-info" : "sr-only"}>{launch.message}</div>
        {launch.phase === "failed" && launch.message && <div className="note note-warn"><strong>The last launch did not work.</strong><span>{launch.message}</span>{trouble}</div>}
        {asking === "crash?" && !running && <div className="note note-info" role="status"><strong>Did the game crash?</strong><span>It was started by your own launcher, so HorizonMods cannot always tell.</span>
          <span className="ws-row"><button type="button" className="btn btn-s" onClick={() => setAsking("crashed")}>Yes, it crashed</button><button type="button" className="btn btn-s btn-ghost" onClick={() => setAsking(null)}>No</button></span></div>}
        {asking === "crashed" && !running && <div className="note note-warn" role="note"><strong>Let’s find out why.</strong>{trouble}</div>}
        {mode === "safe" && !busy && !running && <p className="muted small">Safe launch finds the mod that makes the game crash. The first launch runs without any mods; launch Safe again to test your mods in groups. To play with your mods, choose Modded.</p>}
        {!install && <div className="note note-info"><strong>The game was not found.</strong><span>Pick the game's folder and HorizonMods finds the game files itself.</span><ChooseGameFolder /></div>}
        {install && game?.atlas === "unknown-build" && game.atlasIssuedAt && (
          <div className="note note-warn" role="note"><strong>HorizonMods does not know your game build{install.build ? ` (${install.build})` : ""} yet.</strong>
            <span>This is usual just after a game update. {code.length ? `These mods contain code made for another build and may crash the game until HorizonMods supports it: ${code.join(", ")}. Switch them off for now.` : "Mods that contain code may crash the game until it does."}</span></div>
        )}
        {install && waiting.map(({ m, why }) => (
          <div key={m.ident} className="note note-warn" role="note"><strong>{m.title} needs {why.join(" and ")}.</strong><span>The game cannot start with it until that is fixed.</span>
            <span className="ws-row">{m.needsOther?.length ? <Link className="btn btn-s" to="/updates">Look for updates</Link> : <button type="button" className="btn btn-s" onClick={() => void setEnabled(m.ident, true)}>Fix it</button>}
              <button type="button" className="btn btn-s btn-ghost" onClick={() => void setEnabled(m.ident, false)}>Turn {m.title} off</button></span></div>
        ))}
        {install && on > 0 && <SavesReminder />}
        <div className="home-band">
          <SinceLastVisit />
          <div className="home-card"><LoadHorizon />{open.length > 0 && <p className="small"><Link className="band-link" to="/sequence">Look at {open.length === 1 ? "the conflict" : `the ${open.length} conflicts`} in Sequence</Link></p>}</div>
        </div>
        {launch.phase === "bisecting" && launch.message && <div className={`note ${launch.suspect ? "note-warn" : "note-info"}`}>{launch.message}
          {suspect && (suspect.enabled
            ? <span className="ws-row"><button type="button" className="btn btn-s" disabled={running} onClick={() => void setEnabled(suspect.ident, false)}>Turn {suspect.title} off</button><Link className="btn btn-s btn-ghost" to="/updates">Look for updates</Link></span>
            : <span>{suspect.title} is off now.</span>)}</div>}
        <div className="sec-head"><h2>Your mods</h2><span className="muted small">{on} of {mods.length} on · <Link to="/garage">Manage in Garage</Link></span></div>
        <section aria-label="Library" className="table-wrap">
          <table className="list">
            <thead><tr><th>Mod</th><th className="col-type">Type</th><th>Version</th><th>Status</th><th>On</th></tr></thead>
            <tbody>
              {mods.map((m) => {
                const st = modStatus(m, flagged.has(m.ident), lacks(m, mods).length > 0);
                return (
                  <tr key={m.ident} className={selected === m.ident ? "sel" : ""}>
                    <td>
                      <button type="button" className="row-link" aria-pressed={selected === m.ident} onClick={() => { select(m.ident); navigate("/garage"); }} title="Show details in the Garage">
                        <Cover ident={m.ident} size="thumb" /><span><strong>{m.title}</strong><span className="muted small">{m.owner}</span></span>
                      </button>
                    </td>
                    <td className="col-type"><span className="pill">{m.topic}</span></td><td className="mono muted">{m.rev}</td><td><Status tone={st.tone}>{st.label}</Status></td>
                    <td><Switch label={`${m.title} on`} checked={m.enabled} disabled={running} onChange={(v) => void setEnabled(m.ident, v)} /></td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          {mods.length === 0 && (
            <div className="empty-list">
              <p className="muted">Your Garage is empty. Find something in <Link to="/discover">Discover</Link>.</p>
            </div>
          )}
        </section>
      </div>
      {preview && (
        <Modal title="What Launch will change" onClose={() => setPreview(null)}>
          <ul className="stack small">
            <li>{preview.filesToWrite} mod {preview.filesToWrite === 1 ? "file" : "files"} put into the game</li>
            {preview.filesToRestore > 0 && <li>{preview.filesToRestore} mod {preview.filesToRestore === 1 ? "file" : "files"} from last time taken out first, and any originals they replaced put back</li>}
            {preview.overwrites.map((o) => <li key={o.path} className="mono">{o.path}: {titleOf(o.to)} replaces {titleOf(o.from)}</li>)}
            {preview.warnings.map((w) => <li key={w} className="status-warn">{w}</li>)}
          </ul>
        </Modal>
      )}
    </div>
  );
}
