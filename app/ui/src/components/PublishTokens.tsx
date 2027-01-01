import { CopyButton } from "./CopyButton";
import { useCallback, useEffect, useRef, useState } from "react";
import type { PublishToken } from "../ipc/contract";
import { useOnce } from "../lib/once";
import { useApp, useAppStore, useBackend } from "../state/store";
import { Confirm } from "./ui";

const DOCS = "https://horizonmods.horizon-gateway.workers.dev/docs#ci";
const day = (iso: string) => new Date(iso).toLocaleDateString("en-GB", { year: "numeric", month: "short", day: "numeric" });

/** Publish tokens of one mod: what a script or CI (GitHub Actions) uses to send new versions to review without the app. */
export function PublishTokens({ ident, verified = true }: { ident: string; verified?: boolean }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [tokens, setTokens] = useState<PublishToken[] | "failed" | null>(null);
  const [name, setName] = useState("");
  const [days, setDays] = useState(30);
  /** The token just made: the server never says it again. Kept in the app until dismissed, so another tab does not lose it. */
  const made = useApp((s) => s.newTokens[ident] ?? null);
  const setMade = useApp((s) => s.keepToken);
  const [revoking, setRevoking] = useState<PublishToken | null>(null);
  const store = useAppStore();
  const load = useCallback(() => {
    // asked before the list is: one made while it is on its way is not in it, and is not gone
    const had = store.getState().newTokens[ident]?.id;
    backend.workshop.tokens(ident).then((list) => {
      setTokens(list);
      // revoked elsewhere (or with a sign-in): a dead token is not offered for copying
      if (had && store.getState().newTokens[ident]?.id === had && !list.some((t) => t.id === had)) setMade(ident, null);
    }, () => setTokens("failed"));
  }, [backend, ident, store, setMade]);
  useEffect(load, [load]);
  const shown = useRef<HTMLInputElement>(null);
  useEffect(() => { shown.current?.select(); }, [made]);
  const [, once] = useOnce();
  const create = () => void once(() => act(async () => {
    const t = await backend.workshop.createToken(ident, name.trim(), days);
    setMade(ident, { id: t.id, name: t.name, token: t.token });
    setName("");
    load();
  }));
  return (
    <section className="ws-card ws-tokens" aria-label="Publish tokens">
      <h3>Publish tokens</h3>
      <p className="ws-help">A token lets a script or CI, such as GitHub Actions, send a new version of this mod from your verified repository to review. It can do nothing else, and every version is reviewed as usual. Anyone who has it can do that, so keep it in your CI&apos;s secrets, never in the repository.</p>
      <p><button type="button" className="linkish" onClick={() => void backend.system.openUrl(DOCS)}>How to use it, with an example workflow</button></p>
      {made && (
        <div className="note note-warn ws-token-new" role="status">
          <strong>Copy the token &quot;{made.name}&quot; now. It is not shown again.</strong>
          <input ref={shown} className="input mono" readOnly aria-label="New publish token" value={made.token} onFocus={(e) => e.target.select()} />
          <div className="toolbar">
            <CopyButton className="btn btn-s" copy={async () => (await act(async () => { await navigator.clipboard.writeText(made.token); return true; }, "Token copied")) === true}>Copy</CopyButton>
            <button type="button" className="btn btn-s btn-ghost" onClick={() => setMade(ident, null)}>Done</button>
          </div>
        </div>
      )}
      {tokens === null ? <p className="muted small">Loading</p> : tokens === "failed" ? <p className="ws-help">Could not load the list. <button type="button" className="btn btn-s btn-ghost" onClick={load}>Retry</button></p> : tokens.length === 0 && <p className="muted small">No tokens.</p>}
      <ul className="mv-list">{(Array.isArray(tokens) ? tokens : []).map((t) => (
        <li key={t.id}><strong>{t.name}</strong> <span className="muted small">expires {day(t.expiresAt)}, {t.lastUsedAt ? `last used ${day(t.lastUsedAt)}` : "not used yet"}</span> <button type="button" className="btn btn-s btn-ghost" aria-label={`Revoke ${t.name}`} onClick={() => setRevoking(t)}>Revoke</button></li>
      ))}</ul>
      {revoking && <Confirm title={`Revoke ${revoking.name}?`} confirmLabel="Revoke" onClose={() => setRevoking(null)} onConfirm={() => { const t = revoking; setRevoking(null); void act(async () => { await backend.workshop.revokeToken(ident, t.id); if (made?.id === t.id) setMade(ident, null); load(); }, "Token revoked"); }}><p>Whatever uses it stops being able to send versions, at once.</p></Confirm>}
      {!verified && <p className="ws-note small" role="status">A token sends from your verified repository, and you have none yet: verify one in the Repository card first.</p>}
      <form className="toolbar ws-inline" onSubmit={(e) => { e.preventDefault(); if (name.trim() && verified) create(); }}>
        <label className="field">Token name<input className="input" value={name} maxLength={40} placeholder="GitHub Actions" onChange={(e) => setName(e.target.value)} /></label>
        <label className="field">Lasts<select className="input" value={days} onChange={(e) => setDays(Number(e.target.value))}>{[7, 30, 90].map((d) => <option key={d} value={d}>{d} days</option>)}</select></label>
        <button type="submit" className="btn btn-s" disabled={!name.trim() || !verified}>Make token</button>
      </form>
    </section>
  );
}
