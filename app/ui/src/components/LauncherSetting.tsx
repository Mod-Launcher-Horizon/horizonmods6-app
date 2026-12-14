import { useEffect, useState } from "react";
import { useApp, useBackend } from "../state/store";

/** Starts the game through a program of the person's choice, for games that need a runtime or compatibility layer. */
export function LauncherSetting() {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [saved, setSaved] = useState<{ exe: string; args: string } | null>(null);
  const [exe, setExe] = useState("");
  const [args, setArgs] = useState("");
  useEffect(() => {
    backend.launcher.get().then((l) => { setSaved(l); setExe(l.exe); setArgs(l.args); }, () => undefined);
  }, [backend]);

  const pick = async () => { const p = await backend.system.pickFile(["exe"]); if (p) setExe(p); };
  const save = async (e: string, a: string) => {
    const l = await act(() => backend.launcher.set(e, a), e.trim() ? "Launcher saved" : "Launcher removed");
    if (l) { setSaved(l); setExe(l.exe); setArgs(l.args); }
  };
  const changed = saved !== null && (exe.trim() !== saved.exe || args.trim() !== saved.args);

  return (
    <div className="setting stack-s">
      <strong>Launcher</strong>
      <span className="muted small">Some games need a program to start them, such as a compatibility runtime. Choose it here and HorizonMods starts the game through it every time, with the game&apos;s file added after your arguments. Leave empty to start the game directly.</span>
      <div className="row-between">
        <input className="input grow" aria-label="Launcher program" placeholder="Path to the launcher .exe" value={exe} onChange={(e) => setExe(e.target.value)} />
        <button type="button" className="btn" onClick={() => void pick()}>Browse</button>
      </div>
      <input className="input" aria-label="Launcher arguments" placeholder="Arguments, for example: launch" value={args} onChange={(e) => setArgs(e.target.value)} />
      <div className="row-end">
        {saved?.exe && <button type="button" className="btn btn-ghost" onClick={() => void save("", "")}>Remove</button>}
        <button type="button" className="btn btn-primary" disabled={!changed} onClick={() => void save(exe, args)}>Save</button>
      </div>
    </div>
  );
}
