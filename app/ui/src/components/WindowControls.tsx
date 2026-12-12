import { getCurrentWindow } from "@tauri-apps/api/window";

// Only the desktop shell has a window to drive; the browser preview shows no controls.
export const IS_DESKTOP = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export function WindowControls() {
  const w = getCurrentWindow();
  return (
    <div className="win-controls">
      <button type="button" className="win-btn" aria-label="Minimize" onClick={() => void w.minimize()}><svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 5h10" stroke="currentColor" /></svg></button>
      <button type="button" className="win-btn" aria-label="Maximize or restore" onClick={() => void w.toggleMaximize()}><svg width="10" height="10" viewBox="0 0 10 10"><rect x=".5" y=".5" width="9" height="9" fill="none" stroke="currentColor" /></svg></button>
      <button type="button" className="win-btn win-close" aria-label="Close" onClick={() => void w.close()}><svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 0l10 10M10 0L0 10" stroke="currentColor" /></svg></button>
    </div>
  );
}

