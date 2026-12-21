import { useApp } from "../state/store";

/** Whether a mod is installed, on its way, or can be got. */
export function useInstallState() {
  const mods = useApp((s) => s.mods);
  const transfers = useApp((s) => s.transfers);
  return (ident: string): "installed" | "queued" | "available" =>
    mods.some((m) => m.ident === ident) ? "installed" : transfers.some((t) => t.ident === ident && ["queued", "active", "paused", "verifying"].includes(t.state)) ? "queued" : "available";
}
