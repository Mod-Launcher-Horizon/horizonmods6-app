import { CopyButton } from "../components/CopyButton";
import { useCallback, useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router";
import { Confirm, Empty, Modal } from "../components/ui";
import type { Loadout, SharedCode, SharedLoadout } from "../ipc/contract";
import { webLink } from "../lib/share";
import { useApp, useBackend } from "../state/store";

/** Takes a `.hzloadout` in, chosen here or dropped on the window, and says what it could not bring along. */
export function useImportLoadout() {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const refresh = useApp((s) => s.refresh);
  const toast = useApp((s) => s.toast);
  return async (path: string, show?: () => void) => {
    const l = await act(() => backend.loadouts.importFrom(path));
    if (l === undefined) return;
    await refresh();
    const notes = importNotes(l);
    toast(notes.length ? "error" : "ok", notes.length ? `Loadout imported. ${notes.join(" ")}` : "Loadout imported", notes.length > 0, show && { label: "Show", run: show });
  };
}

export function Loadouts() {
  const backend = useBackend();
  const get = useApp((s) => s.installFromCatalog);
  const { loadouts, act, refresh, activate, toast } = { loadouts: useApp((s) => s.loadouts), act: useApp((s) => s.act), refresh: useApp((s) => s.refresh), activate: useApp((s) => s.activateLoadout), toast: useApp((s) => s.toast) };
  const [name, setName] = useState("");
  const [del, setDel] = useState<Loadout | null>(null);
  const [shared, setShared] = useState<(SharedLoadout & { name: string }) | null>(null);
  const [sharing, setSharing] = useState(false);
  const navigate = useNavigate();
  const member = useApp((s) => s.account.kind === "member");
  const [askSignIn, setAskSignIn] = useState(false);
  /** The codes shared so far; null for a guest and while being asked. */
  const [codes, setCodes] = useState<SharedCode[] | "failed" | null>(null);
  const loadCodes = useCallback(() => { if (member) backend.loadouts.shared().then(setCodes, () => setCodes("failed")); else setCodes(null); }, [backend, member]);
  useEffect(loadCodes, [loadCodes]);
  const [stopping, setStopping] = useState<string | null>(null);
  /** Where the focus goes once a code's row is gone: the next code, or "" for the heading. */
  const [after, setAfter] = useState<string | null>(null);
  /** One was stopped here, so the section stays to say there is none left. */
  const [stopped, setStopped] = useState(false);
  const section = useRef<HTMLElement>(null);
  useEffect(() => {
    if (after === null) return;
    section.current?.querySelector<HTMLElement>(after ? `[data-code="${after}"] button` : "h2")?.focus();
    setAfter(null); // once: a later reload leaves the focus where the person has it
  }, [after]);
  const [edit, setEdit] = useState<{ id: string; name: string } | null>(null);
  const run = async (fn: () => Promise<unknown>, ok?: string) => {
    const done = (await act(async () => { await fn(); return true; }, ok)) === true;
    if (done) await refresh();
    return done;
  };
  const exportOne = async (l: Loadout) => {
    const dir = await backend.system.pickFolder();
    if (dir) await run(() => backend.loadouts.exportTo(l.id, `${dir}/${fileName(l.name)}.hzloadout`), "Loadout exported");
  };
  const shareOne = async (l: Loadout) => {
    if (!member) return setAskSignIn(true);
    setSharing(true);
    const s = await act(() => backend.loadouts.share(l.id));
    setSharing(false);
    if (s) { setShared({ ...s, name: l.name }); loadCodes(); }
  };
  const copy = async (text: string, done: string) => (await act(async () => { await navigator.clipboard.writeText(text); return true; }, done)) === true;
  const stopSharing = async (code: string) => {
    if ((await act(async () => { await backend.loadouts.unshare(code); return true; }, "The code no longer opens")) !== true) return;
    if (!Array.isArray(codes)) return loadCodes();
    const at = codes.findIndex((c) => c.code === code);
    const left = codes.filter((c) => c.code !== code);
    setCodes(left);
    setStopped(true);
    setAfter(left[Math.min(Math.max(at, 0), left.length - 1)]?.code ?? "");
  };
  const importFrom = useImportLoadout();
  const importOne = async () => {
    const path = await backend.system.pickFile(["hzloadout"]);
    if (path) await importFrom(path);
  };

  return (
    <div className="page wide">
      <div className="row-between"><h1>Loadouts</h1><button type="button" className="btn" onClick={() => void importOne()}>Import loadout</button></div>
      <p className="muted small">A loadout remembers which mods are on, their order, options and pinned versions.</p>
      <form className="toolbar" onSubmit={(e) => { e.preventDefault(); void run(() => backend.loadouts.create(name), "Loadout created").then((ok) => { if (ok) setName(""); }); }}>
        <label className="grow"><span className="sr-only">New loadout name</span><input className="input" placeholder="New loadout name" value={name} onChange={(e) => setName(e.target.value)} /></label>
        <button type="submit" className="btn btn-primary" disabled={!name.trim()}>Create</button>
      </form>
      {loadouts.length === 0 ? <Empty title="No loadouts yet">Create one to save your current setup.</Empty> : (
        <ul className="rows">
          {loadouts.map((l) => (
            <li key={l.id} className={`row-card${l.active ? " is-active" : ""}`}>
              <div className="grow">{edit?.id === l.id ? (
                <form className="ws-row" onSubmit={(e) => { e.preventDefault(); void run(() => backend.loadouts.rename(l.id, edit.name), "Loadout renamed").then((ok) => { if (ok) setEdit(null); }); }} onKeyDown={(e) => { if (e.key === "Escape") setEdit(null); }}>
                  <label><span className="sr-only">New name for {l.name}</span><input className="input" autoFocus maxLength={60} value={edit.name} onChange={(e) => setEdit({ id: l.id, name: e.target.value })} /></label>
                  <button type="submit" className="btn btn-s btn-primary" disabled={!edit.name.trim()}>Save</button>
                  <button type="button" className="btn btn-s btn-ghost" onClick={() => setEdit(null)}>Cancel</button>
                </form>
              ) : <strong>{l.name}</strong>} {l.active && <span className="status status-ok">Active</span>}<br /><span className="muted small">{l.enabledCount} {l.enabledCount === 1 ? "mod" : "mods"} on{l.active ? " · what you play with now" : ""}</span>
                {(l.missing?.length ?? 0) > 0 && <><br /><span className="small text-warn">Not installed, so left out: {l.missing!.join(", ")}. </span> <button type="button" className="btn btn-s" onClick={() => { for (const m of l.missing!) void get(m); }}>{l.missing!.length === 1 ? "Get it" : "Get them"}</button></>}
                {(l.revokedPins?.length ?? 0) > 0 && <><br /><span className="small text-warn">Pins a revoked version ({l.revokedPins!.join(", ")}): the newest safe version runs instead.</span></>}
              </div>
              <button type="button" className="btn btn-s btn-primary" disabled={l.active} aria-label={`Activate ${l.name}`} onClick={() => void activate(l.id)}>Activate</button>
              <button type="button" className="btn btn-s btn-ghost" aria-label={`Rename ${l.name}`} onClick={() => setEdit({ id: l.id, name: l.name })}>Rename</button>
              <button type="button" className="btn btn-s btn-ghost" aria-label={`Duplicate ${l.name}`} onClick={() => void run(() => backend.loadouts.duplicate(l.id), "Loadout duplicated")}>Duplicate</button>
              <button type="button" className="btn btn-s btn-ghost" aria-label={`Export ${l.name}`} onClick={() => void exportOne(l)}>Export</button>
              <button type="button" className="btn btn-s btn-ghost" aria-label={`Share ${l.name}`} disabled={sharing} onClick={() => void shareOne(l)}>Share</button>
              <button type="button" className="btn btn-s btn-ghost btn-danger" aria-label={`Delete ${l.name}`} onClick={() => setDel(l)}>Delete</button>
            </li>
          ))}
        </ul>
      )}
      {(codes === "failed" || (Array.isArray(codes) && (codes.length > 0 || stopped))) && (
        <section aria-label="Your shared codes" ref={section}>
          <h2 tabIndex={-1}>Your shared codes</h2>
          {codes === "failed" ? <p className="note note-warn" role="alert">Could not load your shared codes. <button type="button" className="btn btn-s" onClick={loadCodes}>Retry</button></p> : codes.length === 0 ? <p className="muted small">You are not sharing anything now.</p> : (
            <ul className="rows">
              {codes.map((c) => (
                <li key={c.code} className="row-card" data-code={c.code}>
                  <div className="grow"><strong className="mono">{c.code}</strong> {c.title}<br /><span className="muted small">{c.mods.length ? c.mods.join(", ") : "No mod in it can be opened right now."}</span></div>
                  <CopyButton className="btn btn-s btn-ghost" label={`Copy code ${c.code}`} copy={() => copy(c.code, "Code copied")}>Copy code</CopyButton>
                  <CopyButton className="btn btn-s btn-ghost" label={`Copy web link of ${c.code}`} copy={() => copy(webLink(c.code), "Link copied")}>Copy web link</CopyButton>
                  <button type="button" className="btn btn-s btn-ghost btn-danger" aria-label={`Stop sharing ${c.code}`} onClick={() => setStopping(c.code)}>Stop sharing</button>
                </li>
              ))}
            </ul>
          )}
        </section>
      )}
      {stopping && <Confirm title={`Stop sharing ${stopping}?`} confirmLabel="Stop sharing" onClose={() => setStopping(null)} onConfirm={() => void stopSharing(stopping)}><p>The code and its web page stop opening for everyone. Your loadout stays.</p></Confirm>}
      {askSignIn && (
        <Modal title="Sign in to share" onClose={() => setAskSignIn(false)}>
          <p>A code belongs to an account, so that you can find it again and take it back. Signing in is free and your loadouts stay as they are.</p>
          <div className="toolbar">
            <button type="button" className="btn btn-primary" onClick={() => navigate("/sign-in")}>Sign in</button>
            <button type="button" className="btn btn-ghost" onClick={() => setAskSignIn(false)}>Not now</button>
          </div>
        </Modal>
      )}
      {shared && (
        <Modal title={`Share “${shared.name}”`} onClose={() => setShared(null)}>
          <p>Your friend types <strong className="mono share-code">{shared.code}</strong> into the search of Discover, or opens <span className="mono">{webLink(shared.code)}</span>, which also says how to get HorizonMods. They choose what to install.</p>
          <div className="toolbar">
            <CopyButton className="btn btn-primary" copy={() => copy(shared.code, "Code copied")}>Copy code</CopyButton>
            <CopyButton className="btn" copy={() => copy(webLink(shared.code), "Link copied")}>Copy web link</CopyButton>
          </div>
          <p className="small">In it ({shared.shared.length}): {shared.shared.join(", ")}.</p>
          {shared.leftOut.length > 0 && (
            <div className="note note-warn" role="note">
              <strong>Left out ({shared.leftOut.length})</strong>
              <ul aria-label="Left out">{shared.leftOut.map((m, i) => <li key={i}>{m.title}: {m.why}</li>)}</ul>
            </div>
          )}
          <p className="small muted">Only the mods that are on are shared, not their versions, options or order. Anyone with the code sees the loadout’s name and your user name.</p>
          <button type="button" className="btn btn-s btn-ghost btn-danger" onClick={() => { setStopping(shared.code); setShared(null); }}>Stop sharing</button>
        </Modal>
      )}
      {del && <Confirm title={`Delete “${del.name}”?`} confirmLabel="Delete" onClose={() => setDel(null)} onConfirm={() => void run(() => backend.loadouts.remove(del.id), "Loadout deleted")}><p>Your installed mods are not touched.</p></Confirm>}
    </div>
  );
}

/** A loadout's name as a file name: without the characters a folder path or Windows gives a meaning. */
export function fileName(name: string): string {
  const safe = name.replace(/[<>:"/\\|?*\p{Cc}]/gu, "-").replace(/^[. ]+|[. ]+$/g, "");
  return /^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i.test(safe) ? `_${safe}` : safe || "loadout";
}

/** What the player should know about a loadout they just imported. */
export function importNotes(l: Loadout): string[] {
  const notes: string[] = [];
  const missing = l.missing ?? [];
  if (missing.length) notes.push(`${missing.length === 1 ? "1 mod isn't" : `${missing.length} mods aren't`} installed and will be left out until you install ${missing.length === 1 ? "it" : "them"} from Discover: ${missing.join(", ")}.`);
  const dropped = l.droppedPins ?? [];
  if (dropped.length) notes.push(`Pinned ${dropped.length === 1 ? "version was" : "versions were"} revoked by HorizonMods moderators, so the newest safe version will be used: ${dropped.join(", ")}.`);
  const lost = l.droppedOptions ?? [];
  if (lost.length) notes.push(`Saved options of ${lost.join(", ")} could not be checked, so ${lost.length === 1 ? "it starts" : "they start"} with the default ones.`);
  return notes;
}
