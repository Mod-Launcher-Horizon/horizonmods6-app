import { useChanged } from "../lib/motion";
import { useApp } from "../state/store";

/** What stands on an install button: how far the download is fills it, and a tick answers when the mod has arrived. */
export function InstallText({ ident, state, children }: { ident: string; state: "installed" | "queued" | "available"; children: string }) {
  const pct = useApp((s) => {
    const t = s.transfers.find((x) => x.ident === ident && ["active", "paused", "verifying"].includes(x.state));
    return t && t.bytesTotal > 0 ? Math.min(100, Math.floor((t.bytesDone / t.bytesTotal) * 100)) : 0;
  });
  const arrived = useChanged(state, (_, now) => now === "installed");
  return (
    <>
      {state === "queued" && <span className="btn-fill" style={{ width: `${pct}%` }} aria-hidden="true" />}
      {arrived > 0 && <span className="copied-mark" aria-hidden="true">✓ </span>}
      {children}
      {state === "queued" && pct > 0 && <span aria-hidden="true"> {pct}%</span>}
    </>
  );
}
