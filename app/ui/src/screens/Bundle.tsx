import type { ModDetail } from "@horizon/contracts";
import { useEffect, useRef, useState } from "react";
import { useNavigate, useParams } from "react-router";
import { ReportModal } from "../components/Feedback";
import { ModTile, modLook } from "../components/ModView";
import { useInstallState } from "../lib/installState";
import type { Bundle as Shared } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";

/**
 * A set of mods somebody put together, opened from its link (horizon://bundle/DUSK23) or its code. Opening it installs nothing:
 * that is the person's own click, for all of them or one by one.
 */
export function Bundle() {
  const { code = "" } = useParams();
  const backend = useBackend();
  const navigate = useNavigate();
  const account = useApp((s) => s.account);
  const build = useApp((s) => s.game?.installs.find((i) => i.id === s.game?.activeId)?.build ?? null);
  const install = useApp((s) => s.installFromCatalog);
  const installMany = useApp((s) => s.installMany);
  const toast = useApp((s) => s.toast);
  const refresh = useApp((s) => s.refresh);
  const stateOf = useInstallState();
  const [b, setB] = useState<Shared | null>(null);
  const [mods, setMods] = useState<ModDetail[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [again, setAgain] = useState(0);
  const online = useApp((s) => s.online);
  const [busy, setBusy] = useState(false);
  const [reporting, setReporting] = useState(false);
  const act = useApp((s) => s.act);
  /** The loadout made from this set, once it was. */
  const [kept, setKept] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setB(null); setMods(null); setErr(null);
    backend.catalog.bundle(code).then(async (x) => {
      if (!live) return;
      setB(x);
      // one that cannot be opened right now is left out, the others still show
      const all = await Promise.all(x.idents.map((i) => backend.catalog.detail(i).catch(() => null)));
      if (live) setMods(all.filter((m) => m !== null));
    }, (e: Error) => { if (live) setErr(e.message); });
    return () => { live = false; };
  }, [backend, code, again]);
  // the connection is back: one that could not be opened is asked for again, one that is open stays as it is
  const failed = useRef(false);
  failed.current = err !== null;
  useEffect(() => { if (online && failed.current) setAgain((n) => n + 1); }, [online]);

  if (err) return <div className="signin"><div className="note signin-note"><h2>Can&apos;t open this bundle</h2><p className="small">{err}</p><div className="row-end start"><button type="button" className="btn" onClick={() => navigate("/discover")}>Go to Discover</button><button type="button" className="btn btn-primary" onClick={() => setAgain((n) => n + 1)}>Try again</button></div></div></div>;
  if (!b) return <div className="signin"><div className="signin-card profile" aria-busy="true"><div className="skel-row" /></div></div>;
  const fits = (m: ModDetail) => !build || m.builds.length === 0 || m.builds.includes(build);
  const left = (mods ?? []).filter((m) => stateOf(m.ident) === "available" && fits(m));
  const here = mods !== null && mods.length > 0 && mods.every((m) => stateOf(m.ident) === "installed");
  const all = async () => {
    setBusy(true);
    await installMany(left.map((m) => m.ident));
    await refresh();
    setBusy(false);
  };
  const missing = mods === null ? 0 : b.idents.length - mods.length;
  return (
    <div className="signin">
      <div className="signin-card profile">
        <div className="profile-top">
          <div className="grow">
            <h1>{b.title}</h1>
            <p className="muted small">by <button type="button" className="linkish" onClick={() => navigate(`/creator/${b.curator}`)}>{b.curator}</button> · bundle <span className="mono">{b.code}</span></p>
          </div>
          <div className="profile-actions">
            <button type="button" className="btn btn-primary" disabled={busy || left.length === 0} onClick={() => void all()}>{busy ? "Adding" : left.length > 0 ? `Get ${left.length === 1 ? "1 mod" : `all ${left.length} mods`}` : here ? "All installed" : (mods ?? []).some((m) => stateOf(m.ident) === "queued") ? "In Transfers" : "Nothing to add"}</button>
            <button type="button" className="btn" disabled={kept !== null || b.idents.length === 0} onClick={() => void act(() => backend.loadouts.from(b.title, b.idents)).then((l) => { if (l) { setKept(l.name); void refresh(); } })}>Save as a loadout</button>
            {account.kind === "member" && account.handle !== b.curator && <button type="button" className="btn btn-ghost" onClick={() => setReporting(true)}>Report</button>}
          </div>
        </div>
        {kept && <p className="note" role="status">Saved as the loadout “{kept}”. <button type="button" className="btn btn-s" onClick={() => navigate("/loadouts")}>Open Loadouts</button></p>}
        {b.blurb && <p className="profile-bio">{b.blurb}</p>}
        <div className="profile-body">
          {mods === null ? <div className="skel-row" aria-busy="true" /> : mods.length === 0 ? <p className="small muted">None of its mods can be opened right now.</p> : (
            <ul className="profile-mods" aria-label="Mods in this bundle">
              {mods.map((m) => {
                const state = stateOf(m.ident);
                return (
                  <li key={m.ident}><ModTile mod={modLook(m)} open={() => navigate(`/discover?mod=${m.ident}`)} flag={fits(m) ? undefined : "Other build"}
                    foot={<button type="button" className={state === "available" && fits(m) ? "btn btn-primary btn-s" : "btn btn-s"} disabled={state !== "available" || !fits(m)} aria-label={`Get ${m.title}`} onClick={() => void install(m.ident)}>
                      {state === "installed" ? "Installed" : state === "queued" ? "Queued" : fits(m) ? "Get" : "Other build"}
                    </button>} /></li>
                );
              })}
            </ul>
          )}
          {missing > 0 && mods!.length > 0 && <p className="small muted">{missing} {missing === 1 ? "mod" : "mods"} could not be opened right now.</p>}
        </div>
      </div>
      {reporting && <ReportModal kind="bundle" id={b.code} title={`Report ${b.title}`} about="A moderator reads its title and text. The person who made it is not told who reported it." onClose={() => setReporting(false)} />}
    </div>
  );
}
