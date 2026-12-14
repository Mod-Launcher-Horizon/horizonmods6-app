import { useEffect, useRef, useState } from "react";
import type { ModSummary } from "@horizon/contracts";
import type { FollowedPort, PortList } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";
import { Modal } from "./ui";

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
    <Modal title="Choose a mod loader" onClose={onClose}>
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
      {ports && <PortsSection ports={ports} all={all} onAll={setAll} open={(u) => void act(() => backend.system.openUrl(u).then(() => true))} followed={followed.map((f) => f.url)} toggle={async (p, on) => { const l = await act(() => (on ? backend.ports.follow(p.name, p.url) : backend.ports.unfollow(p.url)), on ? `Following ${p.name}` : `Stopped following ${p.name}`); if (l) setFollowed(l); }} />}
      <div className="row-end"><button type="button" className="btn btn-ghost" onClick={onClose}>{items?.length ? "Not now" : "Close"}</button></div>
    </Modal>
  );
}

/** The game's PC ports as other people publish them. We show which cards each supports; opening one is the person's own choice. */
function PortsSection({ ports, all, onAll, open, followed, toggle }: { ports: PortList; all: boolean; onAll(v: boolean): void; open(url: string): void; followed: string[]; toggle(p: { name: string; url: string }, on: boolean): void }) {
  const { gpu } = ports;
  const known = gpu.nvidia || gpu.amd;
  const fits = (p: { nvidia: boolean; amd: boolean }) => (gpu.nvidia && p.nvidia) || (gpu.amd && p.amd);
  const shown = all || !known ? ports.items : ports.items.filter(fits);
  const card = gpu.nvidia && gpu.amd ? "NVIDIA and AMD" : gpu.nvidia ? "NVIDIA" : gpu.amd ? "AMD" : null;
  return (
    <section className="fb" aria-label="Game ports">
      <h4>Game ports</h4>
      <p className="muted small">
        {card ? `Your graphics card: ${card} (${gpu.names.join(", ")}). Ports that support it are shown first.` : "Your graphics card could not be recognised as NVIDIA or AMD, so every port is shown."}
        {" "}These are other people&apos;s projects: HorizonMods only lists them from PortRadar and never downloads or starts them. Read the repository first, download it yourself, then point Settings &rarr; Launcher at it. After downloading, choose Follow updates and HorizonMods will tell you at start when its repository has changed.
      </p>
      {known && <label className="row-between setting"><span>Show ports for every card</span><input type="checkbox" checked={all} onChange={(e) => onAll(e.target.checked)} /></label>}
      {shown.length === 0 ? <p className="muted small">No listed port supports your card.</p> : (
        <ul className="fb-list">
          {shown.map((p) => (
            <li key={p.url}>
              <div className="row-between">
                <span><strong>{p.name}</strong> <span className="muted small">by {p.authors} · {[p.nvidia && "NVIDIA", p.amd && "AMD"].filter(Boolean).join(" + ") || "no card listed"}</span></span>
                <span className="fb-actions">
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
