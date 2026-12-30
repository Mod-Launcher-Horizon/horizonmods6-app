import { useState } from "react";
import { useNavigate } from "react-router";
import { useApp, useBackend } from "../state/store";

/** Whether a mod is installed, on its way, or can be got. */
export function useInstallState() {
  const mods = useApp((s) => s.mods);
  const transfers = useApp((s) => s.transfers);
  return (ident: string): "installed" | "queued" | "available" =>
    mods.some((m) => m.ident === ident) ? "installed" : transfers.some((t) => t.ident === ident && ["queued", "active", "paused", "verifying"].includes(t.state)) ? "queued" : "available";
}

/**
 * The update waiting for an installed mod, and doing it from where the person is looking. One that needs a yes first (new program, a
 * pinned version) is asked about on the Updates page.
 */
export function useModUpdate(ident: string | undefined) {
  const backend = useBackend();
  const navigate = useNavigate();
  const act = useApp((s) => s.act);
  const found = useApp((s) => s.updatable.find((u) => u.ident === ident));
  const rev = useApp((s) => s.mods.find((m) => m.ident === ident)?.rev);
  // done once the newer version is in, even before the next check
  const to = found && found.to !== rev ? found.to : null;
  const toast = useApp((s) => s.toast);
  const onItsWay = useApp((s) => s.transfers.some((t) => t.ident === ident && t.rev === to && ["queued", "active", "paused", "verifying"].includes(t.state)));
  const [asked, setAsked] = useState(false);
  const update = () => {
    setAsked(true);
    void act(async () => {
      if ((await backend.updates.held()).some((h) => h.ident === ident)) return navigate("/updates");
      await backend.updates.applyMod(ident!);
      // the toast is read out too
      toast("ok", "Update added to Transfers");
    }).finally(() => setAsked(false));
  };
  const queued = asked || onItsWay;
  return { to, rev, update, queued, label: queued ? "Queued" : `Update to ${to}` };
}
