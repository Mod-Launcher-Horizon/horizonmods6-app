import { tabKeys } from "../lib/tabs";
import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router";
import { ProfileMods, compact } from "../components/ModView";
import { Cover } from "../components/ui";
import { ReportModal } from "../components/Feedback";
import type { CreatorProfile } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";
import { useAgain } from "../lib/again";

const SITE = "https://horizonmods.horizon-gateway.workers.dev";
const LABEL: Record<CreatorProfile["role"], string> = { user: "Player", creator: "Creator", moderator: "Moderator", admin: "Admin", host: "Host" };
const joinedOn = (iso: string) => new Date(iso).toLocaleDateString("en-US", { month: "long", year: "numeric", timeZone: "UTC" });

/** Someone else's profile, read-only, with Follow. Your own opens the profile under your avatar. */
export function Creator() {
  const { handle = "" } = useParams();
  const backend = useBackend();
  const navigate = useNavigate();
  const account = useApp((s) => s.account);
  const [p, setP] = useState<CreatorProfile | null | "missing">(null);
  const [failed, setFailed] = useState("");
  const [retry, setRetry] = useState(0);
  const act = useApp((s) => s.act);
  const [following, setFollowing] = useState<boolean | null>(null);
  const [tab, setTab] = useState<"mods" | "about">("mods");
  const [reporting, setReporting] = useState(false);
  const [badAvatar, setBadAvatar] = useState(false);
  // the profile stays while it is asked for again, and with it a report someone is writing
  useAgain(() => {
    if (!p || p === "missing") setRetry((n) => n + 1);
    else void backend.catalog.creator(handle).then((x) => setP((now) => (now && now !== "missing" && now.handle === x.handle ? x : now)), () => undefined);
  });
  const me = account.kind === "member" ? account.handle : null;

  useEffect(() => {
    if (me === handle) { navigate("/sign-in", { replace: true }); return; }
    let live = true;
    setP(null);
    setFailed("");
    setBadAvatar(false);
    setFollowing(null); // do not show the last person's Follow state on the next profile
    void backend.catalog.creator(handle).then((x) => live && setP(x), (e: Error) => {
      if (!live) return;
      if (/no such|not found/i.test(e.message)) setP("missing");
      else setFailed(e.message);
    });
    if (me) void backend.catalog.following().then((f) => live && setFollowing(f.creators.includes(handle)), () => live && setFollowing(false));
    return () => { live = false; };
  }, [backend, handle, me, navigate, retry]);

  if (failed) return <div className="signin"><div className="note signin-note" role="alert"><h2>Could not load this profile</h2><p className="small">{failed}</p><button type="button" className="btn" onClick={() => setRetry((n) => n + 1)}>Try again</button></div></div>;
  if (p === null) return <div className="signin"><div className="signin-card profile" aria-busy="true"><div className="skel-row" /></div></div>;
  if (p === "missing") return <div className="signin"><div className="note signin-note"><h2>No such person</h2><p className="small">There is no profile for @{handle}.</p><button type="button" className="btn" onClick={() => navigate(-1)}>Back</button></div></div>;

  const can = p.role !== "user";
  const toggle = () => void act(async () => { await (following ? backend.catalog.unfollow(handle) : backend.catalog.follow(handle)); return true; }).then((ok) => { if (ok) setFollowing(!following); });
  return (
    <div className="signin">
      <div className="signin-card profile">
      <div data-motion="" className="motion-area">
        {p.banner ? <img className="cover cover-panel cover-img" src={p.banner} alt="" /> : <Cover ident={p.theme ? `theme/${p.theme}` : `creator/${handle}`} size="panel" />}
        <div className="profile-top">
          <span className={`profile-av${p.verified ? " verified" : ""}`} aria-hidden="true">
            {p.avatar && !badAvatar ? <img src={p.avatar} alt="" referrerPolicy="no-referrer" onError={() => setBadAvatar(true)} /> : handle.slice(0, 1).toUpperCase()}
          </span>
          <div className="grow">
            <h1>{p.name || handle}</h1>
            <p className="muted small">@{handle} <span className={`pill${can ? " ok" : ""}`}>{LABEL[p.role]}</span></p>
          </div>
          <div className="profile-actions">
            {can && (me ? <button type="button" className={`btn ${following ? "" : "btn-primary"}`} disabled={following === null} aria-pressed={following ?? false} onClick={toggle}>{following ? "Following" : "Follow"}</button> : <button type="button" className="btn btn-primary" onClick={() => navigate("/sign-in")}>Sign in to follow</button>)}
            <button type="button" className="btn" onClick={() => void backend.system.openUrl(`${SITE}/creators/${handle}`).catch(() => undefined)}>View on website</button>
            {me && <button type="button" className="btn btn-ghost" onClick={() => setReporting(true)}>Report</button>}
          </div>
        </div>
      </div>
        {p.bio && <p className="profile-bio">{p.bio}</p>}
        <ul className="profile-stats" aria-label="Statistics">
          {can && <><li><b>{compact(p.followers)}</b> {p.followers === 1 ? "follower" : "followers"}</li><li><b>{p.modCount}</b> {p.modCount === 1 ? "mod" : "mods"}</li><li><b>{compact(p.installs)}</b> installs</li></>}
          <li>Joined {joinedOn(p.joined)}</li>
        </ul>
        <div className="profile-tabs" role="tablist" aria-label="Profile sections" onKeyDown={tabKeys}>
          {([["mods", "Mods"], ["about", "About"]] as const).map(([k, label]) => (
            <button key={k} type="button" role="tab" aria-selected={tab === k} tabIndex={tab === k ? 0 : -1} className={tab === k ? "on" : ""} onClick={() => setTab(k)}>{label}{k === "mods" && p.mods.length > 0 ? <span className="count">{p.mods.length}</span> : null}</button>
          ))}
        </div>
        <div className="profile-body" key={tab} role="tabpanel">
          {tab === "mods" ? (p.mods.length > 0 ? (
            <ProfileMods mods={p.mods} open={(ident) => navigate(`/discover?mod=${ident}`)} />
          ) : <p className="small muted">{can ? `${p.name || handle} has not published a mod yet.` : `${p.name || handle} is a player. Only creators publish mods.`}</p>) : (
            <dl className="profile-about">
              <dt>Role</dt><dd>{LABEL[p.role]}</dd><dt>Joined</dt><dd>{joinedOn(p.joined)}</dd><dt>Mods</dt><dd>{p.modCount}</dd><dt>Installs</dt><dd>{p.installs.toLocaleString("en-US")}</dd><dt>Followers</dt><dd>{p.followers.toLocaleString("en-US")}</dd>
            </dl>
          )}
        </div>
      </div>
      {reporting && <ReportModal kind="user" id={handle} title={`Report @${handle}`} about="A moderator looks at this profile. The person is not told who reported it." onClose={() => setReporting(false)} />}
    </div>
  );
}
