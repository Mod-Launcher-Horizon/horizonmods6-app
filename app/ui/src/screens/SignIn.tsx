import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import { Cover } from "../components/ui";
import type { CreatorProfile, CreatorStatus } from "../ipc/contract";
import { compact } from "../components/ModView";
import { useApp, useBackend } from "../state/store";

const SITE = "https://horizonmods.horizon-gateway.workers.dev";
const ROLE: Record<string, string> = { user: "Player", creator: "Creator", staff: "Staff" };

/** Account is optional. Reset to stock is always offered, signed in or not, online or not. */
export function SignInPanel({ reason }: { reason?: string }) {
  const backend = useBackend();
  const { account, act, resetToStock, refresh } = { account: useApp((s) => s.account), act: useApp((s) => s.act), resetToStock: useApp((s) => s.resetToStock), refresh: useApp((s) => s.refresh) };
  const navigate = useNavigate();
  const toast = useApp((s) => s.toast);
  return (
    <div className="signin">
      {account.kind === "member" ? (
        <Profile handle={account.handle} onSignOut={() => void act(() => backend.account.signOut(), "Signed out").then(refresh)} />
      ) : (
        <div className="signin-card">
          <Cover ident="horizonmods/workshop" size="panel" />
          <h1>Sign in</h1>
          <p>{reason ?? "Your Garage, Loadouts and Launch work without an account. Sign in to publish in the Workshop, rate mods and follow creators."}</p>
          <p className="small muted">New here? Signing in with Fluxer creates your account. We only read your Fluxer name, never your e-mail or password.</p>
          <div className="toolbar">
            <button type="button" className="btn btn-primary" onClick={() => void act(() => backend.account.signIn().then(() => true)).then((started) => { if (started) toast("info", "Finish signing in in your browser"); return refresh(); })}>Sign in with Fluxer</button>
            <button type="button" className="btn" onClick={() => navigate("/")}>Continue as guest</button>
          </div>
        </div>
      )}
      <section className="note signin-note">
        <h2>Something wrong with the game?</h2>
        <p className="small">Reset to stock puts every original game file back. It needs no account and no internet.</p>
        <button type="button" className="btn" onClick={() => void resetToStock()}>Reset to stock</button>
      </section>
    </div>
  );
}

/** Who you are on HorizonMods: role, your published mods with their numbers, and who you follow. Creators only have the mods part. */
function Profile({ handle, onSignOut }: { handle: string; onSignOut: () => void }) {
  const backend = useBackend();
  const navigate = useNavigate();
  const [status, setStatus] = useState<CreatorStatus | null>(null);
  const [me, setMe] = useState<CreatorProfile | null>(null);
  const [following, setFollowing] = useState<string[] | null>(null);
  useEffect(() => {
    let live = true;
    void backend.workshop.creatorStatus().then((s) => live && setStatus(s), () => undefined);
    void backend.catalog.creator(handle).then((p) => live && setMe(p), () => undefined);
    void backend.catalog.following().then((f) => live && setFollowing(f.creators), () => live && setFollowing([]));
    return () => { live = false; };
  }, [backend, handle]);
  const role = status?.role ?? "user";
  const open = (path: string) => void backend.system.openUrl(`${SITE}${path}`).catch(() => undefined);
  return (
    <div className="signin-card profile">
      <Cover ident="horizonmods/workshop" size="panel" />
      <div className="profile-head">
        <span className="profile-av" aria-hidden="true">{handle.slice(0, 1).toUpperCase()}</span>
        <div className="grow">
          <h1>{me?.name || handle} <span className="pill">{ROLE[role]}{status?.role === "staff" && status.level ? ` · ${status.level}` : ""}</span></h1>
          <p className="muted small">@{handle}{me ? ` · ${compact(me.followers)} ${me.followers === 1 ? "follower" : "followers"} · ${me.modCount} ${me.modCount === 1 ? "mod" : "mods"} · ${compact(me.installs)} installs` : ""}</p>
        </div>
      </div>
      <h2 className="profile-h">Your mods</h2>
      {me && me.mods.length > 0 ? (
        <ul className="profile-mods">
          {me.mods.map((m) => (
            <li key={m.ident}>
              <button type="button" onClick={() => navigate(`/discover?mod=${m.ident}`)}>
                <strong>{m.title}</strong>
                <span className="muted small">{m.class} · {compact(m.installs)} installs{m.rating ? ` · ★ ${m.rating.toFixed(1)}` : ""}</span>
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="small muted">{role === "user" ? "Publishing is open to approved creators. Apply in the Workshop." : "Nothing published yet. Build and publish in the Workshop; a second person reviews it first."}</p>
      )}
      <h2 className="profile-h">Following</h2>
      {following && following.length > 0 ? (
        <ul className="profile-follow">{following.map((h) => <li key={h}><button type="button" className="pill" onClick={() => open(`/creators/${h}`)}>{h}</button></li>)}</ul>
      ) : (
        <p className="small muted">{following === null ? "Loading…" : "You follow no one yet. Open a creator's page from a mod and press Follow on the website."}</p>
      )}
      <div className="toolbar">
        <button type="button" className="btn" onClick={() => open(me ? `/creators/${handle}` : "/account")}>{me ? "View public page" : "Open profile on the website"}</button>
        <button type="button" className="btn" onClick={onSignOut}>Sign out</button>
      </div>
    </div>
  );
}
