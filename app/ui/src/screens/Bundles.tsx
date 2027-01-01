import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import type { BundleList } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";
import { useAgain } from "../lib/again";

/** The public sets of mods. Opening one installs nothing. */
export function Bundles() {
  const backend = useBackend();
  const navigate = useNavigate();
  const online = useApp((s) => s.online);
  const [items, setItems] = useState<BundleList["items"] | null>(null);
  const [total, setTotal] = useState(0);
  const [page, setPage] = useState(1);
  const [err, setErr] = useState<string | null>(null);
  const [again, setAgain] = useState(0);
  useAgain(() => { setPage(1); setAgain((n) => n + 1); });
  useEffect(() => {
    let live = true;
    setErr(null);
    backend.catalog.bundles(page).then((r) => {
      if (!live) return;
      setTotal(r.total);
      // by code, so a page asked for twice is not listed twice
      setItems((now) => (page === 1 ? r.items : [...(now ?? []).filter((b) => !r.items.some((x) => x.code === b.code)), ...r.items]));
    }, (e: Error) => { if (live) setErr(e.message); });
    return () => { live = false; };
  }, [backend, page, online, again]);
  return (
    <div className="signin">
      <div className="signin-card profile">
        <div className="profile-top">
          <div className="grow"><h1>Bundles</h1><p className="muted small">Sets of mods that creators put together. Opening one installs nothing.</p></div>
          <div className="profile-actions"><button type="button" className="btn btn-ghost" onClick={() => navigate("/discover")}>Back to Discover</button></div>
        </div>
        {err && <p role="alert" className="status-bad">{err} <button type="button" className="btn btn-s" onClick={() => setAgain(again + 1)}>Try again</button></p>}
        {!err && items === null && <div className="skel-row" aria-busy="true" />}
        {items?.length === 0 && <p className="muted small">No bundles yet.</p>}
        {!!items?.length && (
          <ul className="sv-list bundle-list" aria-label="Bundles">
            {items.map((b) => {
              const names = b.idents.map((i) => b.titles[i] ?? i);
              return (
                <li key={b.code}>
                  <span><strong>{b.title}</strong> <span className="muted small">by {b.curator} · {b.idents.length} {b.idents.length === 1 ? "mod" : "mods"}</span>
                    <br /><span className="muted small">{names.slice(0, 4).join(", ")}{names.length > 4 ? ` and ${names.length - 4} more` : ""}</span></span>
                  <button type="button" className="btn btn-s" aria-label={`Open the bundle ${b.title}`} onClick={() => navigate(`/bundle/${b.code}`)}>Open</button>
                </li>
              );
            })}
          </ul>
        )}
        {items && items.length < total && <button type="button" className="btn" onClick={() => setPage(page + 1)}>Show more</button>}
      </div>
    </div>
  );
}
