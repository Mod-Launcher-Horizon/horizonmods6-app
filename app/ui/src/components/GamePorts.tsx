import { useEffect, useState } from "react";
import type { FollowedPort, Port, PortInstalled, PortList, PortPlan } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";
import { InstalledPorts } from "./InstalledPorts";
import { Installing } from "./Installing";
import { LAUNCHER_EVENT, LauncherSetting } from "./LauncherSetting";
import { Confirm, Modal } from "./ui";

export const PORTS_EVENT = "hz:ports";

/**
 * Where ports are installed and managed. A port is what lets the game run on this PC and starts it with your mods in place.
 * Several can be installed; one is in use. Installed ports come first, then the ports that can be installed.
 */
export function GamePorts() {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const toast = useApp((s) => s.toast);
  const [ports, setPorts] = useState<PortList | null>(null);
  const [unlisted, setUnlisted] = useState(false);
  const [all, setAll] = useState(false);
  const [followed, setFollowed] = useState<FollowedPort[]>([]);
  const [version, setVersion] = useState(0);
  const [asking, setAsking] = useState<{ port: Port; plan: PortPlan } | null>(null);
  const [done, setDone] = useState<{ name: string; result: PortInstalled } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [installing, setInstalling] = useState<{ name: string; what: "download" | "unpack" | "build" } | null>(null);
  const [installedNames, setInstalledNames] = useState<string[]>([]);
  /** Copies of installable ports the person already has on the PC, found without starting anything. */
  const [found, setFound] = useState<Record<string, string>>({});
  const bump = () => setVersion((v) => v + 1);
  /** The launcher the person set themselves, when no port is in use: adding a port takes its place. */
  const [ownLauncher, setOwnLauncher] = useState("");
  useEffect(() => {
    void Promise.all([backend.launcher.get(), backend.ports.installed()]).then(([l, list]) => setOwnLauncher(list.some((p) => p.active) ? "" : l.exe), () => undefined);
  }, [backend, version]);
  useEffect(() => { backend.ports.followed().then(setFollowed, () => undefined); }, [backend]);
  const list = () => { setUnlisted(false); backend.ports.list().then(setPorts, () => setUnlisted(true)); };
  useEffect(list, [backend]); // eslint-disable-line react-hooks/exhaustive-deps -- list is new on every drawing
  useEffect(() => {
    for (const p of ports?.items ?? []) {
      if (p.installable && !installedNames.includes(p.name)) backend.ports.detect(p.url).then((path) => path && setFound((f) => ({ ...f, [p.url]: path })), () => undefined);
    }
  }, [backend, ports, installedNames]);
  const useMine = (p: Port, path: string | null) => void act(async () => {
    const chosen = path ?? await backend.system.pickFolder();
    return chosen ? await backend.ports.useExisting(p.name, p.url, chosen) : null;
  }).then((result) => { if (!result) return; toast("ok", `${p.name} is set as your launcher, from where it is`); setDone({ name: p.name, result }); bump(); });

  /** A core from a .zip or a folder. It names itself when its package says what it is; `name` is for one that does not. */
  const useCopy = (name: string, kind: "zip" | "folder") => void act(async () => {
    const path = kind === "zip" ? await backend.system.pickFile(["zip"]) : await backend.system.pickFolder();
    if (!path) return null;
    setInstalling({ name: name || "the core", what: "unpack" });
    try { return await backend.ports.useFolder(name, path); } finally { setInstalling(null); }
  }).then((result) => { if (!result) return; setDone({ name: result.name, result }); bump(); });

  return (
    <div className="stack">
      <InstalledPorts version={version} onList={(l) => { setInstalledNames(l.map((p) => p.name)); window.dispatchEvent(new Event(LAUNCHER_EVENT)); }} />
      {ownLauncher && <p className="note note-info" role="note"><span>You have set your own launcher (<code>{ownLauncher.split(/[\\/]/).pop()}</code>). A port you add here takes its place, and your own comes back when you remove the port.</span></p>}
      {ports && <PortsSection found={found} useMine={useMine} installed={installedNames} ports={ports} all={all} onAll={setAll} open={(u) => void act(() => backend.system.openUrl(u).then(() => true))} busy={busy} useCopy={(p, kind) => useCopy(p.name, kind)} install={(p) => { setBusy(p.url); void act(() => backend.ports.plan(p.url)).then((plan) => { if (plan) setAsking({ port: p, plan }); }).finally(() => setBusy(null)); }} followed={followed.map((f) => f.url)} toggle={async (p, on) => { const l = await act(() => (on ? backend.ports.follow(p.name, p.url) : backend.ports.unfollow(p.url)), on ? `Following ${p.name}` : `Stopped following ${p.name}`); if (l) setFollowed(l); }} />}
      {unlisted && <section className="fb" aria-label="Available ports"><h4>Available ports</h4><p className="small" role="alert">Could not read the list of ports. <button type="button" className="btn btn-s" onClick={list}>Try again</button></p></section>}
      {asking && (
        <Confirm title={`Install ${asking.port.name}?`} confirmLabel={asking.plan.verified ? "Install" : "Install without a check"} danger={!asking.plan.verified} onClose={() => setAsking(null)} onConfirm={() => {
          const { port: p, plan } = asking;
          setAsking(null);
          setBusy(p.url);
          setInstalling({ name: p.name, what: plan.source ? "build" : "download" });
          void act(() => backend.ports.install(p.name, p.url, !plan.verified), `${p.name} installed`).then((result) => {
            if (!result) return;
            setDone({ name: p.name, result });
            bump();
            backend.ports.followed().then(setFollowed, () => undefined);
          }).finally(() => { setBusy(null); setInstalling(null); });
        }}>
          {asking.plan.source ? (
            <>
              <p>HorizonMods will fetch {asking.port.name} through Radicle and run its own installer, which checks the release signature, builds the program from source on this PC and installs it under your user folder. Then it sets {asking.port.name} as your launcher.</p>
              <p>You need Radicle (signed in, with its node running), git, Rustup, a C compiler and glslang. If something is missing, you will be told what. The build can take a quarter of an hour or more; keep this window open.</p>
              <p>This is a program written by someone else and HorizonMods cannot check what it does. Continue only if you trust the author.</p>
            </>
          ) : (
            <>
            <p>HorizonMods will download {asking.plan.asset} ({Math.max(1, Math.round(asking.plan.size / 1_000_000))} MB, release {asking.plan.tag}) from the repository of {asking.port.name} by {asking.port.authors}, keep it in its own folder and set it as your launcher. It starts the game by itself, with your mods already in place.</p>
            {asking.plan.verified
              ? <p>The file will be checked against its published checksum, which proves it was not damaged or swapped on the way.</p>
              : <p><strong>This release has no checksum, so HorizonMods cannot check the file.</strong></p>}
            <p>This is a program written by someone else and HorizonMods cannot check what it does. Continue only if you trust the author. It may take a few minutes.</p>
            </>
          )}
        </Confirm>
      )}
      {done && <p className="small" role="status">{done.name} is installed and set as your launcher. {done.result.note || "Launch the game from HorizonMods; the port asks for the game folder the first time if it needs it."}</p>}
      {installing && <Installing name={installing.name} what={installing.what} />}
      <details className="setting">
        <summary>Use another core</summary>
        <p className="muted small">Any core that works with HorizonMods has a <code>horizon-core.json</code> in its folder. Choose the .zip it came in, or its unpacked folder. It is somebody else&apos;s program, so use only one you trust.</p>
        <div className="port-actions"><span className="port-main">
          <button type="button" className="btn btn-s" disabled={busy !== null || installing !== null} aria-label="Use the .zip of another core" onClick={() => useCopy("", "zip")}>Choose .zip</button>
          <button type="button" className="btn btn-s" disabled={busy !== null || installing !== null} aria-label="Use the folder of another core" onClick={() => useCopy("", "folder")}>Choose folder</button>
        </span></div>
      </details>
      <details className="setting">
        <summary>Use another program as the launcher</summary>
        <LauncherSetting onSaved={bump} />
      </details>
    </div>
  );
}

