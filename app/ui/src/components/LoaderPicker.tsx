import { useEffect, useRef, useState } from "react";
import type { ModSummary } from "@horizon/contracts";
import type { FollowedPort, Port, PortInstalled, PortList, PortPlan } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";
import { Confirm, Modal } from "./ui";

export const LOADER_EVENT = "hz:loader";

type Row = "installing" | "ready";

/**
 * A mod loader is a launcher for the game: without one, nothing starts with mods. The app knows no concrete loader; each is
 * a catalog pack of class "hook" that says how to start the game. The person picks one, and it is switched on once installed.
 */
export function LoaderPicker({ onClose }: { onClose(): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [items, setItems] = useState<ModSummary[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [rows, setRows] = useState<Record<string, Row>>({});
  const waiting = useRef(new Set<string>());
  const [ports, setPorts] = useState<PortList | null>(null);
  const [all, setAll] = useState(false);
  const [followed, setFollowed] = useState<FollowedPort[]>([]);
  const [launcherExe, setLauncherExe] = useState("");
  const [asking, setAsking] = useState<{ port: Port; plan: PortPlan } | null>(null);
  const [done, setDone] = useState<{ name: string; result: PortInstalled } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  useEffect(() => { backend.launcher.get().then((l) => setLauncherExe(l.exe), () => undefined); }, [backend]);
  useEffect(() => { backend.ports.followed().then(setFollowed, () => undefined); }, [backend]);
  useEffect(() => { backend.ports.list().then(setPorts, () => setPorts(null)); }, [backend]);

  useEffect(() => {
    backend.catalog.search({ class: "hook", sort: "trending", page: 1 }).then((r) => setItems(r.items), () => setFailed(true));
  }, [backend]);

  useEffect(() => backend.on("transfers", (list) => {
    for (const t of list) {
      if (t.state !== "done" || !waiting.current.delete(t.ident)) continue;
      void backend.library.setEnabled(t.ident, true).then(() => setRows((r) => ({ ...r, [t.ident]: "ready" })), () => undefined);
    }
  }), [backend]);

  const install = async (m: ModSummary) => {
    waiting.current.add(m.ident);
    setRows((r) => ({ ...r, [m.ident]: "installing" }));
    const t = await act(() => backend.catalog.install(m.ident), `Installing ${m.title}`);
    if (!t) { waiting.current.delete(m.ident); setRows((r) => { const { [m.ident]: _, ...rest } = r; return rest; }); }
  };

  return (
    <Modal title="Choose a mod loader" onClose={onClose} mid>
      <p className="muted">A mod loader starts the game with your mods. Pick one; it is installed like any mod and switched on when it is ready. You can change it later in Settings. Only one loader can be on at a time.</p>
      {failed ? <p className="muted">The list could not be loaded. Check your connection and open this again from Settings.</p>
        : items === null ? <p className="muted small">Loading</p>
        : items.length === 0 ? <p className="muted">No mod loaders are published yet. You can still launch the game without one, and this list will fill as loaders appear.</p>
        : (
          <ul className="fb-list">
            {items.map((m) => (
              <li key={m.ident}>
                <div className="row-between">
                  <span><strong>{m.title}</strong> <span className="muted small">by {m.owner} · {m.latestRev}</span></span>
                  {rows[m.ident] === "ready" ? <span className="muted small">Installed and switched on</span>
                    : <button type="button" className="btn btn-s btn-primary" disabled={rows[m.ident] === "installing"} onClick={() => void install(m)}>{rows[m.ident] === "installing" ? "Installing" : "Install"}</button>}
                </div>
                <p className="muted small" style={{ margin: "4px 0 0" }}>{m.blurb}</p>
              </li>
            ))}
          </ul>
        )}
      {ports && <PortsSection ports={ports} all={all} onAll={setAll} open={(u) => void act(() => backend.system.openUrl(u).then(() => true))} busy={busy} launcherExe={launcherExe} useCopy={(p, kind) => void act(async () => { const path = kind === "zip" ? await backend.system.pickFile(["zip"]) : await backend.system.pickFolder(); return path ? backend.ports.useFolder(p.name, path) : null; }, `${p.name} is set as your launcher`).then((result) => { if (!result) return; setDone({ name: p.name, result }); setLauncherExe(result.launcher.exe); })} install={(p) => { setBusy(p.url); void act(() => backend.ports.plan(p.url)).then((plan) => { if (plan) setAsking({ port: p, plan }); }).finally(() => setBusy(null)); }} followed={followed.map((f) => f.url)} toggle={async (p, on) => { const l = await act(() => (on ? backend.ports.follow(p.name, p.url) : backend.ports.unfollow(p.url)), on ? `Following ${p.name}` : `Stopped following ${p.name}`); if (l) setFollowed(l); }} />}
      {asking && (
        <Confirm title={`Install ${asking.port.name}?`} confirmLabel={asking.plan.verified ? "Install" : "Install without a check"} danger={!asking.plan.verified} onClose={() => setAsking(null)} onConfirm={() => {
          const { port: p, plan } = asking;
          setAsking(null);
          setBusy(p.url);
          void act(() => backend.ports.install(p.name, p.url, !plan.verified), `${p.name} installed`).then((result) => {
            if (!result) return;
            setDone({ name: p.name, result });
            setLauncherExe(result.launcher.exe);
            backend.ports.followed().then(setFollowed, () => undefined);
          }).finally(() => setBusy(null));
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
      <div className="row-end"><button type="button" className="btn btn-ghost" onClick={onClose}>{items?.length ? "Not now" : "Close"}</button></div>
    </Modal>
  );
}

/** The game's PC ports as other people publish them. We show which cards each supports; opening one is the person's own choice. */
function PortsSection({ ports, all, onAll, open, followed, toggle, install, useCopy, busy, launcherExe }: { useCopy(p: Port, kind: "zip" | "folder"): void; ports: PortList; all: boolean; onAll(v: boolean): void; open(url: string): void; followed: string[]; toggle(p: { name: string; url: string }, on: boolean): void; install(p: Port): void; busy: string | null; launcherExe: string }) {
  const { gpu } = ports;
  // a port installed by HorizonMods lives in <data>/ports/<owner>__<name>/<tag>; the launcher points inside it
  const isLauncher = (url: string) => { if (/radicle\.network/i.test(url)) return launcherExe.includes("/PengVIn/current/");  const m = /github\.com\/([^/]+)\/([^/#?]+)/i.exec(url); return !!m && launcherExe.replace(/\\/g, "/").toLowerCase().includes(`/ports/${m[1]}__${m[2]!.replace(/\.git$/i, "")}/`.toLowerCase()); };
  const known = gpu.nvidia || gpu.amd;
  const fits = (p: { nvidia: boolean; amd: boolean }) => (gpu.nvidia && p.nvidia) || (gpu.amd && p.amd);
  const matching = all || !known ? ports.items : ports.items.filter(fits);
  // ports that can be installed here come first
  const shown = [...matching].sort((a, b) => Number(b.installable) - Number(a.installable));
  const card = gpu.nvidia && gpu.amd ? "NVIDIA and AMD" : gpu.nvidia ? "NVIDIA" : gpu.amd ? "AMD" : null;
  return (
    <section className="fb" aria-label="Game ports">
      <h4>Game ports</h4>
      <p className="muted small">
        {card ? `Your graphics card: ${card} (${gpu.names.join(", ")}). Ports that support it are shown first.` : "Your graphics card could not be recognised as NVIDIA or AMD, so every port is shown."}
        {" "}Install is for ports that publish a ready-to-run .exe in their latest release: it downloads that program, checks it when the release has a checksum and sets it as your launcher. These are other people&apos;s programs, so install only ones you trust. If a port has no such .exe, open the repository and point Settings &rarr; Launcher at its program yourself. Follow updates tells you at start when a repository has changed.
      </p>
      {busy !== null && <p className="muted small" role="status">Downloading and checking the port. This can take a few minutes; keep this window open.</p>}
      {known && <label className="row-between setting"><span>Show ports for every card</span><input type="checkbox" checked={all} onChange={(e) => onAll(e.target.checked)} /></label>}
      {shown.length === 0 ? <p className="muted small">No listed port supports your card.</p> : (
        <ul className="fb-list">
          {shown.map((p) => (
            <li key={p.url}>
              <div className="row-between">
                <span><strong>{p.name}</strong> <span className="muted small">by {p.authors} · {[p.nvidia && "NVIDIA", p.amd && "AMD"].filter(Boolean).join(" + ") || "no card listed"}</span></span>
                <span className="fb-actions">
                  {p.local && <><button type="button" className="btn btn-s btn-primary" disabled={busy !== null} aria-label={`Use the .zip of ${p.name}`} onClick={() => useCopy(p, "zip")}>Choose .zip</button><button type="button" className="btn btn-s" disabled={busy !== null} aria-label={`Use the folder of ${p.name}`} onClick={() => useCopy(p, "folder")}>Choose folder</button></>}
                  {p.installable && isLauncher(p.url) && <span className="muted small">Installed · your launcher</span>}
                  {p.installable && <button type="button" className={`btn btn-s ${isLauncher(p.url) ? "" : "btn-primary"}`} disabled={busy !== null} aria-label={`Install ${p.name}`} onClick={() => install(p)}>{busy === p.url ? "Installing" : isLauncher(p.url) ? "Reinstall" : "Install"}</button>}
                  <button type="button" className="btn btn-s btn-ghost" aria-pressed={followed.includes(p.url)} aria-label={`${followed.includes(p.url) ? "Stop following" : "Follow updates of"} ${p.name}`} onClick={() => toggle(p, !followed.includes(p.url))}>{followed.includes(p.url) ? "Following" : "Follow updates"}</button>
                  <button type="button" className="btn btn-s" aria-label={`Open the repository of ${p.name}`} onClick={() => open(p.url)}>Open repository</button>
                </span>
              </div>
              {p.notes && <p className="muted small" style={{ margin: "4px 0 0" }}>{p.notes}</p>}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
