import { useEffect, useState } from "react";
import { onLinux } from "../lib/platform";
import { useApp, useBackend } from "../state/store";
import { useHidden } from "../lib/paths";

/** Installing, choosing or removing a port may have changed which program starts the game. */
export const LAUNCHER_EVENT = "hz:launcher";

/** Starts the game through a program of the person's choice, for games that need a runtime or compatibility layer. */
export function LauncherSetting({ onSaved }: { onSaved?(): void } = {}) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [saved, setSaved] = useState<{ exe: string; args: string; standalone: boolean } | null>(null);
  const [exe, setExe] = useState("");
  const [args, setArgs] = useState("");
  const [standalone, setStandalone] = useState(false);
  // streamer mode: both may hold a path, so they are typed like a password
  const type = useHidden()[0] ? "password" : "text";
  useEffect(() => {
    const load = () => void backend.launcher.get().then((l) => { setSaved(l); setExe(l.exe); setArgs(l.args); setStandalone(l.standalone); }, () => undefined);
    load();
    window.addEventListener(LAUNCHER_EVENT, load);
    return () => window.removeEventListener(LAUNCHER_EVENT, load);
  }, [backend]);

  const pick = async () => { const p = await backend.system.pickFile(onLinux() ? [] : ["exe"]); if (p) setExe(p); };
  const save = async (e: string, a: string, s: boolean) => {
    const l = await act(() => backend.launcher.set(e, a, s), e.trim() ? "Launcher saved" : "Launcher removed");
    if (l) { setSaved(l); setExe(l.exe); setArgs(l.args); setStandalone(l.standalone); onSaved?.(); }
  };
  const changed = saved !== null && (exe.trim() !== saved.exe || args.trim() !== saved.args || standalone !== saved.standalone);

  return (
    <div className="setting stack-s">
      <strong>Launcher</strong>
      <span className="muted small">Some games need a program to start them, such as a compatibility runtime. Choose it here and HorizonMods starts the game through it every time, with the game&apos;s file added after your arguments, unless the program starts the game by itself (tick the box below). Leave empty to start the game directly.</span>
      <div className="row-between">
        <input type={type} autoComplete="off" className="input grow" aria-label="Launcher program" placeholder={onLinux() ? "Path to the program, for example /usr/bin/wine" : "Path to the launcher .exe"} value={exe} onChange={(e) => setExe(e.target.value)} />
        <button type="button" className="btn" onClick={() => void pick()}>Browse</button>
      </div>
      <input type={type} autoComplete="off" className="input" aria-label="Launcher arguments" placeholder="Arguments, for example: launch" value={args} onChange={(e) => setArgs(e.target.value)} />
      <label className="check"><input type="checkbox" checked={standalone} onChange={(e) => setStandalone(e.target.checked)} /> This program starts the game by itself (a port with its own launcher): do not add the game&apos;s file</label>
      <div className="row-end">
        {saved?.exe && <button type="button" className="btn btn-ghost" onClick={() => void save("", "", false)}>Remove</button>}
        <button type="button" className="btn btn-primary" disabled={!changed} onClick={() => void save(exe, args, standalone)}>Save</button>
      </div>
    </div>
  );
}
