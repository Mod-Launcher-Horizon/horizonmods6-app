import { useNavigate } from "react-router";
import { Cover } from "../components/ui";
import { useApp, useBackend } from "../state/store";

/** Account is optional. Reset to stock is always offered, signed in or not, online or not. */
export function SignInPanel({ reason }: { reason?: string }) {
  const backend = useBackend();
  const { account, act, resetToStock, refresh } = { account: useApp((s) => s.account), act: useApp((s) => s.act), resetToStock: useApp((s) => s.resetToStock), refresh: useApp((s) => s.refresh) };
  const navigate = useNavigate();
  const toast = useApp((s) => s.toast);
  return (
    <div className="signin">
      <div className="signin-card">
        <Cover ident="horizonmods/workshop" size="panel" />
        <h1>{account.kind === "guest" ? "Sign in" : `Signed in as ${account.handle}`}</h1>
        <p>{reason ?? "Your Garage, Loadouts and Launch work without an account. Sign in to publish in the Workshop, rate mods and follow creators."}</p>
        {account.kind === "guest" && <p className="small muted">New here? Signing in with Fluxer creates your account. We only read your Fluxer name, never your e-mail or password.</p>}
        {account.kind === "guest" ? (
          <div className="toolbar">
            <button type="button" className="btn btn-primary" onClick={() => void act(() => backend.account.signIn().then(() => true)).then((started) => { if (started) toast("info", "Finish signing in in your browser"); return refresh(); })}>Sign in with Fluxer</button>
            <button type="button" className="btn" onClick={() => navigate("/")}>Continue as guest</button>
          </div>
        ) : (
          <div><button type="button" className="btn" onClick={() => void act(() => backend.account.signOut(), "Signed out").then(refresh)}>Sign out</button></div>
        )}
      </div>
      <section className="note signin-note">
        <h2>Something wrong with the game?</h2>
        <p className="small">Reset to stock puts every original game file back. It needs no account and no internet.</p>
        <button type="button" className="btn" onClick={() => void resetToStock()}>Reset to stock</button>
      </section>
    </div>
  );
}
