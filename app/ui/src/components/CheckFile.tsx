import { useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useBackend } from "../state/store";
import { Modal } from "./ui";
import { IS_DESKTOP } from "./WindowControls";
import { onLinux } from "../lib/platform";

/** What the author wrote, reduced to the 64 hex digits: spaces, case and a leading "SHA-256:" do not matter. */
export function cleanHash(text: string): string {
  return text.trim().toLowerCase().replace(/^sha-?256\s*[:=]?\s*/, "").replace(/\s+/g, "");
}

const mb = (n: number) => (n < 1e6 ? `${Math.max(1, Math.round(n / 1e3))} KB` : `${(n / 1e6).toFixed(1)} MB`);

/** Computes the SHA-256 of a file the person picked or dropped on the window and compares it with the one its author published. Nothing is opened or run. */
export function CheckFile({ onClose }: { onClose(): void }) {
  const backend = useBackend();
  const [file, setFile] = useState<{ path: string; name: string; sha256: string; size: number } | null>(null);
  const [scan, setScan] = useState<{ clean: boolean; detail: string } | "running" | null>(null);
  const [expected, setExpected] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const read = async (from: () => Promise<string | null>) => {
    setError("");
    setScan(null);
    try {
      const path = await from();
      if (!path) return;
      setBusy(true);
      setFile({ path, name: path.split(/[\\/]/).pop() ?? path, ...(await backend.system.fileHash(path)) });
    } catch (e) {
      setFile(null);
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const choose = () => read(() => backend.system.pickFile([]));
  // the listener outlives renders; it always calls the newest `drop`
  const drop = useRef<(paths: string[]) => void>(() => undefined);
  drop.current = (paths) => {
    if (busy || scan === "running") return;
    if (paths.length === 1) void read(async () => paths[0]!);
    else setError("Drop one file at a time.");
  };
  useEffect(() => {
    if (!IS_DESKTOP) return;
    let off: (() => void) | undefined;
    let dead = false;
    void getCurrentWebview().onDragDropEvent((e) => { if (e.payload.type === "drop") drop.current(e.payload.paths); }).then((u) => { if (dead) u(); else off = u; });
    return () => { dead = true; off?.(); };
  }, []);

  const runScan = async () => {
    if (!file) return;
    setScan("running");
    setError("");
    try {
      setScan(await backend.system.defenderScan(file.path));
    } catch (e) {
      setScan(null);
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const want = cleanHash(expected);
  const verdict = !file || !want ? null : !/^[0-9a-f]{64}$/.test(want) ? "bad" : want === file.sha256 ? "match" : "differ";

  return (
    <Modal title="Check a file" onClose={onClose}>
      <p className="muted">{onLinux() ? "Pick a file you downloaded. You can then look it up on VirusTotal, or compare it with the fingerprint (SHA-256) its author published." : "Pick a file you downloaded. You can then scan it with Windows Defender, look it up on VirusTotal, or compare it with the fingerprint (SHA-256) its author published."} The file is not run.</p>
      <p data-check-drop=""><button type="button" className="btn" disabled={busy || scan === "running"} onClick={() => void choose()}>{file ? "Choose another file" : "Choose a file"}</button>{IS_DESKTOP && <span className="muted small"> or drop it on this window. It is only checked, not installed.</span>}</p>
      {error && <p role="alert" className="status-bad">{error}</p>}
      {busy && <p className="muted" role="status">Reading the file…</p>}
      {file && (
        <>
          <p><strong>{file.name}</strong> <span className="muted small">{mb(file.size)}</span></p>
          <p className="small muted">VirusTotal shows what dozens of antivirus programs say about this exact file, but only if someone has uploaded it there before; only its hash is sent, never the file.{!onLinux() && " Windows Defender scans the file on this PC."}</p>
          <p className="row-end" style={{ justifyContent: "flex-start" }}>
            <button type="button" className="btn btn-ghost" onClick={() => void backend.system.openUrl(`https://www.virustotal.com/gui/file/${file.sha256}`)}>Look up on VirusTotal</button>
            {!onLinux() && <button type="button" className="btn btn-ghost" disabled={scan === "running"} onClick={() => void runScan()}>Scan with Windows Defender</button>}
          </p>
          {scan === "running" && <p className="muted" role="status">Scanning…</p>}
          {scan && scan !== "running" && <p role={scan.clean ? "status" : "alert"} className={scan.clean ? "status-ok" : "status-bad"}>{scan.detail}</p>}
          <p className="small muted">SHA-256 of this file</p>
          <p><code className="mono" style={{ wordBreak: "break-all" }}>{file.sha256}</code></p>
          <label className="field">Hash from the author
            <input className="input" value={expected} onChange={(e) => setExpected(e.target.value)} placeholder="Paste the SHA-256 here" spellCheck={false} autoComplete="off" />
          </label>
          {verdict === "match" && <p role="status" className="status-ok">Match. This is the file the author published.</p>}
          {verdict === "differ" && <p role="alert" className="status-bad">No match. This is not the file the author published. Do not use it.</p>}
          {verdict === "bad" && <p role="alert" className="status-bad">A SHA-256 is 64 letters and digits (0-9, a-f).</p>}
        </>
      )}
      <div className="row-end"><button type="button" className="btn btn-ghost" onClick={onClose}>Close</button></div>
    </Modal>
  );
}
