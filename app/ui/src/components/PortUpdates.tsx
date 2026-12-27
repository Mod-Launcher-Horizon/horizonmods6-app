import { useState } from "react";
import type { PortUpdate } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";
import { Modal } from "./ui";

/** Shown at start when a port the person follows has new commits. HorizonMods never downloads a port; it only says so. */
export function PortUpdates({ updates, onClose }: { updates: PortUpdate[]; onClose(): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  /** Ports dealt with in this window; it closes by itself after the last one. */
  const [handled, setHandled] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const left = updates.filter((u) => !handled.includes(u.url));
  const run = async (u: PortUpdate, fn: () => Promise<unknown>, okText: string) => {
    setBusy(true);
    const ok = await act(async () => { await fn(); return true; }, okText);
    setBusy(false);
    if (!ok) return;
    if (left.length === 1) onClose();
    else setHandled((h) => [...h, u.url]);
  };
  const update = (u: PortUpdate) => run(u, () => backend.ports.install(u.name, u.url, false), `${u.name} updated`);
  const done = (u: PortUpdate) => run(u, () => backend.ports.markUpdated(u.url), `${u.name} marked as updated`);
  return (
    <Modal title="Port update is ready" onClose={onClose}>
      <p className="muted">{left.length === 1 ? "A port you follow has a newer version in its repository." : "Some ports you follow have newer versions in their repositories."} Install it if HorizonMods can, or download it yourself and mark it as updated so this stops showing.</p>
      <ul className="fb-list">
        {left.map((u) => (
          <li key={u.url}>
            <div className="row-between">
              <strong>{u.name}</strong>
              <span className="fb-actions">
                <button type="button" className="btn btn-s" aria-label={`Open the repository of ${u.name}`} onClick={() => void act(() => backend.system.openUrl(u.url).then(() => true))}>Open repository</button>
                {u.installable && <button type="button" className="btn btn-s btn-primary" disabled={busy} aria-label={`Install the update of ${u.name}`} onClick={() => void update(u)}>Install update</button>}
                <button type="button" className="btn btn-s" disabled={busy} aria-label={`Mark ${u.name} as updated`} onClick={() => void done(u)}>I updated it</button>
              </span>
            </div>
          </li>
        ))}
      </ul>
      <div className="row-end"><button type="button" className="btn btn-ghost" onClick={onClose}>Later</button></div>
    </Modal>
  );
}
