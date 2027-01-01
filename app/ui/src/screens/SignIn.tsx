import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useNavigate } from "react-router";
import { Cover } from "../components/ui";
import type { CreatorProfile, CreatorStatus, MyLook } from "../ipc/contract";
import { ProfileMods, compact } from "../components/ModView";
import { EditableImage } from "../components/ImageEdit";
import { DecisionsPanel } from "../components/DecisionsPanel";
import { ConfirmBanner, SecurityPanel } from "../components/SecurityPanel";
import { useApp, useBackend } from "../state/store";

const PANEL = "https://horizonmods-admin.horizon-gateway.workers.dev";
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
        <Profile handle={account.handle} onSignOut={() => void act(() => backend.account.signOut(), "Signed out").then(refresh)} onSignOutEverywhere={() => void refresh()} />
      ) : (
        <div className="signin-card">
          <Cover ident="horizonmods/workshop" size="panel" />
          <h1>Sign in</h1>
          <p>{reason ?? "Your Garage, Loadouts and Launch work without an account. Sign in to publish in the Workshop, rate mods and follow creators."}</p>
          <p className="small muted">New here? Signing in with Fluxer creates your account. From Fluxer we take your name, account ID and picture (and a banner, if it gives one), never your e-mail or password. While you are signed in, HorizonMods sends the server how long you played with each mod, so it knows whether you can rate it.</p>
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

type Tab = "mods" | "about" | "following" | "decisions" | "security";
const NEEDS_PASSKEY = /confirm with your passkey/i;
const LEVEL: Record<string, CreatorProfile["role"]> = { modder: "moderator", admin: "admin", owner: "host" };
const LABEL: Record<CreatorProfile["role"], string> = { user: "Player", creator: "Creator", moderator: "Moderator", admin: "Admin", host: "Host" };
const TABS = [["mods", "Mods"], ["about", "About"], ["following", "Following"], ["decisions", "Decisions"], ["security", "Security"]] as const;
const joinedOn = (iso: string) => new Date(iso).toLocaleDateString("en-US", { month: "long", year: "numeric", timeZone: "UTC" });

/** The same profile the website shows: banner, avatar, role, numbers and tabs. Following (with Unfollow) is only here, for you. */
function Profile({ handle, onSignOut, onSignOutEverywhere }: { handle: string; onSignOut: () => void; onSignOutEverywhere: () => void }) {
  const backend = useBackend();
  const navigate = useNavigate();
  const act = useApp((s) => s.act);
  const [status, setStatus] = useState<CreatorStatus | null>(null);
  const [me, setMe] = useState<CreatorProfile | null>(null);
  const [unread, setUnread] = useState(false);
  const [following, setFollowing] = useState<string[] | "failed" | null>(null);
  const [askAgain, setAskAgain] = useState(0);
  const followList = useRef<HTMLUListElement>(null);
  const [tab, setTab] = useState<Tab>("mods");
  const [bio, setBio] = useState<string | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const [look, setLook] = useState<MyLook | null>(null);
  const toast = useApp((s) => s.toast);
  const suspended = useApp((s) => s.account.kind === "member" && !!s.account.suspended);
  /** An action that may need the passkey: when the server says so, the confirm banner offers to check it in the browser and try again. */
  const [pending, setPending] = useState<{ fn: () => Promise<unknown>; done: string } | null>(null);
  const run = async (fn: () => Promise<unknown>, done: string) => {
    try {
      await fn();
      setPending(null);
      toast("ok", done);
      return true;
    } catch (e) {
      const m = e instanceof Error ? e.message : String(e);
      if (NEEDS_PASSKEY.test(m)) setPending({ fn, done });
      else toast("error", m);
      return false;
    }
  };
  /** A lock set while this page was open answers the save; ask again so the page shows it. */
  const saveBio = async (text: string) => {
    try {
      setBio(await backend.account.setBio(text));
      setDraft(null);
    } catch (e) {
      toast("error", e instanceof Error ? e.message : String(e));
      void backend.account.look().then(setLook, () => undefined);
    }
  };
  const [badAvatar, setBadAvatar] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    void backend.workshop.creatorStatus().then((s) => live && setStatus(s), () => undefined);
    void backend.catalog.creator(handle).then((p) => live && setMe(p), () => live && setUnread(true));
    void backend.account.look().then((l) => live && setLook(l), () => undefined);
    return () => { live = false; };
  }, [backend, handle]);
  useEffect(() => {
    let live = true;
    setFollowing(null);
    void backend.catalog.following().then((f) => live && setFollowing([...f.creators, ...f.mods]), () => live && setFollowing("failed"));
    return () => { live = false; };
  }, [backend, handle, askAgain]);
  const readAgain = () => { setUnread(false); void backend.catalog.creator(handle).then(setMe, () => setUnread(true)); };
  const role: CreatorProfile["role"] = me?.role ?? (status?.role === "staff" ? (LEVEL[status.level] ?? "moderator") : (status?.role ?? "user"));
  const can = role !== "user";
  const open = (path: string) => void backend.system.openUrl(`${SITE}${path}`).catch(() => undefined);
  const unfollow = (h: string, n: number) => void act(async () => { await backend.catalog.unfollow(h); return true; }).then((ok) => {
    if (!ok) return;
    setFollowing((l) => (Array.isArray(l) ? l.filter((x) => x !== h) : l));
    // the row goes away with its button: on to the next one, or to the tab after the last
    setTimeout(() => { const left = followList.current?.querySelectorAll<HTMLElement>(".btn"); (left?.[Math.min(n, left.length - 1)] ?? document.getElementById("ptab-following"))?.focus(); });
  });
  const mods = me?.mods ?? [];
  const locked = look?.locked;
  return (
    <div className="signin-card profile">
      <div data-motion="" className="motion-area">
      <EditableImage kind="banner" handle={handle} mayUpload={can} look={look} onLook={setLook}>
        {(look ? look.banner : me?.banner) ? <img className="cover cover-panel cover-img" src={(look ? look.banner : me?.banner)!} alt="" /> : <Cover ident={((look ? look.theme : me?.theme)) ? `theme/${(look ? look.theme : me?.theme)}` : `creator/${handle}`} size="panel" />}
      </EditableImage>
      <div className="profile-top">
        <EditableImage kind="avatar" handle={handle} mayUpload={can} look={look} onLook={setLook}>
        <span className={`profile-av${me?.verified ? " verified" : ""}`} aria-hidden="true">
          {((look ? look.avatar : me?.avatar)) && ((look ? look.avatar : me?.avatar)) !== badAvatar ? <img src={((look ? look.avatar : me?.avatar))!} alt="" referrerPolicy="no-referrer" onError={() => setBadAvatar(((look ? look.avatar : me?.avatar)) ?? null)} /> : handle.slice(0, 1).toUpperCase()}
        </span>
        </EditableImage>
        <div className="grow">
          <h1>{me?.name || handle}</h1>
          <p className="muted small">@{handle} <span className={`pill${can ? " ok" : ""}`}>{LABEL[role]}</span></p>
        </div>
        <div className="profile-actions">
          <button type="button" className="btn" onClick={() => open(`/creators/${handle}`)}>View public page</button>
          {status?.role === "staff" && <button type="button" className="btn" onClick={() => void backend.system.openUrl(PANEL).catch(() => undefined)}>Open admin panel</button>}
          <button type="button" className="btn" onClick={onSignOut}>Sign out</button>
          <button type="button" className="btn btn-ghost" title="Ends your session on every device, including the website" onClick={() => { setTab("security"); void run(async () => { await backend.account.signOutEverywhere(); onSignOutEverywhere(); }, "Signed out everywhere"); }}>Sign out everywhere</button>
        </div>
      </div>
      </div>
      {locked && <p className="note note-warn" role="note"><strong>A moderator locked your picture, banner and bio</strong>{locked.reason && <span>Reason: {locked.reason}</span>}<span>You can't change them until a moderator unlocks them. Everything else in your account works as before.</span></p>}
      {draft === null || locked ? (
        <p className="profile-bio">
          {(bio ?? me?.bio) || (!locked && me && <span className="muted">Add a line about yourself.</span>)}
          {!locked && (me || bio !== null) && <button type="button" className="linkish" onClick={() => setDraft((bio ?? me?.bio) ?? "")}>{(bio ?? me?.bio) ? "Edit" : "Add"}</button>}
        </p>
      ) : (
        <form className="profile-bio-edit" onSubmit={(e) => { e.preventDefault(); void saveBio(draft); }}>
          <label htmlFor="bio-line">Your line</label>
          <input id="bio-line" value={draft} maxLength={160} autoFocus onChange={(e) => setDraft(e.target.value)} />
          <span className="muted small">{draft.length}/160</span>
          <button type="submit" className="btn btn-primary">Save</button>
          <button type="button" className="btn" onClick={() => setDraft(null)}>Cancel</button>
        </form>
      )}
      <ul className="profile-stats" aria-label="Statistics">
        {can && me && <><li><b>{compact(me.followers)}</b> {me.followers === 1 ? "follower" : "followers"}</li><li><b>{me.modCount}</b> {me.modCount === 1 ? "mod" : "mods"}</li><li><b>{compact(me.installs)}</b> installs</li></>}
        {me && <li>Joined {joinedOn(me.joined)}</li>}
      </ul>
      {pending && <ConfirmBanner site={SITE} onRetry={() => void run(pending.fn, pending.done)} onCancel={() => setPending(null)} />}
      <div className="profile-tabs" role="tablist" aria-label="Profile sections" onKeyDown={(e: KeyboardEvent) => {
        const to = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
        if (!to) return;
        e.preventDefault();
        const next = TABS[(TABS.findIndex(([k]) => k === tab) + to + TABS.length) % TABS.length]![0];
        setTab(next);
        requestAnimationFrame(() => document.getElementById(`ptab-${next}`)?.focus());
      }}>
        {TABS.map(([k, label]) => (
          <button key={k} id={`ptab-${k}`} type="button" role="tab" aria-selected={tab === k} aria-controls="profile-panel" tabIndex={tab === k ? 0 : -1} className={tab === k ? "on" : ""} onClick={() => setTab(k)}>
            {label}
            {k === "mods" && mods.length > 0 && <span className="count">{mods.length}</span>}
            {k === "following" && Array.isArray(following) && <span className="count">{following.length}</span>}
          </button>
        ))}
      </div>
      <div className="profile-body" id="profile-panel" role="tabpanel" aria-labelledby={`ptab-${tab}`} key={tab}>
        {(tab === "mods" || tab === "about") && !me && (unread && suspended ? <p className="small">Your profile is not shown while your account is suspended.</p> : unread ? (
          <div role="alert"><p className="small">Could not load your profile.</p><button type="button" className="btn" onClick={readAgain}>Try again</button></div>
        ) : <div className="skel-row" aria-busy="true" />)}
        {tab === "mods" && me && (mods.length > 0 ? (
          <ProfileMods mods={mods} open={(ident) => navigate(`/discover?mod=${ident}`)} />
        ) : (
          <p className="small muted">{can ? "You have not published a mod yet. Build and publish in the Workshop; a second person reviews it first." : "Publishing is open to approved creators. Apply in the Workshop."}</p>
        ))}
        {tab === "decisions" && <DecisionsPanel suspended={suspended} />}
        {tab === "security" && <SecurityPanel run={run} openSite={open} onEverywhere={() => void run(async () => { await backend.account.signOutEverywhere(); onSignOutEverywhere(); }, "Signed out everywhere")}
          handle={handle} onDelete={(typed) => void run(async () => { await backend.account.deleteAccount(typed); onSignOutEverywhere(); }, "Your account was deleted")} />}
        {tab === "about" && me && (
          <dl className="profile-about">
            <dt>Role</dt><dd>{LABEL[role]}</dd>
            <dt>Joined</dt><dd>{joinedOn(me.joined)}</dd><dt>Mods</dt><dd>{me.modCount}</dd><dt>Installs</dt><dd>{me.installs.toLocaleString("en-US")}</dd><dt>Followers</dt><dd>{me.followers.toLocaleString("en-US")}</dd>
          </dl>
        )}
        {tab === "following" && (following === null ? <p className="small muted">Loading…</p> : following === "failed" ? (
          <div role="alert"><p className="small">Could not load who you follow.</p><button type="button" className="btn" onClick={() => setAskAgain((n) => n + 1)}>Try again</button></div>
        ) : following.length === 0 ? (
          <p className="small muted">You follow no one yet. Press Follow on a creator's page or on a mod.</p>
        ) : (
          <ul className="profile-follow" ref={followList}>
            {following.map((h, n) => (
              <li key={h}>
                {h.includes("/") ? <button type="button" className="linkish mono" onClick={() => navigate(`/discover?mod=${h}`)}>{h}</button> : <button type="button" className="linkish" onClick={() => navigate(`/creator/${h}`)}>@{h}</button>}
                <button type="button" className="btn btn-ghost" onClick={() => unfollow(h, n)}>Unfollow</button>
              </li>
            ))}
          </ul>
        ))}
      </div>
    </div>
  );
}
