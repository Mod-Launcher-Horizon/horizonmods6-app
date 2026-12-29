import { useEffect, useState } from "react";
import { formatBytes } from "../lib/status";
import { useBackend } from "../state/store";
import { Modal } from "./ui";

const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;

/**
 * Shown while a port is being installed. A download shows how far it is and can be stopped; unpacking and building report no
 * percentage, so the animation says "working" and the clock says for how long. It goes away by itself when the install ends.
 */
export function Installing({ name, what }: { name: string; what: "download" | "unpack" | "build" }) {
  const backend = useBackend();
  const [seconds, setSeconds] = useState(0);
  const [got, setGot] = useState<{ done: number; total: number } | null>(null);
  const [stopping, setStopping] = useState(false);
  useEffect(() => {
    const id = setInterval(() => setSeconds((s) => s + 1), 1000);
    return () => clearInterval(id);
  }, []);
  useEffect(() => backend.on("portInstall", setGot), [backend]);
  const loading = what === "download" && (!got || got.done < got.total);
  const pct = got && got.total > 0 ? Math.min(100, Math.floor((got.done / got.total) * 100)) : null;
  const line = what === "build"
    ? "Fetching the signed source and building it on this PC. This can take a quarter of an hour or more."
    : what === "unpack" || !loading ? "Checking it and setting it up."
    : got && pct !== null ? `Downloading: ${formatBytes(got.done)} of ${formatBytes(got.total)}` : "Downloading. This can take a few minutes.";
  return (
    <Modal title={`Installing ${name}`} onClose={() => undefined} mid>
      <div className="installing">
        <span className="install-orbit" aria-hidden="true">
          <svg viewBox="0 0 84 84" width="84" height="84">
            <circle className="orbit-track" cx="42" cy="42" r="38" />
            <circle className="install-arc" cx="42" cy="42" r="38" />
          </svg>
          <img className="game-icon" src="/logo.png" width={44} height={44} alt="" />
        </span>
        {loading && pct !== null ? <progress max={100} value={pct} aria-label={`${name} download`} /> : <span className="install-bar" aria-hidden="true" />}
        <p className="muted small">{line}</p>
        <span role="status" className="sr-only">{loading ? `Downloading ${name}` : `Setting up ${name}`}</span>
        <span className="mono muted small">{clock(seconds)}</span>
        {(loading || what === "build") && <button type="button" className="btn btn-s" disabled={stopping} onClick={() => { setStopping(true); void backend.ports.cancel().catch(() => setStopping(false)); }}>{stopping ? "Stopping" : "Stop"}</button>}
      </div>
    </Modal>
  );
}
