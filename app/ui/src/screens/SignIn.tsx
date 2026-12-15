import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useNavigate } from "react-router";
import { Cover } from "../components/ui";
import type { CreatorProfile, CreatorStatus, MyLook } from "../ipc/contract";
import { compact } from "../components/ModView";
import { shrink } from "../lib/shrink";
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

type Tab = "mods" | "about" | "following";
const LEVEL: Record<string, CreatorProfile["role"]> = { modder: "moderator", admin: "admin", owner: "host" };
const LABEL: Record<CreatorProfile["role"], string> = { user: "Player", creator: "Creator", moderator: "Moderator", admin: "Admin", host: "Host" };
const TABS = [["mods", "Mods"], ["about", "About"], ["following", "Following"]] as const;
const THEMES = ["", ...Array.from({ length: 12 }, (_, i) => `t${i + 1}`)];
const joinedOn = (iso: string) => new Date(iso).toLocaleDateString("en-US", { month: "long", year: "numeric", timeZone: "UTC" });

/** The same profile the website shows: banner, avatar, role, numbers and tabs. Following (with Unfollow) is only here, for you. */
function Profile({ handle, onSignOut }: { handle: string; onSignOut: () => void }) {
  const backend = useBackend();
  const navigate = useNavigate();
  const [status, setStatus] = useState<CreatorStatus | null>(null);
  const [me, setMe] = useState<CreatorProfile | null>(null);
  const [following, setFollowing] = useState<string[] | null>(null);
  const [tab, setTab] = useState<Tab>("mods");
  const [bio, setBio] = useState<string | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const [look, setLook] = useState<MyLook | null>(null);
  const [customizing, setCustomizing] = useState(false);
  const [note, setNote] = useState("");
  const avatarFile = useRef<HTMLInputElement>(null);
  const bannerFile = useRef<HTMLInputElement>(null);
  const [badAvatar, setBadAvatar] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    void backend.workshop.creatorStatus().then((s) => live && setStatus(s), () => undefined);
    void backend.catalog.creator(handle).then((p) => live && setMe(p), () => undefined);
    void backend.account.look().then((l) => live && setLook(l), () => undefined);
    void backend.catalog.following().then((f) => live && setFollowing(f.creators), () => live && setFollowing([]));
    return () => { live = false; };
  }, [backend, handle]);
  const role: CreatorProfile["role"] = me?.role ?? (status?.role === "staff" ? (LEVEL[status.level] ?? "moderator") : (status?.role ?? "user"));
  const can = role !== "user";
  const open = (path: string) => void backend.system.openUrl(`${SITE}${path}`).catch(() => undefined);
  const unfollow = (h: string) => void backend.catalog.unfollow(h).then(() => setFollowing((l) => (l ?? []).filter((x) => x !== h)), () => undefined);
  const upload = (kind: "avatar" | "banner", file: File | undefined) => {
    if (!file) return;
    setNote("");
    const [w, h, max] = kind === "avatar" ? [256, 256, 140_000] : [1200, 300, 430_000];
    void shrink(file, w, h, max).then((data) => backend.account.setImage(kind, data)).then(setLook, () => setNote("That image could not be used. Try a PNG, JPEG or WebP."));
  };
  const remove = (kind: "avatar" | "banner") => void backend.account.removeImage(kind).then(setLook, () => setNote("Could not remove it."));
  const mods = me?.mods ?? [];
  return (
    <div className="signin-card profile">
      {look?.banner ?? me?.banner ? <img className="cover cover-panel cover-img" src={(look?.banner ?? me?.banner)!} alt="" /> : <Cover ident={(look?.theme ?? me?.theme) ? `theme/${look?.theme ?? me?.theme}` : `creator/${handle}`} size="panel" />}
      <div className="profile-top">
        <span className={`profile-av${me?.verified ? " verified" : ""}`} aria-hidden="true">
          {(look?.avatar ?? me?.avatar) && (look?.avatar ?? me?.avatar) !== badAvatar ? <img src={(look?.avatar ?? me?.avatar)!} alt="" referrerPolicy="no-referrer" onError={() => setBadAvatar((look?.avatar ?? me?.avatar) ?? null)} /> : handle.slice(0, 1).toUpperCase()}
        </span>
        <div className="grow">
          <h1>{me?.name || handle}</h1>
          <p className="muted small">@{handle} <span className={`pill${can ? " ok" : ""}`}>{LABEL[role]}</span></p>
        </div>
        <div className="profile-actions">
          <button type="button" className="btn" aria-expanded={customizing} onClick={() => setCustomizing((v) => !v)}>Customize</button>
          <button type="button" className="btn" onClick={() => open(`/creators/${handle}`)}>View public page</button>
          <button type="button" className="btn" onClick={onSignOut}>Sign out</button>
        </div>
      </div>
      {customizing && look && (
        <section className="customize" aria-label="Customize your profile">
          <div className="customize-row">
            <span className="muted small">Picture</span>
            {([["auto", "Fluxer picture"], ["none", "Letter"]] as const).map(([k, label]) => (
              <label key={k} className="choice"><input type="radio" name="avatar" checked={look.avatarMode === k} onChange={() => void backend.account.setLook({ avatar: k }).then(setLook, () => undefined)} />{label}</label>
            ))}
          </div>
          <div className="themes" role="radiogroup" aria-label="Banner theme">
            {THEMES.map((t) => (
              <button key={t || "default"} type="button" role="radio" aria-checked={look.bannerMode === "theme" && look.theme === t} aria-label={t ? `Theme ${t.slice(1)}` : "Default theme"} className={`theme${look.bannerMode === "theme" && look.theme === t ? " on" : ""}`} onClick={() => void backend.account.setLook({ banner: "theme", theme: t }).then(setLook, () => undefined)}>
                <Cover ident={t ? `theme/${t}` : `creator/${handle}`} size="thumb" />
              </button>
            ))}
          </div>
          {can ? (
            <div className="customize-row">
              <input ref={avatarFile} type="file" accept="image/png,image/jpeg,image/webp" hidden onChange={(e) => { upload("avatar", e.target.files?.[0]); e.target.value = ""; }} />
              <input ref={bannerFile} type="file" accept="image/png,image/jpeg,image/webp" hidden onChange={(e) => { upload("banner", e.target.files?.[0]); e.target.value = ""; }} />
              <button type="button" className="btn" onClick={() => avatarFile.current?.click()}>{look.avatarMode === "upload" ? "Replace picture" : "Upload picture"}</button>
              {look.avatarMode === "upload" && <button type="button" className="btn btn-ghost" onClick={() => remove("avatar")}>Remove picture</button>}
              <button type="button" className="btn" onClick={() => bannerFile.current?.click()}>{look.bannerMode === "upload" ? "Replace banner" : "Upload banner"}</button>
              {look.bannerMode === "upload" && <button type="button" className="btn btn-ghost" onClick={() => remove("banner")}>Remove banner</button>}
            </div>
          ) : (
            <p className="small muted">Own pictures and banners are for creators. Apply in the Workshop.</p>
          )}
          {note && <p role="alert" className="small field-error">{note}</p>}
        </section>
      )}
      {draft === null ? (
        <p className="profile-bio">
          {(bio ?? me?.bio) || <span className="muted">Add a line about yourself.</span>}
          <button type="button" className="linkish" onClick={() => setDraft((bio ?? me?.bio) ?? "")}>{(bio ?? me?.bio) ? "Edit" : "Add"}</button>
        </p>
      ) : (
        <form className="profile-bio-edit" onSubmit={(e) => { e.preventDefault(); void backend.account.setBio(draft).then((saved) => { setBio(saved); setDraft(null); }, () => undefined); }}>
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
            {k === "following" && following && <span className="count">{following.length}</span>}
          </button>
        ))}
      </div>
      <div className="profile-body" id="profile-panel" role="tabpanel" aria-labelledby={`ptab-${tab}`} key={tab}>
        {tab === "mods" && (!me && !status ? <div className="skel-row" aria-busy="true" /> : mods.length > 0 ? (
          <ul className="profile-mods">
            {mods.map((m) => (
              <li key={m.ident}>
                <button type="button" onClick={() => navigate(`/discover?mod=${m.ident}`)}>
                  <strong>{m.title}</strong>
                  <span className="muted small">{m.class} · {compact(m.installs)} installs{m.rating ? ` · ★ ${m.rating.toFixed(1)}` : ""}</span>
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="small muted">{can ? "You have not published a mod yet. Build and publish in the Workshop; a second person reviews it first." : "Publishing is open to approved creators. Apply in the Workshop."}</p>
        ))}
        {tab === "about" && (
          <dl className="profile-about">
            <dt>Role</dt><dd>{LABEL[role]}</dd>
            {me && <><dt>Joined</dt><dd>{joinedOn(me.joined)}</dd><dt>Mods</dt><dd>{me.modCount}</dd><dt>Installs</dt><dd>{me.installs.toLocaleString("en-US")}</dd><dt>Followers</dt><dd>{me.followers.toLocaleString("en-US")}</dd></>}
          </dl>
        )}
        {tab === "following" && (following === null ? <p className="small muted">Loading…</p> : following.length === 0 ? (
          <p className="small muted">You follow no one yet. Open a creator's page from a mod and press Follow on the website.</p>
        ) : (
          <ul className="profile-follow">
            {following.map((h) => (
              <li key={h}>
                <button type="button" className="linkish" onClick={() => open(`/creators/${h}`)}>@{h}</button>
                <button type="button" className="btn btn-ghost" onClick={() => unfollow(h)}>Unfollow</button>
              </li>
            ))}
          </ul>
        ))}
      </div>
    </div>
  );
}
