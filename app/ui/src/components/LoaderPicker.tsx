import { useEffect, useRef, useState } from "react";
import type { ModSummary } from "@horizon/contracts";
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
      <div className="row-end"><button type="button" className="btn btn-ghost" onClick={onClose}>{items?.length ? "Not now" : "Close"}</button></div>
    </Modal>
  );
}

