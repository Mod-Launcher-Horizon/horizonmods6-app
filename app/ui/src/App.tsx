import { useEffect, useMemo } from "react";
import { Navigate, Route, Routes, useLocation } from "react-router";
import { Shell } from "./components/Shell";
import type { Backend } from "./ipc/contract";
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
import { Staff } from "./screens/Staff";
import { Log } from "./screens/Log";
import { Team } from "./screens/Team";
import { Updates } from "./screens/Updates";
import { Workshop } from "./screens/Workshop";
import { createAppStore, StoreContext, useApp } from "./state/store";

function Routed() {
  const refresh = useApp((s) => s.refresh);
  const ready = useApp((s) => s.ready);
  const onboarded = useApp((s) => s.settings?.onboarded);
  const { pathname } = useLocation();
  useEffect(() => { void refresh(); }, [refresh]);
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
        <Route path="staff" element={<Staff />} />
        <Route path="team" element={<Team />} />
        <Route path="log" element={<Log />} />
        <Route path="settings" element={<Settings />} />
        <Route path="sign-in" element={<SignInPanel />} />
        <Route path="creator/:handle" element={<Creator />} />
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
