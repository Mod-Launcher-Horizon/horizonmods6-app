import { useState } from "react";
import { Markdown } from "./Markdown";
import type { WorkshopVersion } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";

const MAX = 2000; // the server's limit, counted in characters

/** Changelogs typed and not sent yet, per mod and version: they survive a look at another mod or screen. */
const unsent = new Map<string, string>();

/** The changelog of a published version. A change reaches players only once a moderator approved it, like the mod page text. */
export function ChangelogEdit({ ident, version }: { ident: string; version: WorkshopVersion }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const live = version.changelog ?? "";
  const pending = version.pendingChangelog ?? null;
  const key = `${ident}@${version.rev}`;
  const [text, show] = useState<string | null>(() => unsent.get(key) ?? null); // null: the editor is shut
  const setText = (next: string | null) => {
    show(next);
    if (next !== null && next.trim() !== (pending ?? live).trim()) unsent.set(key, next); else unsent.delete(key);
  };
  const [preview, setPreview] = useState(false);
  const long = text !== null && [...text].length > MAX;
  const send = async (next: string, done: string) => {
    if (await act(async () => { await backend.workshop.setChangelog(ident, version.rev, next); return true; }, done)) setText(null);
  };
  return (
    <div className="ws-changelog">
      {pending && <div className="ws-note small" role="status">
        <strong>A new changelog of {version.rev} is waiting for a moderator.</strong> Players still read the old one.
        <span className="ws-pre">{pending}</span>
      </div>}
      {!pending && version.changelogRejected && <p className="ws-note ws-note-bad small" role="status">A moderator turned down the new changelog of {version.rev}: {version.changelogRejected}</p>}
      {text === null ? (
        <>
          {live && <p className="small ws-pre ws-clog">{live}</p>}
          <div className="toolbar">
            <button type="button" className="btn btn-s btn-ghost" onClick={() => setText(pending ?? live)}>{live ? "Edit" : "Add"} changelog of {version.rev}</button>
            {pending && <button type="button" className="btn btn-s btn-ghost" onClick={() => void send(live, "Change withdrawn")}>Withdraw change</button>}
          </div>
        </>
      ) : (
        <form className="ws-new" onSubmit={(e) => { e.preventDefault(); void send(text.trim(), text.trim() && text.trim() !== live ? "Sent for review" : "Changelog saved"); }}>
          <label className="field">Changelog of {version.rev}<textarea className="input" rows={4} autoFocus value={text} aria-invalid={long} onChange={(e) => setText(e.target.value)} /></label>
          {preview && <div className="ws-note small" role="region" aria-label={`Preview of the changelog of ${version.rev}`}>{text.trim() ? <Markdown text={text.trim()} /> : "Nothing written yet."}</div>}
          <span className={long ? "ws-hint ws-err" : "ws-hint"}>{[...text].length}/{MAX}. A moderator reads a change before players see it. An empty one is cleared at once.</span>
          <div className="toolbar">
            <button type="submit" className="btn btn-s" disabled={long || text.trim() === (pending ?? live).trim()}>{text.trim() && text.trim() !== live ? "Send for review" : "Save changelog"}</button>
            <button type="button" className="btn btn-s btn-ghost" aria-pressed={preview} onClick={() => setPreview(!preview)}>Preview</button>
            <button type="button" className="btn btn-s btn-ghost" onClick={() => setText(null)}>Cancel</button>
          </div>
        </form>
      )}
    </div>
  );
}