/** The same, in a window: opened from Home, from the first start after setup, and by the app's own event. */
export function GamePortsModal({ onClose }: { onClose(): void }) {
  return (
    <Modal title="Game ports" onClose={onClose} mid>
      <GamePorts />
      <div className="row-end"><button type="button" className="btn btn-ghost" onClick={onClose}>Close</button></div>
    </Modal>
  );
}


/** The game's PC ports as other people publish them. We show which cards each supports; opening one is the person's own choice. */
function PortsSection({ found, useMine, installed, ports, all, onAll, open, followed, toggle, install, useCopy, busy }: { found: Record<string, string>; useMine(p: Port, path: string | null): void; installed: string[]; useCopy(p: Port, kind: "zip" | "folder"): void; ports: PortList; all: boolean; onAll(v: boolean): void; open(url: string): void; followed: string[]; toggle(p: { name: string; url: string }, on: boolean): void; install(p: Port): void; busy: string | null }) {
  const { gpu } = ports;
  const canFollow = (url: string) => /^https:\/\/(github\.com|codeberg\.org)\//.test(url);
  const known = gpu.nvidia || gpu.amd;
  const fits = (p: { nvidia: boolean; amd: boolean }) => (gpu.nvidia && p.nvidia) || (gpu.amd && p.amd);
  const matching = all || !known ? ports.items : ports.items.filter(fits);
  // ports that can be installed here come first
  const shown = [...matching].sort((a, b) => Number(b.installable) - Number(a.installable));
  const card = gpu.nvidia && gpu.amd ? "NVIDIA and AMD" : gpu.nvidia ? "NVIDIA" : gpu.amd ? "AMD" : null;
  return (
    <section className="fb" aria-label="Available ports">
      <h4>Available ports</h4>
      <p className="muted small">
        {card ? `Your graphics card: ${card} (${gpu.names.join(", ")}). Ports that support it are shown first.` : "Your graphics card could not be recognised as NVIDIA or AMD, so every port is shown."}
        {" "}Install downloads the port, checks it against its published checksum when there is one and makes it the port in use. These are other people&apos;s programs, so install only ones you trust.
      </p>
      {known && <label className="row-between setting"><span>Show ports for every card</span><input type="checkbox" checked={all} onChange={(e) => onAll(e.target.checked)} /></label>}
      {shown.length === 0 ? <p className="muted small">No listed port supports your card.</p> : (
        <ul className="fb-list">
          {shown.map((p) => (
            <li key={p.url} className="port-row">
              <div className="port-head"><strong>{p.name}</strong>{p.supported && <span className="pill pill-ok">Supported</span>}{installed.includes(p.name) && <span className="pill">Installed</span>}</div>
              <p className="muted small port-meta">by {p.authors} · {[p.nvidia && "NVIDIA", p.amd && "AMD"].filter(Boolean).join(" + ") || "no card listed"}</p>
              {p.notes && <p className="muted small port-meta">{p.notes}</p>}
              <div className="port-actions">
                <span className="port-main">
                  {p.local && <><button type="button" className="btn btn-s btn-primary" disabled={busy !== null} aria-label={`Use the .zip of ${p.name}`} onClick={() => useCopy(p, "zip")}>Choose .zip</button><button type="button" className="btn btn-s" disabled={busy !== null} aria-label={`Use the folder of ${p.name}`} onClick={() => useCopy(p, "folder")}>Choose folder</button></>}
                  {p.installable && <button type="button" className={`btn btn-s ${installed.includes(p.name) ? "" : "btn-primary"}`} disabled={busy !== null} aria-label={`Install ${p.name}`} onClick={() => install(p)}>{busy === p.url ? "Installing" : installed.includes(p.name) ? "Reinstall" : "Install"}</button>}
                  {p.installable && !installed.includes(p.name) && !found[p.url] && <button type="button" className="btn btn-s" disabled={busy !== null} aria-label={`Choose the folder of my copy of ${p.name}`} onClick={() => useMine(p, null)}>I already have it</button>}
                  </span>
                <span className="port-more">
                  {canFollow(p.url) && <button type="button" className="btn btn-s btn-ghost" title="Tells you at start when the repository has changed" aria-pressed={followed.includes(p.url)} aria-label={`${followed.includes(p.url) ? "Stop following" : "Follow updates of"} ${p.name}`} onClick={() => toggle(p, !followed.includes(p.url))}>{followed.includes(p.url) ? "Following" : "Follow updates"}</button>}
                  <button type="button" className="btn btn-s btn-ghost" aria-label={`Open the repository of ${p.name}`} onClick={() => open(p.url)}>{canFollow(p.url) ? "Open repository" : "Open page"}</button>
                </span>
              </div>
              {found[p.url] && !installed.includes(p.name) && (
                <p className="small" style={{ margin: "6px 0 0" }}>
                  Found your own copy: <code>{found[p.url]}</code>. Use it where it is, so its settings, shaders and saves stay, instead of installing a second one.{" "}
                  <button type="button" className="btn btn-s btn-primary" disabled={busy !== null} aria-label={`Use my copy of ${p.name}`} onClick={() => useMine(p, found[p.url]!)}>Use it</button>
                </p>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
