import { useCallback, useEffect, useState } from "react";
import type { SecurityInfo } from "../ipc/contract";
import { useBackend } from "../state/store";

const when = (iso: string) => new Date(iso).toLocaleString("en-US", { dateStyle: "medium", timeStyle: "short" });
const device = (ua: string) => (/HorizonMods|Tauri/i.test(ua) ? "HorizonMods app" : /Edg\//.test(ua) ? "Edge" : /Firefox\//.test(ua) ? "Firefox" : /Chrome\//.test(ua) ? "Chrome" : /Safari\//.test(ua) ? "Safari" : "Unknown device");

/**
 * The Security tab of your profile in the app: where the account is signed in, with End, and what the website holds (passkeys, recovery codes).
 * A passkey belongs to the website's address, so adding, removing and the Maximum switch are done there; risky actions started here are
 * confirmed there too (see `run`, which the profile provides).
 */
export function SecurityPanel({ run, openSite, onEverywhere, handle, onDelete }: { handle: string; /** `typed` is the name as the person typed it. */ onDelete: (typed: string) => void; run: (fn: () => Promise<unknown>, done: string) => Promise<boolean>; openSite: (path: string) => void; onEverywhere: () => void }) {
  const backend = useBackend();
  const [info, setInfo] = useState<SecurityInfo | null>(null);
  const [failed, setFailed] = useState(false);
  const load = useCallback(() => { backend.account.security().then((i) => { setInfo(i); setFailed(false); }, () => setFailed(true)); }, [backend]);
  useEffect(() => { load(); }, [load]);

  if (failed) return <p className="small muted" role="alert">Could not load your security settings. Check your connection and open this tab again.</p>;
  if (!info) return <div className="skel-row" aria-busy="true" />;
  const max = info.level === "maximum";
  return (
    <div className="sec">
      <section className="sec-level" aria-label="Security level">
        <div>
          <p className="muted small">Security level</p>
          <h2>{max ? "Maximum" : "Standard"} {max && <span className="pill ok">On</span>}</h2>
          <p className="small">{max ? "Signing in needs a passkey, sessions last a day, and risky actions ask for your passkey again." : "Signing in with Fluxer is enough. Maximum adds a passkey on top, so a stolen Fluxer account or session is not enough to act as you."}</p>
          {max && info.confirmedUntil && <p className="small muted">Confirmed with your passkey until {when(info.confirmedUntil)}.</p>}
          {info.downgradeAt && <p className="small muted">Leaving Maximum is scheduled for {when(info.downgradeAt)}.</p>}
        </div>
        <button type="button" className="btn btn-primary" onClick={() => openSite("/account#security")}>{max ? "Manage on the website" : "Set up Maximum on the website"}</button>
      </section>

      <ul className="sec-facts" aria-label="Summary">
        <li><b>{info.passkeys.length}</b> {info.passkeys.length === 1 ? "passkey" : "passkeys"}{info.passkeys.length === 0 ? "" : `: ${info.passkeys.map((k) => k.name).join(", ")}`}</li>
        <li><b>{info.recoveryCodesLeft}</b> of 10 recovery codes unused</li>
      </ul>
      <p className="small muted">Passkeys belong to the website, so you add and remove them there. Here you can end other sign-ins.</p>

      <h3>Where you are signed in</h3>
      <ul className="sec-sessions">
        {info.sessions.map((s) => (
          <li key={s.id}>
            <div>
              <strong>{device(s.label)}</strong>{s.current && <span className="pill">This computer</span>}
              <p className="small muted">Signed in {when(s.createdAt)} / last active {when(s.lastSeen)}</p>
            </div>
            {!s.current && <button type="button" className="btn btn-s" onClick={() => void run(() => backend.account.endSession(s.id), "Sign-in ended").then(load)}>End</button>}
          </li>
        ))}
        {info.sessions.length === 0 && <li><p className="small muted">Nothing listed yet. Sign-ins made before this feature appear after the next sign-in.</p></li>}
      </ul>
      <p><button type="button" className="btn btn-ghost" title="Ends your session on every device, including the website" onClick={onEverywhere}>Sign out everywhere</button></p>
      <DeleteAccount handle={handle} onDelete={onDelete} />
    </div>
  );
}

/** Deleting the account for good: says what goes and what stays, and asks for the name typed. */
function DeleteAccount({ handle, onDelete }: { handle: string; onDelete: (typed: string) => void }) {
  const [open, setOpen] = useState(false);
  const [typed, setTyped] = useState("");
  return (
    <>
      <h3>Delete your account</h3>
      <p className="small muted">Your profile, comments, ratings, bundles, follows, play time and sign-ins go at once, and can&apos;t be brought back. Mods installed on this PC stay.</p>
      {!open ? <p><button type="button" className="btn btn-ghost" onClick={() => { setTyped(""); setOpen(true); }}>Delete account…</button></p> : (
        <form className="stack" aria-label="Delete your account" onSubmit={(e) => { e.preventDefault(); onDelete(typed.trim()); }}>
          <p className="small">If you made mods: the ones players can get now stay up under your name, and the HorizonMods team is told. They get no more updates, and you can&apos;t manage them any more. Want them gone? Ask to delete each one in the Workshop first.</p>
          <label className="field"><span>Type <strong>{handle}</strong> to go on</span><input className="input" value={typed} autoComplete="off" onChange={(e) => setTyped(e.target.value)} /></label>
          <div className="row-end">
            <button type="button" className="btn" onClick={() => setOpen(false)}>Keep my account</button>
            <button type="submit" className="btn btn-danger" disabled={typed.trim().toLowerCase() !== handle.toLowerCase()}>Delete my account</button>
          </div>
        </form>
      )}
    </>
  );
}

/** Shown above the tabs when an action needs the passkey: the website checks it, then the action is tried again. */
export function ConfirmBanner({ onOpen, onRetry, onCancel }: { onOpen: () => void; onRetry: () => void; onCancel: () => void }) {
  const [opened, setOpened] = useState(false);
  return (
    <div className="sec-confirm" role="alert">
      <div>
        <strong>This needs your passkey</strong>
        <p className="small">Your account is on Maximum. Confirm in your browser, then come back and continue. The confirmation lasts five minutes.</p>
      </div>
      <div className="sec-confirm-actions">
        <button type="button" className="btn btn-primary" onClick={() => { setOpened(true); onOpen(); }}>Confirm in the browser</button>
        <button type="button" className="btn" disabled={!opened} onClick={onRetry}>I confirmed, continue</button>
        <button type="button" className="linkish" onClick={onCancel}>Cancel</button>
      </div>
    </div>
  );
}
