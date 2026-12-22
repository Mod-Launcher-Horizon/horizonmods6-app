import { useEffect, useState } from "react";
import type { InstalledPort } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";
import { Confirm } from "./ui";

const size = (b: number) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(b / 1e6))} MB`);

/** PengVIn reads its mods from one folder that the player sets in its own launcher; HorizonMods puts the switched-on mods in this one. */
function PengvinMods({ folder }: { folder: string }) {
  const act = useApp((s) => s.act);
  return (
    <div className="note">
      <p className="small" style={{ margin: 0 }}>
        <strong>Mods for PengVIn.</strong> Once, open PengVIn Launcher, go to Mods and choose this folder. HorizonMods keeps the mods you switch on there; PengVIn lists them and you turn each one on in its own Mods tab.
      </p>
      <p className="small" style={{ margin: "6px 0 0" }}>
        <code>{folder}</code>{" "}
        <button type="button" className="btn btn-s" onClick={() => void act(async () => { await navigator.clipboard.writeText(folder); return true; }, "Folder copied")}>Copy</button>
      </p>
    </div>
  );
}

/**
 * The ports that are installed, and which one starts the game. Saves are shared between ports of the same engine, so switching
 * keeps the story; each port keeps its own shaders. Taking a port off never touches the saves and asks about the shaders only.
 * `version` changes when something was installed elsewhere, so the list is read again.
 */
export function InstalledPorts({ version = 0, onList }: { version?: number; onList?(list: InstalledPort[]): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const gamePath = useApp((s) => s.game?.installs.find((i) => i.id === s.game?.activeId)?.path ?? null);
  const [list, setList] = useState<InstalledPort[] | null>(null);
  const [asking, setAsking] = useState<InstalledPort | null>(null);
  const [shaders, setShaders] = useState(false);
  const [ownSaves, setOwnSaves] = useState(false);
  const show = (l: InstalledPort[]) => { setList(l); onList?.(l); };
  useEffect(() => {
    backend.ports.installed().then((l) => { setList(l); onList?.(l); }, () => setList([]));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [backend, version]);
  if (list === null) return null;

  const use = async (p: InstalledPort) => {
    if (await act(() => backend.ports.activate(p.id), `${p.name} is now the port in use`)) show(await backend.ports.installed());
  };
  const remove = async (p: InstalledPort, withShaders: boolean, putBack: boolean) => {
    const next = await act(() => backend.ports.uninstall(p.id, withShaders, putBack), `${p.name} removed`);
    if (next) show(next);
  };

  return (
    <section className="fb" aria-label="Installed ports">
      <h4>Installed ports</h4>
      {list.length === 0 ? (
        <p className="muted small">No port is installed yet, so Launch cannot start the game. Install one below.</p>
      ) : (
        <>
          <p className="muted small">The port in use starts the game. Your story carries over between ports of the same engine; every port keeps its own shaders.</p>
          <ul className="fb-list">
            {list.map((p) => (
              <li key={p.id}>
                <div className="row-between">
                  <span><strong>{p.name}</strong> {p.active && <span className="pill">In use</span>} <span className="muted small">{p.sharesSaves ? "Shared saves" : "Keeps its own saves"}{p.cacheBytes !== null && ` · shaders ${size(p.cacheBytes)}`}</span></span>
                  <span className="fb-actions">
                    {!p.active && <button type="button" className="btn btn-s btn-primary" aria-label={`Use ${p.name}`} onClick={() => void use(p)}>Use this one</button>}
                    <button type="button" className="btn btn-s btn-ghost" aria-label={`Uninstall ${p.name}`} onClick={() => { setShaders(false); setOwnSaves(false); setAsking(p); }}>Uninstall</button>
                  </span>
                </div>
              </li>
            ))}
          </ul>
        </>
      )}
      {gamePath && list.some((p) => p.name === "PengVIn") && <PengvinMods folder={`${gamePath.replace(/[\\/]+$/, "")}/horizon/plugins`} />}
      {asking && (
        <Confirm title={`Uninstall ${asking.name}?`} confirmLabel="Uninstall" onClose={() => setAsking(null)} onConfirm={() => void remove(asking, shaders && asking.cacheBytes !== null, ownSaves && !!asking.ownSaves && asking.keepsFiles)}>
          <p>{asking.keepsFiles ? `The folder of ${asking.name} is yours, so nothing in it is deleted; HorizonMods just stops using it.` : `${asking.name} will be deleted from this PC.`} {asking.keepsFiles || asking.sharesSaves ? `Your saves are kept${asking.sharesSaves ? " and stay available to your other ports" : ""}.` : "Your saves and settings are first moved to HorizonMods' gamedata folder."}</p>
          {asking.ownSaves && asking.keepsFiles && (
            <label className="check"><input type="checkbox" checked={ownSaves} onChange={(e) => setOwnSaves(e.target.checked)} /> <span>Put back the saves this folder had before you added it here (now in <code>{asking.ownSaves.split(/[\\/]/).pop()}</code> inside it). The shared saves are then copied beside them. Leave this off to keep playing from the shared ones.</span></label>
          )}
          {asking.cacheBytes !== null && (
            <label className="check"><input type="checkbox" checked={shaders} onChange={(e) => setShaders(e.target.checked)} /> Also delete its shaders ({size(asking.cacheBytes)}). Leave this off to keep them: they take a long time to build again if you install it later.</label>
          )}
          {list.length === 1 && <p><strong>This is your only port.</strong> Without one, Launch has nothing to start the game with.</p>}
        </Confirm>
      )}
    </section>
  );
}
