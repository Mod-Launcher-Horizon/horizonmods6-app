import { useEffect, useState } from "react";
import { Empty } from "../components/ui";
import type { StaffLevel, TeamMember, TeamRole } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";

const label = (m: TeamMember) => (m.role === "staff" ? m.level : "creator");

/** Admins hand out creator and modder, the owner also admin. The server enforces this; the page only hides what would be refused. */
export function Team() {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const account = useApp((s) => s.account);
  const me = account.kind === "member" ? account.handle : "";
  const [members, setMembers] = useState<TeamMember[] | null>(null);
  const [mine, setMine] = useState<StaffLevel>("");
  const [handle, setHandle] = useState("");
  const [role, setRole] = useState<TeamRole>("creator");
  useEffect(() => {
    backend.workshop.creatorStatus().then((s) => setMine(s.level), () => {});
    backend.staff.team().then(setMembers, () => setMembers([]));
  }, [backend]);

  const isOwner = mine === "owner";
  const roles: TeamRole[] = isOwner ? ["creator", "modder", "admin"] : ["creator", "modder"];
  const change = (h: string, r: TeamRole) => void act(() => backend.staff.setRole(h, r), "Saved").then((m) => m && setMembers(m));
  const locked = (m: TeamMember) => m.handle.toLowerCase() === me.toLowerCase() || m.level === "owner" || (m.level === "admin" && !isOwner);

  if (mine !== "admin" && mine !== "owner") return <div className="page"><h1>Team</h1><Empty title="Admins only">Only admins and the owner manage the team.</Empty></div>;
  return (
    <div className="page staff">
      <div className="row-between"><h1>Team</h1><span className="pill">{mine}</span></div>
      <section aria-label="Add or change a role">
        <h2>Give a role</h2>
        <form className="team-add" onSubmit={(e) => { e.preventDefault(); change(handle.trim(), role); setHandle(""); }}>
          <input className="input" aria-label="Handle" placeholder="Handle, e.g. marlow" value={handle} onChange={(e) => setHandle(e.target.value)} />
          <select className="input" aria-label="Role" value={role} onChange={(e) => setRole(e.target.value as TeamRole)}>
            {roles.map((r) => <option key={r} value={r}>{r}</option>)}
          </select>
          <button type="submit" className="btn btn-primary" disabled={handle.trim().length < 3}>Give role</button>
        </form>
        <p className="muted small">The person must have signed in to HorizonMods at least once. Creators publish mods, modders review versions, admins also decide applications and manage creators and modders.</p>
      </section>
      <section aria-label="Team members">
        <h2>Everyone with a role ({members?.length ?? 0})</h2>
        {members?.length === 0 && <Empty title="Nobody yet">Accounts with a special role show up here.</Empty>}
        {members?.map((m) => (
          <article key={m.handle} className="row-card">
            <div className="grow"><strong>{m.handle}</strong> <span className="pill">{label(m)}</span></div>
            {!locked(m) && (
              <div className="toolbar">
                <select className="input" aria-label={`Role of ${m.handle}`} value={m.role === "staff" ? m.level : "creator"} onChange={(e) => change(m.handle, e.target.value as TeamRole)}>
                  {roles.map((r) => <option key={r} value={r}>{r}</option>)}
                </select>
                <button type="button" className="btn" onClick={() => change(m.handle, "none")}>Remove role</button>
              </div>
            )}
          </article>
        ))}
      </section>
    </div>
  );
}
