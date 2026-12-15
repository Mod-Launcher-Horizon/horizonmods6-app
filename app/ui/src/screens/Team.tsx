import { useEffect, useMemo, useState } from "react";
import { Icon } from "../components/icons";
import { Empty } from "../components/ui";
import type { StaffLevel, TeamMember, TeamRole } from "../ipc/contract";
import { MONTHS } from "../lib/time";
import { useApp, useBackend } from "../state/store";

type Group = "suspended" | "owner" | "admin" | "modder" | "creator";
const groupOf = (m: TeamMember): Group => (m.suspended ? "suspended" : m.role === "creator" ? "creator" : ((m.level || "admin") as Group));
/** The role to show for someone who is suspended: the one they will have again when the suspension ends. */
const roleOf = (m: TeamMember): Exclude<Group, "suspended"> | "user" => (m.role === "creator" ? "creator" : m.role === "staff" ? ((m.level || "admin") as "owner" | "admin" | "modder") : "user");
const GROUPS: { id: Group; title: string; what: string }[] = [
  { id: "suspended", title: "Suspended", what: "Refused everywhere until the suspension is lifted." },
  { id: "owner", title: "Owner", what: "Everything. Changed in the database only." },
  { id: "admin", title: "Admins", what: "Decide applications, manage creators and modders, suspend accounts, read the log." },
  { id: "modder", title: "Modders", what: "Review versions and player reports." },
  { id: "creator", title: "Creators", what: "Publish mods in the Workshop." },
];

