import { useCallback, useEffect, useMemo, useState } from "react";
import { Navigate, Route, Routes, useLocation } from "react-router";
import { Shell } from "./components/Shell";
import type { Backend } from "./ipc/contract";
import { Bundle } from "./screens/Bundle";
import { Bundles } from "./screens/Bundles";
import { Discover } from "./screens/Discover";
import { Garage } from "./screens/Garage";
import { Home } from "./screens/Home";
import { Loadouts } from "./screens/Loadouts";
import { Onboarding } from "./screens/Onboarding";
import { Sequence } from "./screens/Sequence";
import { Settings } from "./screens/Settings";
import { Creator } from "./screens/Creator";
import { SignInPanel } from "./screens/SignIn";
import { Transfers } from "./screens/Transfers";
import { Updates } from "./screens/Updates";
import { Workshop } from "./screens/Workshop";
import { createAppStore, StoreContext, useApp, useAppStore } from "./state/store";

function Routed() {
  const refresh = useApp((s) => s.refresh);
  const ready = useApp((s) => s.ready);
  const onboarded = useApp((s) => s.settings?.onboarded);
  const { pathname } = useLocation();
  const reset = useApp((s) => s.resetToStock);
  const toasts = useApp((s) => s.toasts);
  const [broken, setBroken] = useState<string | null>(null);
  const start = useCallback(() => { setBroken(null); refresh().catch((e: unknown) => setBroken(e instanceof Error ? e.message : String(e))); }, [refresh]);
  useEffect(start, [start]);
  const store = useAppStore();
  /** Once the app is up, a refresh that fails leaves what is shown, so it says so. */
  const askAgain = useCallback(() => {
    if (!store.getState().ready) return start();
    store.setState((s) => ({ again: s.again + 1 }));
    refresh().catch((e: unknown) => store.getState().toast("error", `Could not refresh: ${e instanceof Error ? e.message : String(e)}`));
  }, [store, start, refresh]);
  // F5 and Ctrl+R ask for everything again. Left to the web view they load the whole window anew, and what was typed is gone.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "F5" && !((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "r")) return;
      e.preventDefault();
      if (!e.repeat) askAgain();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [askAgain]);
  if (!ready && broken !== null) return (
    <div className="pad stack" role="alert">
      <h1>HorizonMods could not load your library</h1>
      <p className="muted">{broken}</p>
      <div className="row"><button type="button" className="btn btn-primary" onClick={start}>Try again</button><button type="button" className="btn" onClick={() => void reset().catch(() => undefined)}>Reset to stock</button></div>
      {toasts.map((t) => <p key={t.id} className="small">{t.text}</p>)}
    </div>
  );
  if (!ready) return <p className="muted pad" role="status">Loading</p>;
  if (!onboarded && pathname !== "/onboarding") return <Navigate to="/onboarding" replace />;
  return (
    <Routes>
      <Route path="/onboarding" element={<Onboarding />} />
      <Route element={<Shell />}>
        <Route index element={<Home />} />
        <Route path="discover" element={<Discover />} />
        <Route path="garage" element={<Garage />} />
        <Route path="sequence" element={<Sequence />} />
        <Route path="loadouts" element={<Loadouts />} />
        <Route path="transfers" element={<Transfers />} />
        <Route path="updates" element={<Updates />} />
        <Route path="workshop" element={<Workshop />} />
        <Route path="settings" element={<Settings />} />
        <Route path="sign-in" element={<SignInPanel />} />
        <Route path="creator/:handle" element={<Creator />} />
        <Route path="bundles" element={<Bundles />} />
        <Route path="bundle/:code" element={<Bundle />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Route>
    </Routes>
  );
}

/** Router-agnostic: main.tsx supplies HashRouter, tests supply MemoryRouter. */
export function App({ backend }: { backend: Backend }) {
  const store = useMemo(() => createAppStore(backend), [backend]);
  return <StoreContext.Provider value={{ store, backend }}><Routed /></StoreContext.Provider>;
}
