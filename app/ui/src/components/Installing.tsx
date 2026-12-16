import { useEffect, useState } from "react";
import { Modal } from "./ui";

const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;

/**
 * Shown while a port is being installed. The install reports no percentage, so the animation says "working" and the clock says
 * for how long; it cannot be closed, and it goes away by itself when the install ends.
 */
export function Installing({ name, what }: { name: string; what: "download" | "unpack" | "build" }) {
  const [seconds, setSeconds] = useState(0);
  useEffect(() => {
    const id = setInterval(() => setSeconds((s) => s + 1), 1000);
    return () => clearInterval(id);
  }, []);
  const line = what === "build"
    ? "Fetching the signed source and building it on this PC. This can take a quarter of an hour or more."
    : what === "unpack" ? "Unpacking and setting it up." : "Downloading, checking and setting it up. This can take a few minutes.";
  return (
    <Modal title={`Installing ${name}`} onClose={() => undefined} mid>
      <div className="installing" role="status" aria-live="polite">
        <span className="install-orbit" aria-hidden="true">
          <svg viewBox="0 0 84 84" width="84" height="84">
            <circle className="orbit-track" cx="42" cy="42" r="38" />
            <circle className="install-arc" cx="42" cy="42" r="38" />
          </svg>
          <img className="game-icon" src="/logo.png" width={44} height={44} alt="" />
        </span>
        <span className="install-bar" aria-hidden="true" />
        <p className="muted small">{line}</p>
        <span className="mono muted small">{clock(seconds)}</span>
      </div>
    </Modal>
  );
}