function Row({ m, me, mine, onChange, onRemove, onLift }: { m: TeamMember; me: string; mine: StaffLevel; onChange(role: TeamRole): void; onRemove(reason: string): void; onLift(reason: string): void }) {
  const [removing, setRemoving] = useState(false);
  const [reason, setReason] = useState("");
  const g = groupOf(m);
  const real = roleOf(m);
  const isMe = m.handle.toLowerCase() === me.toLowerCase();
  const lockedBecause = isMe ? "This is you" : real === "owner" ? "The owner is changed in the database only" : real === "admin" && mine !== "owner" ? "Only the owner can change admins" : "";
  const roles: TeamRole[] = mine === "owner" ? ["creator", "modder", "admin"] : ["creator", "modder"];
  return (
    <li className="tm-row">
      <span className="tm-avatar" aria-hidden="true">{m.handle.slice(0, 1).toUpperCase()}</span>
      <div className="tm-who">
        <strong>{m.handle}</strong>
        {isMe && <span className="pill">You</span>}
        {m.suspended && real !== "user" && <span className="pill">{real}</span>}
      </div>
      {m.suspended && !lockedBecause && (
        removing ? (
          <form className="tm-remove" onSubmit={(e) => { e.preventDefault(); onLift(reason.trim()); setRemoving(false); }}>
            <input className="input grow" aria-label="Reason" placeholder="Why lift it? Kept in the log" value={reason} autoFocus onChange={(e) => setReason(e.target.value)} />
            <button type="submit" className="btn btn-s" disabled={reason.trim().length < 3}>Lift suspension</button>
            <button type="button" className="btn btn-s btn-ghost" onClick={() => setRemoving(false)}>Cancel</button>
          </form>
        ) : (
          <div className="toolbar"><span className="muted small tm-why" title={m.suspendedReason}>{m.suspendedReason}</span><button type="button" className="btn btn-s" onClick={() => { setRemoving(true); setReason(""); }}>Lift…</button></div>
        )
      )}
      {lockedBecause ? (
        <span className="tm-locked muted small" title={lockedBecause}><Icon name="lock" size={14} /> {lockedBecause}</span>
      ) : m.suspended ? null : removing ? (
        <form className="tm-remove" onSubmit={(e) => { e.preventDefault(); onRemove(reason.trim()); setRemoving(false); }}>
          <input className="input grow" aria-label="Reason" placeholder="Reason (kept in the log)" value={reason} autoFocus onChange={(e) => setReason(e.target.value)} />
          <button type="submit" className="btn btn-s" disabled={reason.trim().length < 3}>Remove</button>
          <button type="button" className="btn btn-s btn-ghost" onClick={() => setRemoving(false)}>Cancel</button>
        </form>
      ) : (
        <div className="toolbar">
          <select className="input tm-select" aria-label={`Role of ${m.handle}`} value={g} onChange={(e) => onChange(e.target.value as TeamRole)}>
            {roles.map((r) => <option key={r} value={r}>{r}</option>)}
          </select>
          <button type="button" className="btn btn-s btn-ghost" onClick={() => { setRemoving(true); setReason(""); }}>Remove role</button>
        </div>
      )}
    </li>
  );
}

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
  const [find, setFind] = useState("");
  const [bHandle, setBHandle] = useState("");
  const [bMonth, setBMonth] = useState("");
  const [bYear, setBYear] = useState("");
  const [bReason, setBReason] = useState("");
  const [sHandle, setSHandle] = useState("");
  const [sReason, setSReason] = useState("");
  useEffect(() => {
    backend.workshop.creatorStatus().then((s) => setMine(s.level), () => {});
    backend.staff.team().then(setMembers, () => setMembers([]));
  }, [backend]);

  const roles: TeamRole[] = mine === "owner" ? ["creator", "modder", "admin"] : ["creator", "modder"];
  const change = (h: string, r: TeamRole, why = "") => void act(() => backend.staff.setRole(h, r, why), r === "none" ? "Role removed" : "Saved").then((m) => m && setMembers(m));
  const suspend = (lift: boolean) => void act(() => backend.staff.suspend(sHandle.trim(), sReason.trim(), lift), lift ? "Suspension lifted" : "Account suspended").then(() => { setSHandle(""); setSReason(""); return backend.staff.team().then(setMembers); });
  const lift = (h: string, why: string) => void act(() => backend.staff.suspend(h, why, true), "Suspension lifted").then(() => backend.staff.team().then(setMembers));
  const shown = useMemo(() => (members ?? []).filter((m) => m.handle.toLowerCase().includes(find.trim().toLowerCase())), [members, find]);

  if (mine !== "admin" && mine !== "owner") return <div className="page"><h1>Team</h1><Empty title="Admins only">Only admins and the owner manage the team.</Empty></div>;
  return (
    <div className="page staff team">
      <header className="staff-top">
        <div>
          <div className="row-title"><h1>Team</h1><span className="pill level-pill">{mine}</span></div>
          <p className="muted small">Who can publish, review and decide. Every change is written to the log.</p>
        </div>
      </header>

      {members && (
        <ul className="tm-stats" aria-label="People by role">
          {GROUPS.map((g) => <li key={g.id} className={g.id === "suspended" ? "warn" : ""}><b>{members.filter((m) => groupOf(m) === g.id).length}</b><span>{g.title}</span></li>)}
        </ul>
      )}

      <div className="tm-cols">
        <div className="tm-list">
          <div className="row-between">
            <h2 className="qi-group">Everyone with a role ({members?.filter((m) => m.role !== "user").length ?? 0})</h2>
            {(members?.length ?? 0) > 6 && (
              <label className="tm-find"><Icon name="search" size={14} /><input className="input" aria-label="Find a person" placeholder="Find a person" value={find} onChange={(e) => setFind(e.target.value)} /></label>
            )}
          </div>
          {members === null && <p className="muted" role="status">Loading</p>}
          {members?.length === 0 && <Empty title="Nobody yet">Accounts with a special role show up here.</Empty>}
          <div className="tm-groups">
          {GROUPS.map((g) => {
            const rows = shown.filter((m) => groupOf(m) === g.id);
            if (rows.length === 0) return null;
            return (
              <section key={g.id} aria-label={g.title} className="tm-group">
                <h3 className="tm-group-h">{g.title} <span className="muted">{rows.length}</span></h3>
                <p className="muted small tm-group-what">{g.what}</p>
                <ul className="tm-rows">
                  {rows.map((m) => <Row key={m.handle} m={m} me={me} mine={mine} onChange={(r) => change(m.handle, r)} onRemove={(why) => change(m.handle, "none", why)} onLift={(why) => lift(m.handle, why)} />)}
                </ul>
              </section>
            );
          })}
          </div>
          {find && shown.length === 0 && <p className="muted">No one matches “{find}”.</p>}
        </div>

        <aside className="tm-side">
          <section aria-label="Add or change a role" className="tm-card">
            <h2 className="qi-group">Give a role</h2>
            <form className="stack" onSubmit={(e) => { e.preventDefault(); change(handle.trim(), role); setHandle(""); }}>
              <input className="input" aria-label="Handle" placeholder="Handle, e.g. marlow" value={handle} onChange={(e) => setHandle(e.target.value)} />
              <select className="input" aria-label="Role" value={role} onChange={(e) => setRole(e.target.value as TeamRole)}>
                {roles.map((r) => <option key={r} value={r}>{r}</option>)}
              </select>
              <button type="submit" className="btn btn-primary" disabled={handle.trim().length < 3}>Give role</button>
            </form>
            <p className="muted small">The person must have signed in to HorizonMods once.</p>
            <dl className="tm-what">
              {GROUPS.filter((g) => g.id !== "owner").map((g) => <div key={g.id}><dt>{g.title}</dt><dd>{g.what}</dd></div>)}
            </dl>
          </section>

          <section aria-label="Correct a date of birth" className="tm-card">
            <h2 className="qi-group">Correct a date of birth</h2>
            <form className="stack" onSubmit={(e) => { e.preventDefault(); void act(() => backend.staff.fixBirth(bHandle.trim(), Number(bYear), Number(bMonth), bReason.trim()).then(() => true), "Date of birth corrected").then((done) => { if (done) { setBHandle(""); setBMonth(""); setBYear(""); setBReason(""); } }); }}>
              <input className="input" aria-label="Person" placeholder="Handle" value={bHandle} onChange={(e) => setBHandle(e.target.value)} />
              <div className="birth-fields">
                <select className="input" aria-label="Birth month" value={bMonth} onChange={(e) => setBMonth(e.target.value)}>
                  <option value="" disabled>Month</option>
                  {MONTHS.map((m, i) => <option key={m} value={i + 1}>{m}</option>)}
                </select>
                <input className="input" aria-label="Birth year" inputMode="numeric" maxLength={4} placeholder="Year" value={bYear} onChange={(e) => setBYear(e.target.value.replace(/\D/g, ""))} />
              </div>
              <input className="input" aria-label="Reason for the correction" placeholder="Why? (kept in the log)" value={bReason} onChange={(e) => setBReason(e.target.value)} />
              <button type="submit" className="btn btn-s" disabled={bHandle.trim().length < 3 || bMonth === "" || !/^\d{4}$/.test(bYear) || bReason.trim().length < 3}>Correct</button>
            </form>
            <p className="muted small">For a mistake made at sign-in. Only the month and year are stored; the log shows who changed it and why, never the date.</p>
          </section>

          <section aria-label="Suspend an account" className="tm-card tm-danger">
            <h2 className="qi-group"><Icon name="ban" size={14} /> Suspend an account</h2>
            <div className="stack">
              <input className="input" aria-label="Account" placeholder="Handle" value={sHandle} onChange={(e) => setSHandle(e.target.value)} />
              <input className="input" aria-label="Suspension reason" placeholder="Reason (kept in the log)" value={sReason} onChange={(e) => setSReason(e.target.value)} />
              <div className="toolbar">
                <button type="button" className="btn btn-danger btn-s" disabled={sHandle.trim().length < 3 || sReason.trim().length < 3} onClick={() => suspend(false)}>Suspend</button>
                <button type="button" className="btn btn-s btn-ghost" disabled={sHandle.trim().length < 3 || sReason.trim().length < 3} onClick={() => suspend(true)}>Lift</button>
              </div>
            </div>
            <p className="muted small">The account is refused everywhere until you lift it. Its mods stay as they are. Not for yourself, owners or, unless you are the owner, admins.</p>
          </section>
        </aside>
      </div>
    </div>
  );
}
