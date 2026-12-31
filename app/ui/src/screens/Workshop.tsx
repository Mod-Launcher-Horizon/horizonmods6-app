import { WorksOn } from "../components/WorksOn";
import { moves } from "../lib/motion";
import { JustLive } from "../components/JustLive";
import { CopyButton } from "../components/CopyButton";
import { useChanged } from "../lib/motion";
import { Feedback } from "../components/Feedback";
import { useNavigate, useLocation, useSearchParams } from "react-router";
import { videoAddress } from "../components/Markdown";
import { ExternalFields, MoreFields } from "../components/MoreFields";
import { WhatItDoes } from "../components/WhatItDoes";
import { checkPack } from "@horizon/contracts";
import { CodeFields, hasCode, withOutputs } from "../components/CodeFields";
import { tabKeys } from "../lib/tabs";
import { compareRev } from "../lib/version";
import { useCallback, useEffect, useId, useMemo, useRef, useState, useLayoutEffect } from "react";
import { ChangelogEdit } from "../components/ChangelogEdit";
import { PublishLine, draftAt, stuckAt } from "../components/PublishLine";
import { CreatorStats } from "../components/CreatorStats";
import { ModTile, ModView, type ModLook } from "../components/ModView";
import { PageEditor } from "../components/PageEditor";
import { PublishTokens } from "../components/PublishTokens";
import { Tabs } from "../components/Tabs";
import { Confirm, Cover, Modal } from "../components/ui";
import { forgetShots } from "../lib/shots";
import { Tour, WORKSHOP_STEPS, WORKSHOP_TOUR_EVENT, WORKSHOP_TOUR_KEY } from "../components/Tour";
import { FilePicker, collapse, defaultLeftOut } from "../components/FilePicker";
import type { InboxItem, BuiltPack, CreatorStatus, Forge, OwnershipProof, GalleryState, ImageFile, PushedCommit, ReleaseChannel, ReleaseChecks, RepoKind, RepoRef, TeamMod, WorkshopProject, WorkshopStatus, WorkshopVersion } from "../ipc/contract";
import { formatBytes } from "../lib/status";
import { SITE } from "../lib/share";
import { useApp, useBackend, useAppStore } from "../state/store";
import { SignInPanel } from "./SignIn";
import { junkFiles } from "../lib/files";

export const STATUS_LABEL: Record<WorkshopStatus, string> = {
  uploading: "Uploading", processing: "Processing", in_review: "In review", published: "Published", changes_requested: "Changes requested", rejected: "Rejected", withdrawn: "Withdrawn",
};
const TONE: Record<WorkshopStatus, string> = { uploading: "off", processing: "off", in_review: "warn", published: "ok", changes_requested: "warn", rejected: "bad", withdrawn: "off" };
const STATUS_HINT: Record<WorkshopStatus, string> = {
  uploading: "Your pack is on its way to HorizonMods.",
  processing: "We are checking the pack's structure.",
  in_review: "Waiting for review. This can take a little while.",
  published: "Live in Discover. Everyone can get it.",
  changes_requested: "The reviewer asked for changes. Read the note, fix it and publish a new version.",
  rejected: "This version was not accepted. The note says why.",
  withdrawn: "No longer offered. Copies people already have keep working.",
};
/** What to say under a version: a revoked one is switched off everywhere, and a hidden mod is not in Discover. */
const hint = (v: WorkshopVersion, hidden: boolean) =>
  v.revoked ? "Moderators revoked this version: it is switched off on every PC that has it."
    : v.status === "published" && v.channel !== "release" ? "Out as a test version. Players can get it under Versions on the mod's page."
    : hidden && v.status === "published" ? "Not in Discover while the mod is hidden." : STATUS_HINT[v.status];

const when = (iso: string) => { const d = new Date(iso); return Number.isNaN(d.getTime()) ? "" : d.toLocaleDateString("en-GB", { year: "numeric", month: "short", day: "numeric" }); };
/** Deleting a mod players could get needs a moderator. */
const reviewed = (p: WorkshopProject) => p.released === true;
const count = (n: number) => new Intl.NumberFormat("en-GB").format(n);

/** The automatic release checks, as the creator sees them while a version waits for review. */
const CHECKS_TEXT: Record<ReleaseChecks, string> = {
  none: "", queued: "Automatic checks: waiting to start", running: "Automatic checks: running", passed: "Automatic checks passed, waiting for a reviewer",
  failed: "Automatic checks failed: a reviewer will tell you what to fix", error: "Automatic checks crashed: a reviewer will run them again",
};
const CHECKS_TONE: Record<ReleaseChecks, string> = { none: "off", queued: "off", running: "off", passed: "ok", failed: "bad", error: "warn" };

/** The headings players look for, to fill in instead of facing an empty box. */
export const TEMPLATE = `## What it does

## Main features
- 

## How to use it

## Needs

## Thanks
`;

/** The screenshots the server holds for this mod. New ones are sent from "New version", where the folder is picked. */
function Screenshots({ ident, onEdit }: { ident: string; onEdit(): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [state, setState] = useState<GalleryState | null>(null);
  const [shown, setShown] = useState<string[]>([]);
  const [asking, setAsking] = useState(false);
  const load = useCallback(() => {
    void backend.workshop.gallery(ident).then(setState, () => undefined);
    void backend.catalog.gallery(ident).then(setShown, () => undefined);
  }, [backend, ident]);
  useEffect(load, [load]);
  const items = state?.items ?? [];
  return (
    <section className="ws-card" aria-label="Screenshots">
      <h3>Screenshots</h3>
      {shown.length > 0 && <div className="ws-row">{shown.map((src) => <img key={src} src={src} alt="Published screenshot" width={160} />)}</div>}
      {state?.decision && <p className="note note-warn small" role="note">A reviewer {state.decision.action === "rejected" ? "did not accept your screenshots" : "took your screenshots off the page"} on {state.decision.at.slice(0, 10)}: {state.decision.message}</p>}
      {items.length === 0 ? <p className="muted small">None yet.</p>
        : <ul className="small">{items.map((i) => <li key={`${i.status}${i.position}`}><span className="mono">{i.path}</span> <span className="pill">{i.status === "published" ? "On the page" : "Waiting for review"}</span></li>)}</ul>}
      <p className="muted small">What you send replaces the whole set. No new version is needed.</p>
      <div><button type="button" className="btn btn-s" onClick={onEdit}>Add, replace or reorder</button></div>
      {items.length > 0 && <div><button type="button" className="btn btn-s btn-danger" onClick={() => setAsking(true)}>Remove all screenshots</button></div>}
      {asking && (
        <Confirm title="Remove all screenshots?" confirmLabel="Remove all" onClose={() => setAsking(false)} onConfirm={() => { setAsking(false); void act(() => backend.workshop.clearGallery(ident), "Screenshots removed").then(() => { forgetShots(ident); load(); }); }}>
          <p>They go from the mod page at once, also the ones waiting for review.</p>
        </Confirm>
      )}
    </section>
  );
}

/** The long text of the mod page, changeable at any time without a new version. A moderator approves each change before players read it. */
function PageText({ project }: { project: WorkshopProject }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const { ident, pendingDescription: pending, descriptionRejected: rejected } = project;
  /** The text players read now; null while it is not known, and then a change cannot be withdrawn: that would send an empty text, which clears the page. */
  const [known, setApproved] = useState<string | null>(project.description ?? null);
  const approved = known ?? "";
  const [text, setText] = useState(pending ?? "");
  // the last text saved from here: a project not sent yet keeps it locally, with nothing waiting on the server
  const [last, setLast] = useState<string | null>(null);
  useEffect(() => { backend.catalog.detail(ident).then((d) => { setApproved(d.description); setText((t) => t || pending || d.description); }, () => undefined); }, [backend, ident]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (project.description !== undefined && project.description !== null) setApproved(project.description); }, [project.description]);
  useEffect(() => { setLast(null); }, [pending, project.description]);
  // what the server holds for this project: the waiting text, or else the approved one
  const current = (pending ?? last ?? approved).trim();
  // a text sent by a co-author while this is open: an untouched box follows it, so "Send" can't put the old one back by accident
  const seen = useRef(current);
  useEffect(() => {
    const before = seen.current;
    seen.current = current;
    setText((t) => (t.trim() === before ? current : t));
  }, [current]);
  return (
    <section className="ws-card ws-pagetext" aria-label="Mod page text">
      <h3>Mod page text</h3>
      <p className="ws-help">The long description players read on your mod page. You can change it at any time without a new version; a moderator reads each change before players see it.</p>
      {pending && <p className="ws-note" role="status">Your new text is waiting for a moderator. Players still read the approved text until then.</p>}
      {!pending && rejected && <p className="ws-note ws-note-bad" role="status">A moderator turned down your last text: {rejected}</p>}
      <PageEditor label="Text of the mod page" hideLabel value={text} onChange={setText} />
      <p className="ws-hint">Markdown works: **bold**, # headings, - lists and https links. Pictures go in the screenshots.</p>
      {!text.trim() && <p><button type="button" className="btn btn-s btn-ghost" onClick={() => setText(TEMPLATE)}>Start from a template</button></p>}
      <VideoLink add={(url) => setText((t) => `${t.trim()}\n\n${url}\n`.trimStart())} />
      <div className="row-end">
        {pending && <button type="button" className="btn btn-s btn-ghost" disabled={known === null} title={known === null ? "The approved text could not be loaded, so there is nothing to go back to yet" : undefined} onClick={() => void act(async () => { await backend.workshop.setDescription(ident, approved); setText(approved); setLast(approved); return true; }, "Change withdrawn")}>Withdraw change</button>}
        <button type="button" className="btn btn-s" disabled={text.trim() === current || text.trim() === TEMPLATE.trim()}
          onClick={() => void act(async () => { await backend.workshop.setDescription(ident, text.trim()); setLast(text.trim()); return true; }, text.trim() && text.trim() !== approved.trim() ? "Sent for review" : "Page text saved")}>{text.trim() && text.trim() !== approved.trim() ? "Send for review" : "Save text"}</button>
      </div>
    </section>
  );
}

/** A video goes into the page text as an address on its own line, so a moderator reads it with the rest. */
function VideoLink({ add }: { add(url: string): void }) {
  const [url, setUrl] = useState("");
  const video = videoAddress(url);
  const good = video !== null;
  return (
    <form className="toolbar ws-inline" onSubmit={(e) => { e.preventDefault(); if (video) { add(video); setUrl(""); } }}>
      <label className="field">Video (YouTube address)<input className="input" value={url} maxLength={100} onChange={(e) => setUrl(e.target.value)} placeholder="https://youtu.be/..." /></label>
      <button type="submit" className="btn btn-s" disabled={!good}>Add video</button>
      {url.trim() !== "" && !good && <span className="ws-hint text-warn" role="status">Paste the address of a YouTube video.</span>}
    </form>
  );
}

/** Who helps with this mod. They change the page text and mark bugs fixed; publishing stays with you. */
function TeamCard({ ident }: { ident: string }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [people, setPeople] = useState<{ handle: string; accepted: boolean }[] | "failed" | null>(null);
  const [leaving, setLeaving] = useState<string | null>(null);
  const nameBox = useRef<HTMLInputElement>(null);
  const names = useId();
  const [creators, setCreators] = useState<string[]>([]);
  // asked for only when someone is about to type a name
  const listed = useRef(false);
  const suggest = () => { if (listed.current) return; listed.current = true; backend.workshop.creators().then(setCreators, () => { listed.current = false; }); };
  const [name, setName] = useState("");
  const load = () => { backend.workshop.team(ident).then(setPeople, () => setPeople("failed")); };
  useEffect(load, [backend, ident]); // eslint-disable-line react-hooks/exhaustive-deps
  const set = async (handle: string, on: boolean) => {
    if (await act(async () => { await backend.workshop.setTeam(ident, handle, on); return true; }, on ? "Invitation sent" : "Removed")) { setName(""); load(); }
  };
  return (
    <section className="ws-card ws-team" aria-label="Co-authors">
      <h3>Co-authors</h3>
      <p className="ws-help">A co-author can change the mod page text (a moderator still reads it) and mark bug reports fixed. They cannot publish versions, change screenshots or delete the mod. Up to five people; their names appear on the mod page once they accept.</p>
      {people === null ? <p className="muted small">Loading</p> : people === "failed" ? <p className="ws-help">Could not load the list. <button type="button" className="btn btn-s btn-ghost" onClick={load}>Retry</button></p> : people.length === 0 && <p className="muted small">No co-authors yet.</p>}
      <ul className="mv-list">{(Array.isArray(people) ? people : []).map((p) => <li key={p.handle}>{p.handle} <span className="muted small">{p.accepted ? "" : "invited, not accepted yet"}</span> <button type="button" className="btn btn-s btn-ghost" aria-label={`Remove ${p.handle}`} onClick={() => setLeaving(p.handle)}>Remove</button></li>)}</ul>
      {leaving && <Confirm title={`Remove ${leaving}?`} confirmLabel="Remove" onClose={() => setLeaving(null)} onConfirm={() => { void set(leaving, false).then(() => nameBox.current?.focus()); setLeaving(null); }}><p>They lose access to this mod. You can invite them again.</p></Confirm>}
      <form className="toolbar ws-inline" onSubmit={(e) => { e.preventDefault(); if (name.trim()) void set(name.trim(), true); }}>
        <label className="field">Creator name<input ref={nameBox} onFocus={suggest} className="input" list={names} autoComplete="off" value={name} maxLength={40} onChange={(e) => setName(e.target.value)} /></label>
        <datalist id={names}>{creators.filter((c) => c !== ident.split("/")[0] && !(Array.isArray(people) && people.some((p) => p.handle === c))).map((c) => <option key={c} value={c} />)}</datalist>
        <button type="submit" className="btn btn-s" disabled={!name.trim()}>Invite</button>
      </form>
    </section>
  );
}

/** Page texts typed for other people's mods and not sent yet. */
const unsent = new Map<string, string>();

/** Other people's mods this account was invited to. */
/** Whether this account may publish a mod marked 18+. */
function useAdultAccount() {
  const backend = useBackend();
  const [adult, setAdult] = useState(false);
  useEffect(() => { backend.account.age().then((a) => setAdult(a.adult), () => undefined); }, [backend]);
  return adult;
}

/** Comments and bug reports from all of one's mods, so nobody has to open them one by one. Nothing to show: nothing is drawn. */
function Inbox() {
  const backend = useBackend();
  const navigate = useNavigate();
  const [items, setItems] = useState<InboxItem[]>([]);
  const [all, setAll] = useState(false);
  const [failed, setFailed] = useState(false);
  const [again, setAgain] = useState(0);
  const { key } = useLocation();
  useEffect(() => { backend.workshop.inbox().then((r) => { setItems(r.items); setFailed(false); }, () => setFailed(true)); }, [backend, key, again]);
  if (failed && items.length === 0) return <p className="muted small">Comments on your mods could not be loaded. <button type="button" className="linkish" onClick={() => setAgain(again + 1)}>Try again</button></p>;
  if (items.length === 0) return null;
  const waiting = items.filter((c) => !c.answered);
  const list = all ? items : waiting;
  // the server sends the newest 50, so there may be more than what is counted here
  const full = items.length >= 50;
  return (
    <section className="ws-card" aria-label="Inbox">
      <h3>Inbox <span className="muted small">{waiting.length}{full ? "+" : ""} not answered</span></h3>
      {list.length === 0 && <p className="muted small">You have answered everything.</p>}
      <ul className="stack-s">{list.map((c) => (
        <li key={c.id}>
          <p className="small"><strong>@{c.handle}</strong> {c.reply ? "replied under" : c.bug ? "reported a bug in" : "commented on"} {c.title} <span className="muted">{c.at.slice(0, 10)}</span></p>
          <p className="small muted wrap-any">{c.body}</p>
          <button type="button" className="btn btn-s btn-ghost" aria-label={`Open ${c.title}: ${c.bug ? "bug report" : "comment"} by @${c.handle}, ${c.at.slice(0, 10)}`} onClick={() => navigate(`/discover?mod=${c.ident}&tab=${c.bug ? "bugs" : "comments"}`)}>Open</button>
        </li>
      ))}</ul>
      <button type="button" className="linkish" onClick={() => setAll(!all)}>{all ? "Only the unanswered" : `Show all ${items.length}`}</button>
      {full && <p className="muted small">Only the 50 newest are listed here. Older ones are on each mod's page.</p>}
    </section>
  );
}

function SharedMods() {
  const backend = useBackend();
  const [mods, setMods] = useState<TeamMod[]>([]);
  // a failed look keeps the list, and with it whatever is being typed
  const load = () => { backend.workshop.invitations().then(setMods, () => undefined); };
  const { key } = useLocation();
  useEffect(load, [backend, key]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { window.addEventListener("focus", load); return () => window.removeEventListener("focus", load); }, [backend]); // eslint-disable-line react-hooks/exhaustive-deps
  if (mods.length === 0) return null;
  return <>{mods.map((m) => <SharedMod key={`${m.ident}-${m.accepted}`} mod={m} changed={load} />)}</>;
}

function SharedMod({ mod, changed }: { mod: TeamMod; changed(): void }) {
  const backend = useBackend();
  const navigate = useNavigate();
  const act = useApp((s) => s.act);
  const theirs = (mod.pendingDescription ?? mod.description ?? "").trim();
  const [text, setText] = useState(() => unsent.get(mod.ident) ?? mod.pendingDescription ?? mod.description ?? "");
  const [leaving, setLeaving] = useState(false);
  const [numbers, setNumbers] = useState(false);
  // what is typed and not sent survives a look at another screen
  useEffect(() => { if (mod.accepted && text.trim() !== theirs) unsent.set(mod.ident, text); else unsent.delete(mod.ident); }, [mod.ident, mod.accepted, text, theirs]);
  const seen = useRef(theirs);
  useEffect(() => {
    const before = seen.current;
    seen.current = theirs;
    setText((t) => (t.trim() === before ? theirs : t));
  }, [theirs]);
  const answer = async (accept: boolean) => {
    if (await act(async () => { await backend.workshop.answerInvite(mod.ident, accept); return true; }, accept ? "You are now a co-author" : "Removed from your list")) changed();
  };
  return (
    <section className="ws-card" aria-label={`Shared mod ${mod.title}`}>
      <h3>{mod.title} <span className="muted small mono">{mod.ident}</span> {mod.accepted && <Badges mod={mod} />}</h3>
      {!mod.accepted ? <p className="ws-help">{mod.ident.split("/")[0]} invited you to co-author this mod. If you accept, your name appears on its page; you can edit the page text and mark bug reports fixed. <button type="button" className="btn btn-s" onClick={() => void answer(true)}>Accept</button> <button type="button" className="btn btn-s btn-ghost" onClick={() => void answer(false)}>Decline</button></p> : <>
        <p><button type="button" className="btn btn-s btn-ghost" onClick={() => navigate(`/discover?mod=${mod.ident}`)}>Open mod page</button> <button type="button" className="btn btn-s btn-ghost" onClick={() => navigate(`/discover?mod=${mod.ident}&tab=bugs`)}>Read bug reports</button> {!!mod.newComments && <button type="button" className="btn btn-s btn-ghost" onClick={() => navigate(`/discover?mod=${mod.ident}&tab=comments`)}>Read comments</button>} <button type="button" className="btn btn-s btn-ghost" aria-expanded={numbers} onClick={() => setNumbers(!numbers)}>Statistics</button></p>
        {numbers && <CreatorStats ident={mod.ident} />}
        {mod.pendingDescription && <p className="ws-note" role="status">A new text is waiting for a moderator.</p>}
        {!mod.pendingDescription && mod.descriptionRejected && <p className="ws-note ws-note-bad" role="status">A moderator turned down the last text: {mod.descriptionRejected}</p>}
        <p className="ws-hint">Markdown works: **bold**, # headings, - lists and https links.</p>
        <VideoLink add={(url) => setText((t) => `${t.trim()}\n\n${url}\n`.trimStart())} />
        <PageEditor label="Text of the mod page" value={text} onChange={setText} />
        <div className="row-end">
          <button type="button" className="btn btn-s btn-ghost" onClick={() => setLeaving(true)}>Leave</button>
          {leaving && <Confirm title={`Leave ${mod.title}?`} confirmLabel="Leave" onClose={() => setLeaving(false)} onConfirm={() => { setLeaving(false); void answer(false); }}><p>You need a new invitation to come back. A text you have not sent is lost.</p></Confirm>}
          <button type="button" className="btn btn-s" disabled={!text.trim() || text.trim() === TEMPLATE.trim() || text.trim() === (mod.pendingDescription ?? mod.description ?? "").trim()} onClick={() => void act(async () => { await backend.workshop.setTeamDescription(mod.ident, text.trim()); return true; }, "Sent for review").then((ok) => { if (ok) changed(); })}>Send for review</button>
        </div>
      </>}
    </section>
  );
}

/** What waits under a mod: new comments and bug reports nobody marked fixed. */
function Badges({ mod }: { mod: { newComments?: number; openBugs?: number } }) {
  const fresh = mod.newComments ?? 0, bugs = mod.openBugs ?? 0;
  const some = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
  const grew = useChanged(fresh + bugs, (a, b) => b > a);
  if (!fresh && !bugs) return null;
  return (
    <span key={grew} className={`ws-badges${grew ? " bump" : ""}`}>
      {fresh > 0 && <span className="ws-badge" title={some(fresh, "new comment", "new comments")}><span aria-hidden="true">{fresh > 99 ? "99+" : fresh} new</span><span className="sr-only">{some(fresh, "new comment", "new comments")}</span></span>}
      {bugs > 0 && <span className="ws-badge ws-badge-bug" title={bugs > 99 ? "99+ open bug reports" : some(bugs, "open bug report", "open bug reports")}><span aria-hidden="true">{bugs > 99 ? "99+ bugs" : some(bugs, "bug", "bugs")}</span><span className="sr-only">{bugs > 99 ? "99+ open bug reports" : some(bugs, "open bug report", "open bug reports")}</span></span>}
    </span>
  );
}

/** The comments and bug reports of a mod, read and answered where its creator works, and whether players can write. */
function CommentsSwitch({ project, shown }: { project: WorkshopProject; shown: boolean }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const open = !project.commentsOff;
  const [which, setWhich] = useState<"comments" | "bugs">("comments");
  return (
    <section className="ws-card ws-talk" aria-label="Comments">
      <h3>Comments</h3>
      <label className="check"><input type="checkbox" checked={open} onChange={() => void act(async () => { await backend.workshop.setComments(project.ident, open); return true; }, open ? "Comments closed" : "Comments open")} /> Players can comment on this mod</label>
      <p className="ws-help">Closing them stops new comments and replies. What was already written stays on the page, and players can still report bugs.</p>
      {/* read only once the tab is opened, and only for a mod players can already see */}
      {shown && project.versions.some((v) => v.status === "published") && <>
        <div className="toolbar" role="group" aria-label="What to read">
          {(["comments", "bugs"] as const).map((w) => <button key={w} type="button" className={which === w ? "btn btn-s btn-ghost on" : "btn btn-s btn-ghost"} aria-pressed={which === w} onClick={() => setWhich(w)}>{w === "bugs" ? (project.openBugs ? `Bug reports (${project.openBugs} open)` : "Bug reports") : "Comments"}</button>)}
        </div>
        <Feedback ident={project.ident} part={which} versions={project.versions.filter((v) => v.status === "published").map((v) => v.rev)} />
      </>}
    </section>
  );
}

/** What a new creator still has to do, so the empty project is not a dead end. */
const STARTER = "https://github.com/Mod-Launcher-Horizon/horizonmods6-app/tree/main/docs/starter-mod";

function FirstSteps({ verified }: { verified: boolean }) {
  const backend = useBackend();
  const items: [boolean, string][] = [
    [verified, verified ? "Your repository is verified." : "Verify your repository in the Repository card above, so players can download from it."],
    [false, "Keep the finished files in a folder of a clone of that repository, with the game's folder layout."],
    [false, "Follow the three steps below: choose the folder and screenshots, describe the mod, build and publish."],
  ];
  return (
    <ol className="ws-first-steps" aria-label="Before your first version">
      {items.map(([done, text], n) => <li key={n} className={done ? "done" : ""}><i aria-hidden="true">{done ? "✓" : n + 1}</i><span>{text}</span></li>)}
      <li className="ws-starter"><button type="button" className="linkish" onClick={() => void backend.system.openUrl(STARTER)}>New to this? Open the starter mod</button></li>
    </ol>
  );
}

/** The validator's own words for a field are written for programs; these say what to type. */
const SAY: [RegExp, string][] = [
  [/^title$/, "Give the mod a title of up to 60 characters."],
  [/^rev$/, "Use three numbers with dots, like 1.0.0."],
  [/^blurb$/, "Write one or two sentences, up to 160 characters."],
  [/^credits(\.0(\.|$)|$)/, "Name the author."],
  [/^credits/, "Each person needs a name and what they did; a link is a full https address."],
  [/^licence$/, "Choose a licence."],
  [/^class$/, "Choose a type."],
  [/^target/, "Write at least one game version as numbers with dots, like 1.0.2.1."],
  [/^topics/, "Use lowercase letters, digits and dashes, 2 to 24 characters each, 12 topics at most."],
  [/^tunables/, "Each setting needs a name, a key of lowercase letters, digits and _, and a value inside its range."],
  [/^reuses/, "Each work needs its name, who made it, a full https address and its licence."],
  [/^launch/, "Give the path of the program inside the pack."],
  [/^clashes/, "Write each mod as author/name."],
  [/^place/, "Each file or folder needs a place below game:/horizon/, for example game:/horizon/tex/."],
  [/^externalNeeds/, "Each needs a name (up to 60 characters) and an https link to GitHub, GitLab, Codeberg, Radicle or git.gtahub.st. Version (up to 30) and note (up to 200) are one line each."],
  [/^needs/, "Write each mod as author/name, or author/name@^1.2.0 for certain versions."],
  [/^source\.repo$/, "Give the public https address of the repository on GitHub, GitLab or Codeberg, or a rad: id."],
  [/^source\.commit$/, "Give the full 40-character id of the commit, not a branch."],
  [/^source\.build\.toolchain$/, "Say which tools built it."],
  [/^source\.build\.command$/, "Say what you ran to build it."],
  [/^source\.build\.workflow$/, "Give the path of the workflow file in the repository."],
];
const plain = (i: { code: string; path: string; message: string }) => ({ path: i.path, message: (i.code === "schema" && SAY.find(([p]) => p.test(i.path))?.[1]) || i.message });

/** Parses the editor text and runs the shared manifest validator on it. */
/** The server's limit. */
const CHANGELOG_MAX = 2000;

export function validateManifest(text: string): { json: Record<string, unknown> | null; issues: { path: string; message: string }[]; /** What reviewers will look at; nothing to fix. */ notes: string[] } {
  let json: unknown;
  try { json = JSON.parse(text); } catch (e) { return { json: null, issues: [{ path: "", message: `Not valid JSON: ${(e as Error).message}` }], notes: [] }; }
  if (typeof json !== "object" || json === null || Array.isArray(json)) return { json: null, issues: [{ path: "", message: "The manifest must be a JSON object." }], notes: [] };
  const c = checkPack(json);
  return { json: json as Record<string, unknown>, issues: c.ok ? [] : c.issues.filter((i) => i.severity !== "review").map(plain), notes: c.ok ? (c.review ?? []).map((i) => i.message) : [] };
}

/** Reads a list out of a manifest somebody may have edited by hand: whatever is not a list of the wanted kind counts as left out (the validator names it). */
const listOf = <T,>(v: unknown, fits: (x: unknown) => x is T): T[] => (Array.isArray(v) ? v.filter(fits) : []);
const isText = (x: unknown): x is string => typeof x === "string";
const part = (o: unknown, key: string): unknown => (typeof o === "object" && o !== null ? (o as Record<string, unknown>)[key] : undefined);
const isCredit = (x: unknown): x is { who: string; role: string } => isText(part(x, "who"));
const isNeed = (x: unknown): x is { ident: string; range: string } => isText(part(x, "ident")) && isText(part(x, "range"));
const isPlaced = (x: unknown): x is { src: string; dest: string } => isText(part(x, "dest")) && part(x, "dest") !== "";

/** Letters that are not a plain letter plus a mark, so splitting the mark off does not help. */
const PLAIN: Record<string, string> = { ł: "l", đ: "d", ø: "o", ß: "ss", æ: "ae", œ: "oe", ı: "i", þ: "th", ð: "d" };
export const slug = (s: string) => s.toLowerCase().replace(/[łđøßæœıþð]/g, (c) => PLAIN[c]!).normalize("NFKD").replace(/\p{M}/gu, "").replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 49);
const IDENT = /^[a-z0-9][a-z0-9-]{1,38}\/[a-z0-9][a-z0-9-]{1,48}$/;

type Part = "version" | "versions" | "text" | "talk" | "team" | "tokens" | "stats";
const STEPS = ["Source and screenshots", "Details", "Publish"];
/** The sections of step 2, and which problems of pack.json each one holds. */
type Section = "basics" | "page" | "compat" | "deps" | "code" | "more";
const SECTIONS: readonly (readonly [Section, string, readonly string[]])[] = [
  ["basics", "Basics", ["ident", "title", "rev", "blurb", "licence", "class", "credits.0", "topics"]],
  ["page", "Description", []],
  ["compat", "Compatibility", ["target", "requires", "clashes"]],
  ["deps", "Dependencies", ["needs", "externalNeeds"]],
  ["code", "Code", ["entry", "permissions", "source"]],
  ["more", "Settings and credits", ["tunables", "reuses", "launch", "provides", "credits"]],
];
const MAX_SHOTS = 5;
const MAX_SHOT_BYTES = 2 * 1024 * 1024;
const KIND_LABEL = { github: "GitHub", gitlab: "GitLab", codeberg: "Codeberg", radicle: "Radicle" } as const;
type Proof = { kind: RepoKind; ref: string };
/** How the server names a verified repository: GitLab and Codeberg paths carry their forge, so the same path on two forges is told apart. */
const repoArg = (kind: RepoKind, name: string) => (kind === "gitlab" || kind === "codeberg" ? `${kind}:${name}` : name);
/** The repository of an address copied from the browser: without a page inside it, `.git`, or with `https://` left out. */
export function repoLink(raw: string): string {
  const l = raw.trim();
  const full = /^(github\.com|gitlab\.com|codeberg\.org)\//i.test(l) ? `https://${l}` : l.replace(/^http:/i, "https:");
  return full.replace(/[?#].*$/, "").replace(/^(https:\/\/gitlab\.com\/.+?)\/-\/.*$/i, "$1").replace(/^(https:\/\/(?:github\.com|codeberg\.org)\/[^/\s]+\/[^/\s]+)\/.+$/i, "$1").replace(/\.git\/?$/i, "");
}
/** The forge of a full repository address (https://host/owner/repo, or a GitLab project in groups), if it is one the server can verify. */
function forgeOf(link: string): Forge | null {
  const l = repoLink(link);
  if (/^https:\/\/github\.com\/[^/\s]+\/[^/\s]+\/?$/i.test(l)) return "github";
  // GitLab pages inside a project (/-/tree/...) are not a project address.
  if (/^https:\/\/gitlab\.com\/(?:[^/\s]+\/)+[^/\s]+\/?$/i.test(l) && !/\/-(\/|$)/.test(l)) return "gitlab";
  if (/^https:\/\/codeberg\.org\/[^/\s]+\/[^/\s]+\/?$/i.test(l)) return "codeberg";
  return null;
}
/** What each forge requires of the account that signs in. */
const NEEDS: Record<Forge, string> = {
  github: "You need admin rights on the repository.",
  gitlab: "You need to be a Maintainer or Owner of the project, and it must be public.",
  codeberg: "You need admin rights on the repository, and it must be public.",
};
const sameRepo = (r: RepoRef | null, proofs: Proof[]) => !!r && proofs.some((p) => r.kind === p.kind && r.name.toLowerCase() === p.ref.toLowerCase());

function Stepper({ at, reach, go }: { at: number; reach: number; go(n: number): void }) {
  return (
    <ol className="ws-steps" aria-label="Progress">
      {STEPS.map((label, n) => (
        <li key={label} className={n < at ? "done" : n === at ? "on" : ""} aria-current={n === at ? "step" : undefined}>
          <button type="button" className="ws-step" disabled={n > reach} onClick={() => go(n)}><i>{n < at ? "✓" : n + 1}</i>{label}</button>
        </li>
      ))}
    </ol>
  );
}

/** The server only accepts these file names for screenshots (no @, accents or other symbols), so a tile for any other name cannot be chosen. */
export const SHOT_NAME = /^[A-Za-z0-9][A-Za-z0-9._ \-/]{0,198}\.(png|jpe?g)$/i;

/** One picture of the chosen folder. The first bytes are read by the app; nothing is uploaded. */
function ShotTile({ file, order, full, src, ask, onToggle }: { file: ImageFile; order: number; full: boolean; src: string | undefined; ask(path: string): void; onToggle(): void }) {
  const big = file.size > MAX_SHOT_BYTES;
  const badName = !SHOT_NAME.test(file.path);
  useEffect(() => { if (!big) ask(file.path); }, [big, file.path]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <button type="button" className={order > 0 ? "ws-tile on" : "ws-tile"} aria-pressed={order > 0} disabled={((big || badName) || full) && order === 0} onClick={onToggle} title={badName ? `${file.path}: rename it to use letters, digits, space . _ - only` : file.path}>
      {src ? <img src={src} alt="" /> : <span className="ws-tile-ph small muted">{big ? "Over 2 MiB" : "Loading"}</span>}
      {badName && <span className="ws-tile-warn small">Rename the file</span>}
      {order > 0 && <b className="ws-tile-n" aria-label={`Screenshot ${order}`}>{order}</b>}
      <span className="ws-tile-name mono small">{file.path}</span>
    </button>
  );
}

type Draft = { text: string; description: string; pairs?: [string, string][]; /** Files left out of the pack; absent until the creator has chosen. */ out?: string[]; /** Every file that was in the folder then. */ files?: string[]; /** What the server had as the page text when this was written: a draft of an older text does not replace a newer one. */ base?: string | null; shots?: string[]; changelog?: string };
/** Uploading a pack made from a folder is switched off until the server has storage for it: packs are published from your repository. */
const FOLDER_UPLOAD = false;
const draftKey = (project: string, folder: string) => `hz.draft.${project}.${folder}`;
function readDraft(project: string, folder: string): Draft | null {
  try {
    const d = JSON.parse(globalThis.localStorage?.getItem(draftKey(project, folder)) ?? "null") as Draft | null;
    return d && typeof d.text === "string" && typeof d.description === "string" ? { ...d, out: Array.isArray(d.out) ? listOf(d.out, isText) : undefined, files: Array.isArray(d.files) ? listOf(d.files, isText) : undefined, shots: listOf(d.shots, isText), changelog: typeof d.changelog === "string" ? d.changelog : "" } : null;
  } catch { return null; }
}
function writeDraft(project: string, folder: string, d: Draft) {
  try { globalThis.localStorage?.setItem(draftKey(project, folder), JSON.stringify(d)); } catch { /* storage full or blocked: the draft is only a convenience */ }
}

/** Where the builder was, for as long as the app is open: publishing means leaving to commit and push, then coming back. */
type Place = { folder: string; step: number; built: BuiltPack | null; repoPath: string; channel: ReleaseChannel };
/** One per backend, so one session never sees the place of another. */
const placesOf = new WeakMap<object, Map<string, Place>>();

/** How many versions of a project are listed before "Show all". */
const FEW = 3;
const DEST = "game:/horizon/";
/** Whether installing the pack would put any file in the game. A bundle is a list of other mods, so it need not. */
export const installsNothing = (json: Record<string, unknown> | null) => !!json && json.class !== "bundle" && listOf(json.place, isPlaced).length === 0;
/** Rules that put the chosen files in the game the way they lie in the folder: a `horizon` folder is the game's own. */
/** A rule for the whole `horizon` folder, as earlier versions of the app wrote it, becomes one for each thing in it. */
export const splitRoot = (place: { src: string; dest: string }[], files: string[], out: Set<string>) =>
  place.flatMap((r) => (r.dest === DEST && r.src.replace(/\/$/, "") === "horizon" ? rulesFromLayout(files.filter((f) => f.startsWith("horizon/")), out) : [r]));
export function rulesFromLayout(files: string[], out: Set<string>, leave: string[] = []): { src: string; dest: string }[] {
  const mine = files.filter((f) => !out.has(f) && !leave.includes(f) && !/^pack\.json$|\.(hzpack|md)$/i.test(f));
  // one rule for each thing in `horizon/`: the folder itself is not a place a rule may name
  const top = (f: string) => { const own = f.startsWith("horizon/") ? "horizon/" : "", rest = f.slice(own.length); return { own, rest: rest.includes("/") ? `${rest.split("/")[0]}/` : rest }; };
  const tops = new Map(mine.map(top).map((t) => [t.own + t.rest, DEST + t.rest]));
  return [...tops].map(([src, dest]) => ({ src, dest }));
}

const parseList = (s: string, norm: (x: string) => string = (x) => x) => s.split(",").map((x) => norm(x.trim())).filter(Boolean);

/** A comma separated list. It keeps what is being typed (a trailing comma, a space) and only hands the parsed list on. */
type Offer = { value: string; label: string };
function ListField({ label, hint, error, value, placeholder, norm, suggest, onChange }: { label: string; hint: string; error?: string | undefined; value: string[]; placeholder?: string; norm?: (x: string) => string; /** Names to offer for the entry being typed. */ suggest?: (q: string) => Promise<Offer[]>; onChange(v: string[]): void }) {
  const [text, setText] = useState(value.join(", "));
  const hintId = useId();
  const key = value.join("\u0000");
  useEffect(() => { if (parseList(text, norm).join("\u0000") !== key) setText(value.join(", ")); }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div className="ws-fld"><label className="field">{label}<input className="input" value={text} placeholder={placeholder} aria-invalid={!!error} aria-describedby={hintId} onChange={(e) => { setText(e.target.value); onChange(parseList(e.target.value, norm)); }} /></label>
      {suggest && <Offers typed={text.slice(text.lastIndexOf(",") + 1).trim()} taken={value} suggest={suggest} pick={(v) => { const next = `${text.slice(0, text.lastIndexOf(",") + 1)} ${v}`.trimStart(); setText(next); onChange(parseList(next, norm)); }} />}
      <span id={hintId} className={error ? "ws-hint ws-err" : "ws-hint"}>{error ?? hint}</span></div>
  );
}

/** The mods that match what is being typed, to pick instead of writing author/name by heart. */
function Offers({ typed, taken, suggest, pick }: { typed: string; taken: string[]; suggest(q: string): Promise<Offer[]>; pick(value: string): void }) {
  const [found, setFound] = useState<Offer[]>([]);
  const ask = useRef(suggest);
  ask.current = suggest;
  useEffect(() => {
    // the last offers stay while the next are asked for, so the list does not blink at every letter
    if (typed.length < 2 || typed.includes("@")) setFound([]);
    // a full name with a version is done: nothing to offer
    if (typed.length < 2 || typed.includes("@")) return;
    let live = true;
    const t = setTimeout(() => ask.current(typed).then((f) => { if (live) setFound(f); }, () => undefined), 250);
    return () => { live = false; clearTimeout(t); };
  }, [typed]);
  const offered = found.filter((f) => f.value !== typed && !taken.some((t) => t.split("@")[0] === f.value)).slice(0, 5);
  if (!offered.length) return null;
  return <div className="ws-offers" role="group" aria-label="Matching mods">{offered.map((f) => <button key={f.value} type="button" className="btn btn-s" onClick={() => pick(f.value)}><Cover ident={f.value} size="thumb" />{f.label} <span className="muted mono">{f.value}</span></button>)}</div>;
}

const EMPTY_ABOUT = "Your mod page text goes here. Write it under About this mod.";

/** The mod page as players will see it, drawn from what the form holds right now. */
function ModPreview({ json, description, sources, adult, ident }: { json: Record<string, unknown> | null; description: string; sources: string[]; adult: boolean; ident: string }) {
  const j = json ?? {};
  const id = String(j.ident ?? "") || ident;
  const author = listOf(j.credits, isCredit)[0]?.who || id.split("/")[0];
  const topics = listOf(j.topics, isText);
  const needs = listOf(j.needs, isNeed);
  const place = listOf(j.place, isPlaced);
  const look: ModLook = { ident: id, title: String(j.title ?? "").trim() || "Untitled mod", blurb: String(j.blurb ?? ""), class: String(j.class ?? ""), nsfw: adult, owner: author ?? "", rev: String(j.rev ?? ""),
    builds: listOf(part(j.target, "builds"), isText), topics, licence: String(j.licence ?? ""), description, needs, externalNeeds: listOf(j.externalNeeds, (n): n is { name: string; url: string; version?: string; note?: string } => isText(part(n, "name")) && isText(part(n, "url"))), installsTo: place.map((p) => p.dest), cover: sources[0] ?? null };
  const flags = Object.fromEntries(["menu", "spawns", "playerState", "economy", "network"].map((f) => [f, part(j.features, f) === true]));
  const repo = part(j.source, "repo"), commit = part(j.source, "commit");
  const does = <WhatItDoes permissions={listOf(j.permissions, isText)} features={flags} source={isText(repo) && isText(commit) && repo ? { repo, commit } : undefined} />;
  const [tab, setTab] = useState<"page" | "card">("page");
  const [big, setBig] = useState(false);
  const tabs = (
    <div className="ws-tabs" role="tablist" aria-label="Preview" onKeyDown={tabKeys}>
      {(["page", "card"] as const).map((t) => <button key={t} type="button" role="tab" aria-selected={tab === t} tabIndex={tab === t ? 0 : -1} className={tab === t ? "on" : ""} onClick={() => setTab(t)}>{t === "page" ? "Mod page" : "Discover card"}</button>)}
    </div>
  );
  return (
    <section className="ws-card ws-prev" aria-label={tab === "card" ? "Preview of the Discover card" : "Preview of the mod page"}>
      {tabs}
      {tab === "card" ? (
        <>
          <div className="ws-tilebox"><ModTile mod={look} foot={<span className="btn btn-primary btn-s" aria-hidden="true">Get</span>} /></div>
          <span className="ws-hint">This is the tile in Discover. It shows your first screenshot, or generated artwork when there is none.</span>
        </>
      ) : (
        <>
          <button type="button" className="btn btn-s btn-ghost ws-bigbtn" onClick={() => setBig(true)}>Open as a window</button>
          <ModView mod={look} sources={sources} emptyAbout={EMPTY_ABOUT}>{does}</ModView>
        </>
      )}
      {big && <Modal title="Preview of the mod page" wide onClose={() => setBig(false)}><ModView mod={look} sources={sources} emptyAbout={EMPTY_ABOUT}>{does}</ModView></Modal>}
    </section>
  );
}

function PackBuilder({ toShots, onShots, onStage, projectId, ident, adult, repos, pageText, sent: used, unknown }: { /** Asked to show the screenshot picker, and told once it is there. */ toShots: boolean; onShots(): void; /** How far a version has got here, for the line above. */ onStage(folder: boolean, built: boolean): void; /** The account could not be read, so nothing is known about its repositories. */ unknown: boolean; /** Version numbers the server already has for this mod. */ sent: string[]; projectId: string; ident: string; adult: boolean; repos: Proof[]; /** The page text the server holds: the one waiting for a moderator, else the approved one. Null while unknown. */ pageText: string | null }) {
  const backend = useBackend();
  const refresh = useApp((s) => s.refresh);
  const act = useApp((s) => s.act);
  const [step, setStep] = useState(0);
  useEffect(() => {
    if (!toShots) return;
    setStep(0);
    const t = setTimeout(() => { document.querySelector(".ws-shots")?.scrollIntoView({ block: "start" }); onShots(); }, 50);
    return () => clearTimeout(t);
  }, [toShots, onShots]);
  const lastStep = useRef(0);
  const way = useRef<"" | "on" | "back">(""); // which way the last change of step went
  if (lastStep.current !== step) { way.current = step > lastStep.current ? "on" : "back"; lastStep.current = step; }
  const [section, setSection] = useState<Section>("basics");
  const [folder, setFolder] = useState<string | null>(null);
  const [files, setFiles] = useState<string[]>([]);
  const [otherMod, setOtherMod] = useState(""); // the identifier the folder's pack.json had, when it is not this project's
  const [appeared, setAppeared] = useState<string[]>([]); // files found by a build that the list did not have
  const [images, setImages] = useState<ImageFile[]>([]);
  const [links, setLinks] = useState<string[]>([]);
  const [moreImages, setMoreImages] = useState(0);
  const [notPushed, setNotPushed] = useState(false); // the pack in the repository is not the one that was built
  const [repo, setRepoRef] = useState<RepoRef | null>(null);
  const [out, setOut] = useState<Set<string>>(new Set());
  const [shots, setShots] = useState<string[]>([]);
  /** Before and after pictures the creator paired, as paths. */
  const [pairs, setPairs] = useState<[string, string][]>([]);
  const [pickBefore, setPickBefore] = useState("");
  const [pickAfter, setPickAfter] = useState("");
  const paired = pairs.filter(([b, a]) => shots.includes(b) && shots.includes(a));
  const unpicked = shots.filter((p) => !paired.some((x) => x.includes(p)));
  /** The file name, or the whole path where two folders have the same one. */
  const short = (p: string) => { const name = p.split("/").pop()!; return shots.filter((x) => x.split("/").pop() === name).length > 1 ? p : name; };
  const pairIndexes = () => paired.map(([b, a]): [number, number] => [shots.indexOf(b), shots.indexOf(a)]);
  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  const asked = useRef(new Set<string>());
  const [text, setText] = useState("{}");
  const [description, setDescription] = useState("");
  const base = useRef<string | null>(null);
  /** A text written here before, kept until the server's text is known: only then is it clear whether it is still current. */
  const kept = useRef<{ text: string; base: string } | null>(null);
  const places = placesOf.get(backend) ?? new Map<string, Place>();
  placesOf.set(backend, places);
  const [built, setBuilt] = useState<BuiltPack | null>(null);
  useEffect(() => { onStage(folder !== null, built !== null); }, [folder, built]); // eslint-disable-line react-hooks/exhaustive-deps
  const [channel, setChannel] = useState<ReleaseChannel>("release");
  const [changelog, setChangelog] = useState("");
  const tooLong = [...changelog].length > CHANGELOG_MAX; // counted in characters, as the server counts
  const [repoAddress, setRepoAddress] = useState("");
  const [importing, setImporting] = useState(false);
  const [caps, setCaps] = useState({ packUpload: true, repoPacks: true });
  const [repoPath, setRepoPath] = useState("");
  // The commit to publish from: "" is the repository's latest commit; the list is what this folder's repository has pushed.
  const [commits, setCommits] = useState<PushedCommit[]>([]);
  const [commit, setCommit] = useState("");
  useEffect(() => {
    setCommit("");
    if (!folder || !built) { setCommits([]); return; }
    // the pack is pushed from another program, so the list is read again on the way back
    const read = () => void backend.workshop.pushedCommits(folder).then(setCommits, () => setCommits([]));
    read();
    window.addEventListener("focus", read);
    return () => window.removeEventListener("focus", read);
  }, [backend, folder, built]);
  const [onServer, setOnServer] = useState<GalleryState | null>(null);
  const [restored, setRestored] = useState<string | null>(null); // the scanned draft, kept while unsaved edits of this folder are shown
  useEffect(() => { backend.workshop.capabilities().then(setCaps, () => undefined); }, [backend]);
  useEffect(() => { backend.workshop.gallery(projectId).then(setOnServer, () => setOnServer(null)); }, [backend, projectId]);
  // An untouched box follows the server's text; what the creator wrote here stays.
  const follow = (text: string) => { const was = base.current ?? "";
    const mine = kept.current?.base === text ? kept.current.text : null;
    base.current = text; kept.current = null;
    setDescription((cur) => (cur === "" || cur === was ? mine ?? text : cur));
  };
  useEffect(() => {
    if (pageText !== null) { follow(pageText); return; }
    let live = true;
    backend.catalog.detail(ident).then((d) => { if (live) follow(d.description); }, () => undefined);
    return () => { live = false; };
  }, [backend, ident, pageText]); // eslint-disable-line react-hooks/exhaustive-deps
  const v = useMemo(() => validateManifest(text), [text]);
  const handle = useApp((s) => (s.account.kind === "member" ? s.account.handle : ""));
  // 2.0.1-rc.1: the server refuses it on Release, where every player would get it as an update
  const testVersion = /^\d+\.\d+\.\d+-/.test(String(v.json?.rev ?? ""));
  // text that cannot be read is left alone: a field set now would replace all of it
  const setJson = (k: string, val: unknown) => { if (!v.json) return; setText(JSON.stringify({ ...(v.json ?? {}), [k]: val }, null, 2)); setBuilt(null); };
  /** The game ports the creator can say the mod works with: the ones HorizonMods lists, plus any the manifest already names. */
  const [portNames, setPortNames] = useState<{ id: string; label: string }[]>([]);
  useEffect(() => { void backend.ports.list().then((p) => setPortNames(p.supportedNames.map((n) => ({ id: n.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, ""), label: n }))), () => undefined); }, [backend]);
  const chosenPorts = listOf(part(v.json?.requires, "ports"), isText);
  const setPorts = (ports: string[]) => {
    const { ports: _old, ...rest } = (v.json?.requires as Record<string, unknown> | undefined) ?? {};
    const next = ports.length ? { ...rest, ports } : rest;
    setJson("requires", Object.keys(next).length ? next : undefined);
  };
  /** The description has to name an author, so a new author name goes into an untouched "By ..." opening, or into an empty description. */
  const setAuthor = (who: string) => {
    if (!v.json) return;
    const blurb = String(v.json?.blurb ?? "");
    const old = credits[0]?.who ?? "";
    const untouched = blurb.trim() === "" || (old !== "" && blurb === `By ${old}. `);
    setText(JSON.stringify({ ...(v.json ?? {}), credits: [{ who, role: "author" }, ...credits.slice(1)], ...(untouched ? { blurb: who ? `By ${who}. ` : "" } : {}) }, null, 2));
    setBuilt(null);
  };
  const credits = listOf(v.json?.credits, isCredit);
  const builds = listOf(part(v.json?.target, "builds"), isText);
  const topics = listOf(v.json?.topics, isText);
  const launchExe = (v.json?.launch as { exe?: string } | undefined)?.exe;
  const entries = Array.isArray(v.json?.entry) ? (v.json.entry as ({ file?: unknown } | null)[]) : [];
  const code = [...entries.map((e) => e?.file), launchExe].find((f): f is string => typeof f === "string" && f !== "" && !files.includes(f));
  const empty = installsNothing(v.json);
  const noSource = hasCode(v.json) && v.json?.schema !== 2;
  // the server takes only a number above every earlier one
  const rev = String(v.json?.rev ?? "");
  const taken = /^\d+\.\d+\.\d+([-+].+)?$/.test(rev) && used.some((r) => compareRev(rev, r) <= 0);
  /** What the rules install, compared with what goes into the pack. */
  const rules = listOf(v.json?.place, isPlaced);
  const under = (f: string, src: string) => f === src || f.startsWith(src.endsWith("/") ? src : `${src}/`);
  const packed = files.filter((f) => !out.has(f));
  const nowhere = rules.map((r) => r.src).filter((src) => !packed.some((f) => under(f, src)));
  const all = Array.isArray(v.json?.place) ? (v.json.place as unknown[]).map((p) => part(p, "src")).filter(isText) : [];
  const loose = packed.filter((f) => !all.some((src) => under(f, src)) && !shots.includes(f) && !/^pack\.json$|\.(hzpack|md)$|(^|\/)(licen[cs]e|readme|copying|notice)[^/]*$/i.test(f) && f !== v.json?.licenceFile);
  const needs = (Array.isArray(v.json?.needs) ? (v.json.needs as unknown[]) : []).map((n) => { const id = part(n, "ident"), r = part(n, "range"); return isText(id) ? (isText(r) && r !== "*" ? `${id}@${r}` : id) : ""; }).filter(Boolean);
  const stop = v.issues.length > 0 || empty || taken || nowhere.length > 0;
  const reach = !folder ? 0 : stop ? 1 : 2;
  const matches = sameRepo(repo, repos);
  /** With several verified repositories the server needs to know which one; the folder's own repository is the natural answer. */
  const from = matches && repo ? repoArg(repo.kind, repo.name) : undefined;
  const prefix = repo?.prefix ?? "";
  // marked like the server marks them, so the preview shows the slider
  const marks = JSON.stringify(paired);
  const sources = useMemo(() => shots.flatMap((p) => {
    const src = thumbs[p];
    if (!src) return [];
    const list = JSON.parse(marks) as [string, string][];
    const n = list.findIndex((x) => x.includes(p));
    if (n >= 0) return [`${src}#${list[n]![0] === p ? "before" : "after"}=${n}`];
    const named = /^(.*)[-_](before|after)(\.(?:png|jpe?g))$/i.exec(p);
    if (!named) return [src];
    const [, stem, side] = named;
    const other = side!.toLowerCase() === "before" ? "after" : "before";
    const mate = shots.find((x) => !list.some((pair) => pair.includes(x)) && new RegExp(`[-_]${other}\\.(?:png|jpe?g)$`, "i").test(x) && x.replace(/[-_](before|after)\.[^.]+$/i, "").toLowerCase() === stem!.toLowerCase());
    // numbered after the chosen ones, one number for both halves
    return [mate ? `${src}#${side!.toLowerCase()}=${list.length + shots.indexOf(side!.toLowerCase() === "before" ? p : mate)}` : src];
  }), [shots, thumbs, marks]);

  const ask = (p: string) => {
    if (!folder || asked.current.has(p)) return;
    asked.current.add(p);
    backend.workshop.image(folder, p).then((i) => setThumbs((t) => ({ ...t, [p]: `data:${i.mime};base64,${i.data}` })), () => undefined);
  };
  const move = (p: string, d: -1 | 1) => setShots((cur) => { const i = cur.indexOf(p), j = i + d; if (i < 0 || j < 0 || j >= cur.length) return cur; const out = [...cur]; [out[i], out[j]] = [out[j]!, out[i]!]; return out; });
  const toggle = (p: string) => {
    // players see a screenshot on the mod page; it goes into the pack only when a rule installs it
    if (!shots.includes(p) && shots.length < MAX_SHOTS && !rules.some((r) => under(p, r.src))) { setOut((o) => new Set([...o, p])); setBuilt(null); }
    pick1(p);
  };
  const pick1 = (p: string) => setShots((cur) => (cur.includes(p) ? cur.filter((x) => x !== p) : cur.length < MAX_SHOTS ? [...cur, p] : cur));
  const load = (scan: { folder: string; files: string[]; draft: unknown; images: ImageFile[]; links?: string[]; moreImages?: number; repo: RepoRef | null }) => {
    asked.current = new Set(); setThumbs({}); setShots([]);
    setAppeared([]); setFolder(scan.folder); setFiles(scan.files); setImages(scan.images); setRepoRef(scan.repo);
    const d = scan.draft as Record<string, unknown>; const c = d.credits as unknown[] | undefined; const noBlurb = String(d.blurb ?? "").trim() === "";
    const suggested = new Set([...defaultLeftOut(scan.files), ...junkFiles(scan.files)]);
    // no rules yet, but the folder already has the game's own layout: the rules follow from it
    if (listOf(d.place, isPlaced).length === 0 && scan.files.some((f) => f.startsWith("horizon/"))) d.place = rulesFromLayout(scan.files.filter((f) => f.startsWith("horizon/")), suggested);
    else if (Array.isArray(d.place) && d.place.some((p) => part(p, "dest") === DEST)) d.place = splitRoot(d.place as { src: string; dest: string }[], scan.files, suggested);
    const fresh = JSON.stringify(handle && (!c || c.length === 0) ? { ...d, credits: [{ who: handle, role: "author" }], ...(noBlurb ? { blurb: `By ${handle}. ` } : {}) } : d, null, 2);
    // A version always belongs to the project it is published to, so its identifier is not a free choice.
    const pin = (t: string) => { try { return ((j) => JSON.stringify({ ...j, ident, ...(Array.isArray(j.place) ? { place: splitRoot(j.place, scan.files, suggested) } : {}) }, null, 2))(JSON.parse(t)); } catch { return t; } };
    const theirs = typeof d.ident === "string" ? d.ident : "";
    setOtherMod(theirs !== "" && theirs !== ident ? theirs : "");
    const saved = readDraft(projectId, scan.folder);
    setText(pin(saved?.text ?? fresh)); setRestored(saved && saved.text !== fresh ? pin(fresh) : null);
    if (saved?.description) {
      if (base.current === null) kept.current = { text: saved.description, base: saved.base ?? "" };
      else if ((saved.base ?? "") === base.current) setDescription(saved.description);
    }
    setShots((saved?.shots ?? []).filter((p) => scan.images.some((i) => i.path === p)).slice(0, MAX_SHOTS));
    setPairs(Array.isArray(saved?.pairs) ? saved.pairs.filter((x) => Array.isArray(x) && x.length === 2) : []);
    setChangelog(saved?.changelog ?? "");
    // files that came into the folder since the draft was written get the suggestion, like all of them did at first
    const known = saved?.files ? new Set(saved.files) : null;
    setOut(saved?.out ? new Set([...saved.out, ...(known ? [...suggested].filter((f) => !known.has(f)) : [])]) : suggested);
    setLinks(scan.links ?? []); setMoreImages(scan.moreImages ?? 0);
    setBuilt(null);
  };
  // Edits survive leaving the screen: they are kept on this computer, per project and folder.
  useEffect(() => { if (folder && !kept.current) writeDraft(projectId, folder, { text, description, out: [...out], files, base: base.current, shots, pairs, changelog }); }, [projectId, folder, files, text, description, out, shots, pairs, changelog]);
  useEffect(() => { if (folder) places.set(projectId, { folder, step, built, repoPath, channel }); }, [projectId, folder, step, built, repoPath, channel]);
  const lastKey = `hz.folder.${projectId}`;
  const [last, setLast] = useState<string | null>(() => globalThis.localStorage?.getItem(lastKey) ?? null);
  const open = async (dir: string) => {
    const scan = await act(() => backend.workshop.scanFolder(dir));
    if (!scan) return;
    load({ ...scan, folder: dir });
    try { globalThis.localStorage?.setItem(lastKey, dir); setLast(dir); } catch { /* remembering the folder is only a convenience */ }
  };
  // back from another screen: the same folder, step and built pack
  useEffect(() => {
    const at = places.get(projectId);
    if (!at) return;
    let live = true;
    backend.workshop.scanFolder(at.folder).then((scan) => {
      if (!live) return;
      load({ ...scan, folder: at.folder });
      setStep(at.step); setBuilt(at.built); setRepoPath(at.repoPath); setChannel(at.channel);
    }, () => { places.delete(projectId); });
    return () => { live = false; };
  }, [backend, projectId]); // eslint-disable-line react-hooks/exhaustive-deps
  const pick = async () => {
    const dir = await backend.system.pickFolder();
    if (dir) await open(dir);
  };
  const importRepo = async () => {
    setImporting(true);
    const scan = await act(() => backend.workshop.importRepo(repoAddress));
    setImporting(false);
    if (scan) load(scan);
  };
  /** The folder is read again before a build: a file added since the list was made must be seen before it can ship.
   * Returns the list to leave out, or null when the creator has to look at the list first. */
  const leftOutNow = async () => {
    const now = await act(() => backend.workshop.scanFolder(folder as string));
    if (!now) return null;
    const known = new Set(files);
    const before = collapse(files, out);
    const auto = new Set([...defaultLeftOut(now.files), ...junkFiles(now.files)]);
    // the build writes pack.json itself
    const added = now.files.filter((f) => !known.has(f) && f !== "pack.json");
    const stays = (f: string) => auto.has(f) || before.some((e) => f === e || f.startsWith(`${e}/`));
    const next = new Set([...out, ...added.filter(stays)]);
    const fresh = added.filter((f) => !stays(f));
    setFiles(now.files); setOut(next); setLinks(now.links ?? []); setAppeared(fresh);
    if (fresh.length > 0) { setBuilt(null); return null; }
    return collapse(now.files, next);
  };
  const build = async () => {
    // the program may have been built again since its hash was written down
    const json = v.json?.schema === 2 && part(v.json.source, "build") ? await act(() => withOutputs(v.json!, (f) => backend.system.fileHash(`${folder}/${f}`).then((h) => h.sha256))) : v.json;
    if (!json) return;
    if (json !== v.json) setText(JSON.stringify(json, null, 2));
    const exclude = await leftOutNow();
    if (!exclude) return;
    const b = await act(() => backend.workshop.buildPack(folder as string, json, exclude));
    if (b && testVersion && channel === "release") setChannel("beta");
    if (b) { setNotPushed(false); setBuilt(b); setRepoPath(b.repoPath ?? ""); }
  };
  /** The long description first, then the version, then the screenshots (the server reads them from the same repository). */
  const send = async (publish: () => Promise<unknown>, done: string) => {
    // only a text that differs: sending the approved one again would withdraw a change that waits for a moderator
    if (description.trim() && description.trim() !== TEMPLATE.trim() && description.trim() !== (base.current ?? "").trim() && !(await act(async () => { await backend.workshop.setDescription(projectId, description.trim()); return true; }))) return;
    const sent = await act(publish, done);
    if (!sent) return;
    // this version is on its way: its notes and pictures do not belong to the next one
    setChangelog("");
    if (shots.length > 0 && await act(async () => { await backend.workshop.setGallery(projectId, shots.map((p) => prefix + p), from, pairIndexes()); return true; }, "Screenshots sent for review")) { setShots([]); setPairs([]); }
    forgetShots(projectId);
    void backend.workshop.gallery(projectId).then(setOnServer, () => undefined);
  };
  /** Screenshots on their own: for a version that is already out, or when they did not go with it. */
  // what the server holds (the waiting set, else the published one), as pictures of the chosen folder, in its order
  const waitingShots = onServer?.items.filter((i) => i.status === "in_review") ?? [];
  const serverSet = [...(waitingShots.length ? waitingShots : onServer?.items ?? [])].sort((a, b) => a.position - b.position);
  const local = (path: string) => (path.startsWith(prefix) ? path.slice(prefix.length) : path);
  const serverShots = serverSet.map((i) => local(i.path)).filter((p) => images.some((f) => f.path === p)).slice(0, MAX_SHOTS);
  /** Sending replaces the whole set, so the ones this folder lacks would leave the page: said before, not after. */
  const lacking = serverSet.length - serverShots.length;
  const fromServer = () => {
    setShots(serverShots);
    setPairs(serverSet.flatMap((b) => {
      const a = b.side === "before" && serverSet.find((x) => x.side === "after" && x.n === b.n);
      return a && serverShots.includes(local(b.path)) && serverShots.includes(local(a.path)) ? [[local(b.path), local(a.path)] as [string, string]] : [];
    }));
  };
  const sendShots = async () => {
    await act(() => backend.workshop.setGallery(projectId, shots.map((p) => prefix + p), from, pairIndexes()), "Screenshots sent for review");
    forgetShots(projectId);
    void backend.workshop.gallery(projectId).then(setOnServer, () => undefined);
  };
  /** The first problem the validator found for a field (its own path or anything below it). */
  const err = (p: string) => (p === "rev" && taken ? used.includes(rev) ? `Version ${rev} was already sent. Raise the number for a new one.` : `Version ${rev} is lower than one you already sent. Use a higher number.` : undefined) ?? v.issues.find((i) => i.path === p || i.path.startsWith(p + "."))?.message;
  const COVERED = ["title", "rev", "ident", "blurb", "licence", "class", "target", "credits", "topics", "requires.ports", "needs", "clashes", "tunables", "reuses", "externalNeeds", ...(v.json?.class === "hook" ? ["launch", "provides"] : []), ...(hasCode(v.json) ? ["entry", "permissions", ...(v.json?.schema === 2 ? ["source.repo", "source.commit", "source.build"] : [])] : [])];
  const other = v.issues.filter((i) => !COVERED.some((p) => i.path === p || i.path.startsWith(p + ".")));
  const field = (k: "ident" | "title" | "rev" | "blurb", label: string, hint: string, max?: number, locked = false) => {
    const e = err(k), val = String(v.json?.[k] ?? "");
    return (
      <div className="ws-fld"><label className="field">{label}<input className="input" value={val} disabled={!folder || !v.json} readOnly={locked} aria-invalid={!!e} aria-describedby={`ws-${k}`} onChange={(ev) => setJson(k, ev.target.value)} /></label>
        <span id={`ws-${k}`} className={e ? "ws-hint ws-err" : "ws-hint"}>{e ?? hint}{max && !e ? ` ${val.length}/${max}` : ""}</span></div>
    );
  };
  const sections = SECTIONS.filter(([id]) => id !== "code" || (!!folder && !!v.json && hasCode(v.json)));
  const shown = sections.some(([id]) => id === section) ? section : "basics";
  /** Sections with something to fix. The most exact path wins: credits.0 is the author, the other credits are other people. */
  const broken = new Set(v.issues.flatMap((i) => {
    const hits = sections.flatMap(([id, , paths]) => paths.filter((p) => i.path === p || i.path.startsWith(p + ".")).map((p) => [p.length, id] as const));
    return hits.sort((a, b) => b[0] - a[0]).slice(0, 1).map(([, id]) => id);
  }));
  if (taken) broken.add("basics");
  const depCount = needs.length + (Array.isArray(v.json?.externalNeeds) ? v.json.externalNeeds.length : 0);
  const findMods = async (q: string) => (await backend.catalog.search({ q })).items.filter((m) => m.ident !== ident).map((m) => ({ value: m.ident, label: m.title }));
  const writeJson = (j: Record<string, unknown>) => { setText(JSON.stringify(j, null, 2)); setBuilt(null); };
  const nav = (back: number | null, next: { label: string; to: number; ok: boolean } | null) => (
    <div className="ws-nav">
      {back !== null ? <button type="button" className="btn btn-ghost" onClick={() => setStep(back)}>Back</button> : <span />}
      {next && <button type="button" className="btn btn-primary" disabled={!next.ok} onClick={() => setStep(next.to)}>{next.label}</button>}
    </div>
  );

  return (
    <section className="ws-build" aria-label="Pack builder" data-way={way.current || undefined}>
      <div className="sec-head"><h2>New version</h2></div>
      <Stepper at={step} reach={reach} go={setStep} />

      {step === 0 && (
        <>
          <div className="ws-card ws-folder">
            <h3><i>1</i> Choose the folder with your mod</h3>
            <p className="ws-help">Pick the folder that holds your finished files, laid out the way the game expects them. If it is a clone of your GitHub, GitLab, Codeberg or Radicle repository, HorizonMods finds the repository and the screenshot paths on its own.</p>
            <div className="toolbar">
              <button type="button" className={folder ? "btn" : "btn btn-primary"} onClick={() => void pick()}>Choose folder</button>
              <span className="mono muted small ws-path">{folder ?? "No folder chosen"}</span>
            </div>
            {!folder && last && <div className="toolbar"><span className="small muted">Last time:</span><span className="mono small ws-path">{last}</span><button type="button" className="btn btn-s" onClick={() => void open(last)}>Use again</button></div>}
            <form className="toolbar" onSubmit={(e) => { e.preventDefault(); void importRepo(); }}>
              <label className="grow"><span className="sr-only">Repository address</span><input className="input" placeholder="Or import: github.com/you/your-mod, gitlab.com/..., codeberg.org/..., or rad:z..." value={repoAddress} onChange={(e) => setRepoAddress(e.target.value)} /></label>
              <button type="submit" className="btn" disabled={!repoAddress.trim() || importing}>{importing ? "Importing..." : "Import"}</button>
            </form>
            <p className="ws-hint">Importing is for a mod you no longer have on disk. Private repositories work too: Git uses your own sign-in, and only the pack you publish ever leaves your computer.</p>
            {folder && otherMod && <div className="note note-warn" role="alert"><strong>This folder&apos;s pack.json is for another mod</strong><span>It says <span className="mono">{otherMod}</span>. Building for this project changes its identifier to <span className="mono">{ident}</span>. If that is not what you want, choose another folder.</span></div>}
            {folder && code && <p className="status-warn small"><span className="mono">{code}</span> is not in this folder, so the pack can't be built. It is the code your mod runs: build it, copy it here and choose the folder again.</p>}
            {links.length > 0 && <p className="status-warn small">Left out, because a pack cannot hold links: <span className="mono">{links.slice(0, 3).join(", ")}</span>{links.length > 3 ? ` and ${links.length - 3} more` : ""}. Copy the real files here if players need them.</p>}
            {files.length > 0 && <p className="ws-hint">The finished pack may be up to 75 MiB. Leave out what players do not need.</p>}
            {files.length > 0 && <FilePicker files={files} out={out} onChange={(next) => { setOut(next); setBuilt(null); }} />}
            {files.length > 0 && (
              <p className="ws-files small">
                <strong>{files.length} files found</strong>
                <span className="mono">{files.slice(0, 6).join("  ·  ")}{files.length > 6 ? `  ·  +${files.length - 6} more` : ""}</span>
              </p>
            )}
            {folder && (repo ? (
              <p className={matches ? "status-ok small" : "status-warn small"}>
                {KIND_LABEL[repo.kind]} repository <span className="mono">{repo.name}</span>
                {matches ? ", one of those you verified." : repos.length > 0 ? `. You verified ${repos.map((r) => r.ref).join(", ")}, so publishing from this one will be refused.` : unknown ? ". Your verified repositories could not be loaded." : ". Your account has no verified repository yet; verify it above before publishing."}
              </p>
            ) : (
              <p className="status-warn small">No GitHub, GitLab, Codeberg or Radicle remote found for this folder. Mods are published from your verified repository, so choose a clone of it before you publish. You can still build the pack and try it in your game.</p>
            ))}
          </div>

          <div className="ws-card ws-shots">
            <h3>Screenshots <span className="muted small">optional, up to {MAX_SHOTS}</span></h3>
            <p className="ws-hint">Two pictures of the same spot can be paired into a before and after slider: choose both, then pair them below, or name them like <span className="mono">road-before.png</span> and <span className="mono">road-after.png</span>.</p>
            {!folder ? <p className="ws-help">Choose a folder to see its PNG and JPEG pictures here.</p>
              : images.length === 0 ? <p className="ws-help">No PNG or JPEG pictures in this folder. Add some (2 MiB each at most), commit them, and choose the folder again.</p>
              : (
                <>
                  <p className="ws-help">Click the pictures players should see, in the order you want them. {shots.length} of {MAX_SHOTS} chosen. A reviewer approves them before anyone sees them, and the server reads them from your repository, so they have to be committed and pushed.</p>
                  {shots.length > 1 && (
                    <ol className="ws-order" aria-label="Order of the screenshots">
                      {shots.map((p, n) => (
                        <li key={p}><span className="mono small">{n + 1}. {p.split("/").pop()}</span>
                          <button type="button" className="icon-btn" aria-label={`Move ${p} earlier`} disabled={n === 0} onClick={() => move(p, -1)}>↑</button>
                          <button type="button" className="icon-btn" aria-label={`Move ${p} later`} disabled={n === shots.length - 1} onClick={() => move(p, 1)}>↓</button></li>
                      ))}
                    </ol>
                  )}
                  {paired.length > 0 && <ul className="mv-list small" aria-label="Before and after pairs">{paired.map(([b, a]) => <li key={b}>Before: {short(b)}, after: {short(a)} <button type="button" className="btn btn-s btn-ghost" aria-label={`Unpair ${b} and ${a}`} onClick={(e) => { const box = e.currentTarget.closest(".ws-shots"); setPairs((p) => p.filter((x) => x[0] !== b)); requestAnimationFrame(() => box?.querySelector("select")?.focus()); }}>Unpair</button></li>)}</ul>}
                  {unpicked.length > 1 && paired.length < 2 && (
                    <div className="ws-pairs">
                      <label className="field">Before<select className="input" value={pickBefore} onChange={(e) => setPickBefore(e.target.value)}><option value="">Choose</option>{unpicked.map((p) => <option key={p} value={p}>{short(p)}</option>)}</select></label>
                      <label className="field">After<select className="input" value={pickAfter} onChange={(e) => setPickAfter(e.target.value)}><option value="">Choose</option>{unpicked.filter((p) => p !== pickBefore).map((p) => <option key={p} value={p}>{short(p)}</option>)}</select></label>
                      <button type="button" className="btn btn-s" disabled={!unpicked.includes(pickBefore) || !unpicked.includes(pickAfter) || pickBefore === pickAfter} onClick={(e) => { const box = e.currentTarget.closest(".ws-shots"); setPairs([...paired, [pickBefore, pickAfter]]); setPickBefore(""); setPickAfter(""); requestAnimationFrame(() => [...(box?.querySelectorAll<HTMLElement>('[aria-label^="Unpair"]') ?? [])].at(-1)?.focus()); }}>Make pair</button>
                    </div>
                  )}
                  {moreImages > 0 && <p className="ws-hint">{moreImages} more {moreImages === 1 ? "picture is" : "pictures are"} not shown. Put your screenshots in a folder called screenshots and they are listed first.</p>}
                  <div className="ws-tiles">
                    {images.map((f) => <ShotTile key={f.path} file={f} order={shots.indexOf(f.path) + 1} full={shots.length >= MAX_SHOTS} src={thumbs[f.path]} ask={ask} onToggle={() => toggle(f.path)} />)}
                  </div>
                  <div className="toolbar">
                    {shots.length === 0 && serverShots.length > 0 && <button type="button" className="btn btn-s" onClick={fromServer}>Start from the ones on the server</button>}
                    {shots.length > 0 && serverSet.length > 0 && lacking > 0 && <span className="ws-hint">{lacking} on the server {lacking === 1 ? "is" : "are"} not in this folder and would leave the page.</span>}
                    <button type="button" className="btn" disabled={shots.length === 0 || used.length === 0} onClick={() => void sendShots()}>Send screenshots now</button>
                    {onServer?.decision && <p className="note note-warn" role="status">Your screenshots were {onServer.decision.action === "rejected" ? "not accepted" : "removed"}{onServer.decision.message ? `: ${onServer.decision.message}` : "."}</p>}
                    <span className="ws-hint">{used.length === 0 ? "They are sent together with your first version." : onServer && onServer.items.length > 0 ? `On the server: ${onServer.items.length} (${onServer.items.some((i) => i.status === "in_review") ? "waiting for review" : "published"}). Sending replaces them.` : "Without a new version. They are also sent when you publish one."}</span>
                  </div>
                </>
              )}
          </div>
          {nav(null, { label: "Continue", to: 1, ok: !!folder })}
        </>
      )}

      {step === 1 && (
        <>
          <div className="ws-split">
            <div className="ws-card ws-details">
              <h3><i>2</i> Describe your mod</h3>
              <p className="ws-help">Everything is in English, like every mod in Discover. Your mod page takes shape on the right.</p>
              <Tabs<Section> id="ws-sec" label="Sections" value={shown} onChange={setSection} panel={(p) => `ws-sec-${p}`}
                tabs={sections.map(([id, label]) => [id, <>{label}{id === "deps" && depCount > 0 && <span className="muted"> ({depCount})</span>}{broken.has(id) && <span className="ws-err"> (fix)</span>}</>] as const)} />
              <div id="ws-sec-basics" role="tabpanel" aria-labelledby="ws-sec-tab-basics" className="ws-panel" hidden={shown !== "basics"}>
              <div className="form-grid">
                {field("title", "Title", "The name players search for.", 60)}
                {field("rev", "Version", "Like 1.0.0. Raise it for every update.")}
                {field("ident", "Identifier (author/slug)", "The permanent address of this project. It is fixed; create another project for another mod.", undefined, true)}
                <div className="ws-fld"><label className="field">Type<select value={String(v.json?.class ?? "")} disabled={!v.json} aria-invalid={!!err("class")} aria-describedby="ws-class" onChange={(e) => setJson("class", e.target.value)}>
                  {!v.json?.class && <option value="">Choose a type</option>}
                  <option value="asset">Asset</option><option value="plugin">Plugin</option><option value="hook">Hook</option><option value="bundle">Bundle</option></select></label><span id="ws-class" className={err("class") ? "ws-hint ws-err" : "ws-hint"}>{err("class") ?? "Asset: files only. Plugin: a program the game loads. Hook: a mod loader. Bundle: a list of other mods."}</span></div>
                {field("blurb", "Short description", "One or two sentences. It must name the author, like “By Marlow. Adds tide lines to the coast.” Players see a new title or line only with a new version.", 160)}
                <div className="ws-fld"><label className="field">Author<input className="input" value={credits[0]?.who ?? ""} disabled={!v.json} aria-invalid={!!err("credits")} onChange={(e) => setAuthor(e.target.value)} /></label><span className={err("credits") ? "ws-hint ws-err" : "ws-hint"}>{err("credits") ?? "Who made it. Shown as the credit; add more people under Settings and credits."}</span></div>
                <div className="ws-fld"><label className="field">Licence<input className="input" list="ws-licences" value={String(v.json?.licence ?? "")} disabled={!v.json} aria-invalid={!!err("licence")} onChange={(e) => setJson("licence", e.target.value)} /></label>
                  <datalist id="ws-licences"><option value="MIT" /><option value="Apache-2.0" /><option value="GPL-3.0-only" /><option value="CC-BY-4.0" /><option value="CC-BY-NC-4.0" /><option value="CC0-1.0" /></datalist>
                  <span className={err("licence") ? "ws-hint ws-err" : "ws-hint"}>{err("licence") ?? "What others may do with your files. Pick one or type its SPDX name."}</span></div>
                <ListField label="Topics" hint="Optional tags for search, like lighting, weather. Lowercase, up to 12." error={err("topics")} value={topics} placeholder="lighting, weather" norm={(x) => x.toLowerCase().replace(/\s+/g, "-")}
                  onChange={(t) => setJson("topics", t)} />
              </div>
              </div>
              <div id="ws-sec-page" role="tabpanel" aria-labelledby="ws-sec-tab-page" className="ws-panel" hidden={shown !== "page"}>
              <PageEditor label="About this mod" value={description} onChange={setDescription} />
              <span className="muted small">{count(description.length)} of {count(20000)} characters</span>
              <span className="ws-hint">The long text on your mod page. Markdown works: **bold**, # headings, - lists and https links. It is sent when you publish.</span>
              {!description.trim() && <p><button type="button" className="btn btn-s btn-ghost" onClick={() => setDescription(TEMPLATE)}>Start from a template</button></p>}
              <VideoLink add={(url) => setDescription(`${description.trim()}\n\n${url}\n`.trimStart())} />
              </div>
              <div id="ws-sec-compat" role="tabpanel" aria-labelledby="ws-sec-tab-compat" className="ws-panel" hidden={shown !== "compat"}>
              <div className="form-grid">
                <ListField label="Game versions" hint="The game build(s) it works with, separated by commas." error={err("target")} value={builds} placeholder="1.0.0.0"
                  onChange={(b) => setJson("target", { ...((v.json?.target as object | undefined) ?? { game: "horizon" }), builds: b })} />
                <fieldset className="ws-fld ws-ports" disabled={!v.json}>
                  <legend>Works with these game ports</legend>
                  <div className="ws-chips">
                    {[...portNames, ...chosenPorts.filter((c) => !portNames.some((p) => p.id === c)).map((c) => ({ id: c, label: c }))].map((n) => (
                      <label key={n.id} className="ws-chip"><input type="checkbox" checked={chosenPorts.includes(n.id)} onChange={(e) => setPorts(e.target.checked ? [...chosenPorts, n.id] : chosenPorts.filter((x) => x !== n.id))} /> {n.label}</label>
                    ))}
                  </div>
                  <span className={err("requires.ports") ? "ws-hint ws-err" : "ws-hint"}>{err("requires.ports") ?? "Tick the ports you tested it on. Leave all unticked if it works with every port. A player on another port gets a warning, not a block."}</span>
                </fieldset>
              </div>
              <ListField label="Does not work with" suggest={findMods} hint="Optional. Mods that break together with yours, as author/name, separated by commas. Players are warned." error={err("clashes")} value={listOf(v.json?.clashes, isText)} placeholder="author/name"
                onChange={(c) => setJson("clashes", c.length ? c : undefined)} />
              </div>
              <div id="ws-sec-deps" role="tabpanel" aria-labelledby="ws-sec-tab-deps" className="ws-panel" hidden={shown !== "deps"}>
              <h4>From HorizonMods</h4>
              <ListField label="Needs these mods" suggest={findMods} hint="Optional. Write author/name, or author/name@^1.2.0 for certain versions, separated by commas. They are downloaded and switched on with yours." error={err("needs")} value={needs} placeholder="author/name"
                onChange={(n) => setJson("needs", n.length ? n.map((x) => { const [id = "", r] = x.split("@"); return { ident: id.trim(), range: r?.trim() || "*" }; }) : undefined)} />
              <h4>From elsewhere</h4>
              {v.json && <ExternalFields json={v.json} err={err} onChange={writeJson} />}
              </div>
              {folder && v.json && hasCode(v.json) && (
              <div id="ws-sec-code" role="tabpanel" aria-labelledby="ws-sec-tab-code" className="ws-panel" hidden={shown !== "code"}>
                <CodeFields json={v.json} files={files.filter((f) => !out.has(f))} folder={folder} repo={repo} err={err} place={(f) => rulesFromLayout([f], new Set())} onChange={(j) => { setText(JSON.stringify(j, null, 2)); setBuilt(null); }} />
              </div>
              )}
              <div id="ws-sec-more" role="tabpanel" aria-labelledby="ws-sec-tab-more" className="ws-panel" hidden={shown !== "more"}>
              {v.json && <MoreFields json={v.json} locked={noSource} err={err} onChange={writeJson} />}
              <details className="ws-adv">
                <summary>Advanced: edit pack.json by hand</summary>
                <label className="field">pack.json<textarea className="input mono" rows={12} spellCheck={false} value={text} onChange={(e) => { setText(e.target.value); setBuilt(null); }} /></label>
              </details>
              </div>
              {restored !== null && <p className="ws-hint">Your earlier edits for this folder were restored. <button type="button" className="btn btn-s btn-ghost" onClick={() => { setText(restored); setRestored(null); setBuilt(null); }}>Start from the folder again</button></p>}
              <div aria-live="polite">
                {empty && (
                  <div className="note note-warn">
                    <strong>This pack would install nothing.</strong> pack.json does not say where its files go in the game.{" "}
                    <button type="button" className="btn btn-s" onClick={() => setJson("place", rulesFromLayout(files, out, shots))}>Install the files as they lie in the folder</button>
                    <p className="small">They go into the game&apos;s <span className="mono">horizon</span> folder. You can change the places under Settings and credits, Advanced. If the mod only lists other mods, choose the type Bundle.</p>
                  </div>
                )}
                {!empty && nowhere.length > 0 && <div className="note note-warn"><strong>pack.json installs files that are not in the pack</strong><span><span className="mono">{nowhere.join(", ")}</span>. Add them to the folder, tick them in step 1, or change the places under Settings and credits, Advanced.</span></div>}
                {v.json && !empty && loose.length > 0 && (
                  <div className="note"><strong>{loose.length === 1 ? "This file is" : "These files are"} in the pack but will not be installed</strong><span className="mono">{loose.slice(0, 5).join(", ")}{loose.length > 5 ? ` and ${loose.length - 5} more` : ""}</span>
                    <button type="button" className="btn btn-s" onClick={() => setJson("place", [...rules, ...rulesFromLayout(loose, new Set())])}>Install {loose.length === 1 ? "it" : "them"} too</button></div>
                )}
                {empty || nowhere.length > 0 ? null : v.issues.length === 0 ? (noSource ? <p className="status-warn small">pack.json says nothing about the code yet (see the Code section). The server can refuse this version.</p> : <p className="status-ok">pack.json is complete.</p>) : other.length === 0 ? <p className="status-warn small">Fix the marked fields to continue: {sections.filter(([id]) => broken.has(id)).map(([, label]) => label).join(", ")}.</p> : (
                  <ul className="issues">{other.map((i) => <li key={`${i.path}${i.message}`} className="status-warn"><span className="mono">{i.path || "manifest"}</span> {i.message}</li>)}</ul>
                )}
              </div>
            </div>
            <aside className="ws-preview"><ModPreview json={v.json} description={description} sources={sources} adult={adult} ident={ident} /></aside>
          </div>
          {nav(0, { label: "Continue", to: 2, ok: !stop })}
        </>
      )}

      {step === 2 && (
        <div className="ws-split">
          <div className="ws-col">
          <div className="ws-card">
            <h3><i>3</i> Build the pack</h3>
            <ul className="ws-check small">
              <li className="status-ok">Manifest is valid.</li>
              {noSource && <li className="status-warn">pack.json says nothing about the code yet. The server can refuse this version; see step 2.</li>}
              {loose.length > 0 && <li className="status-warn">In the pack but not installed: <span className="mono">{loose.slice(0, 3).join(", ")}{loose.length > 3 ? ` and ${loose.length - 3} more` : ""}</span>.</li>}
              {v.notes.map((n) => <li key={n} className="muted">Reviewers will look at this: {n}.</li>)}
              <li className={matches ? "status-ok" : "status-warn"}>{matches ? `Repository ${repo?.name}, one of those you verified.` : repo ? `Repository ${repo.name} is not one you verified. Put the pack in a verified one to publish it.` : "No repository found for this folder."}</li>
              <li className="muted">{shots.length === 0 ? "No screenshots chosen." : `${shots.length} screenshot${shots.length === 1 ? "" : "s"} will be sent for review.`}</li>
              {onServer && onServer.items.length > 0 && <li className="muted">On the server now: {onServer.items.length} ({onServer.items.some((i) => i.status === "in_review") ? "waiting for review" : "approved"}). Sending new ones replaces them.</li>}
            </ul>
            <div className="toolbar">
              <button type="button" className="btn btn-primary" disabled={!folder || stop} onClick={() => void build()}>Build pack</button>
              {built && <span className="status-ok small">Built · {formatBytes(built.size)} · {built.fileCount} files</span>}
            </div>
            {appeared.length > 0 && <div className="note note-warn" role="alert"><strong>New files in the folder, so nothing was built</strong> {appeared.slice(0, 8).join(", ")}{appeared.length > 8 ? ` and ${appeared.length - 8} more` : ""}. Untick in step 1 what players should not get, then press Build pack again.</div>}
            {built && <p className="mono muted small ws-path">{built.path}</p>}
            {built && <div className="ws-row"><button type="button" className="btn btn-s" onClick={() => void act(async () => { const m = await backend.library.installFromFile(built.path); await backend.library.pinVersion(m.ident, String(v.json?.rev)); await refresh(); return m; }, "Added to your Garage and pinned to this version. Turn it on there, then launch the game.")}>Try it in my game</button><span className="ws-hint">Installs this pack on your PC only, before anyone else sees it. To test privately with others, send them the pack file: they use Install from file in the Garage.</span></div>}
          </div>

          {built && (
            <div className="ws-card ws-publish">
              <h3>Publish</h3>
              <p className="ws-help">Titles, descriptions and changelogs must be in English. The pack is checked and reviewed before it appears in Discover.</p>
              <div className="form-grid">
                <div className="ws-fld"><label className="field">Channel<select value={channel} onChange={(e) => setChannel(e.target.value as ReleaseChannel)}><option value="release" disabled={testVersion}>Release</option><option value="beta">Beta</option><option value="alpha">Alpha</option></select></label><span className="ws-hint">{testVersion ? `${String(v.json?.rev)} is a test version, so it goes to Beta or Alpha. For everyone, use a version without "-".` : "Release is for everyone. Beta and Alpha are test versions: players pick them under Versions on the mod page."}</span></div>
                <div className="ws-fld"><label className="field">Changelog<textarea className="input" rows={3} value={changelog} onChange={(e) => setChangelog(e.target.value)} /></label><span className={tooLong ? "ws-hint text-warn" : "ws-hint"}>What is new in this version, in English; Markdown works. {[...changelog].length}/{CHANGELOG_MAX}{tooLong ? ". Shorten it to publish." : ""}</span>
                  {folder && <button type="button" className="btn btn-s btn-ghost" onClick={() => void act(() => backend.workshop.recentCommits(folder)).then((c) => c && c.length > 0 && setChangelog((cur) => [cur.trim(), ...c.slice(0, 8).map((l) => `- ${l}`)].filter(Boolean).join("\n")))}>Add recent commits</button>}</div>
              </div>
              {taken && <p className="ws-hint" role="status">{used.includes(rev) ? <>Version {rev} is already sent. Its progress is in the line above. </> : <>{rev} is lower than a version you already sent. </>}To send another, raise the number in step 2.</p>}
              {!taken && !changelog.trim() && <p className="ws-hint">Write a changelog to enable publishing.</p>}
              {FOLDER_UPLOAD && caps.packUpload && <div><button type="button" className="btn btn-primary" disabled={!changelog.trim() || tooLong} onClick={() => void send(() => backend.workshop.publish({ projectId, packPath: built.path, channel, changelog }), "Upload started")}>Publish version</button></div>}
              {caps.repoPacks && (
                <div className="ws-repo">
                  <h4>Publish from your repository</h4>
                  {built.repoPath ? (
                    <p className="ws-help">The pack is saved in your repository as <span className="mono">{built.repoPath}</span>. Commit and push it{shots.length > 0 ? ` and your ${shots.length === 1 ? "screenshot" : "screenshots"}` : ""}{repo?.kind === "radicle" ? ", run rad sync" : ""}, wait a few minutes so the forge or the Radicle seeds catch up, then publish.</p>
                  ) : (
                    <p className="ws-help">Copy <span className="mono">{built.path.split(/[\\/]/).pop()}</span> into your repository (any folder, like <span className="mono">packs/</span>), commit and push it{repo?.kind === "radicle" ? ", run rad sync," : ""} and enter its path below.</p>
                  )}
                  <p className="ws-hint">The repository must be public and one you verified. It only has to hold the pack, not your source code. Do not rewrite or delete the file later: players download it from there. <button type="button" className="btn btn-s btn-ghost" onClick={() => void backend.system.openUrl("https://horizonmods.horizon-gateway.workers.dev/docs#publish")}>Read the full guide</button></p>
                  <div className="toolbar">
                    <label className="grow"><span className="sr-only">Path of the pack in your repository</span>
                      <input className="input mono" placeholder={"packs/" + built.path.split(/[\\/]/).pop()} value={repoPath} onChange={(e) => setRepoPath(e.target.value)} /></label>
                    <button type="button" className="btn btn-primary" disabled={!changelog.trim() || tooLong || !repoPath.trim() || taken || !repo}
                      onClick={() => void (async () => {
                        if (!notPushed && folder && (await backend.workshop.packPushed(folder, commit || null, repoPath.trim(), built.path).catch(() => null)) === false) { setNotPushed(true); return; }
                        setNotPushed(false);
                        await send(() => backend.workshop.publishFromRepo({ projectId, packPath: repoPath.trim(), channel, changelog, repo: from, ...(commit ? { commit } : {}) }), "Sent for review");
                      })()}>{notPushed ? "Publish it anyway" : "Publish from repository"}</button>
                  </div>
                  {notPushed && <div className="note note-warn" role="alert"><strong>The pack in your repository is not the one you just built.</strong><span>Commit and push it, then publish. If you pushed it from somewhere else, you can publish anyway.</span><button type="button" className="btn btn-s" onClick={() => setNotPushed(false)}>Check again</button></div>}
                  {commits.length > 0 && (
                    <label className="field">Commit to publish from
                      <select className="input" value={commit} onChange={(e) => setCommit(e.target.value)}>
                        <option value="">The latest commit</option>
                        {commits.map((c) => <option key={c.sha} value={c.sha}>{c.subject || "(no message)"} · {c.sha.slice(0, 8)}</option>)}
                      </select>
                      <span className="ws-hint">Only pushed commits are listed. Reviewers and players get the pack exactly as it is in that commit.</span>
                    </label>
                  )}
                </div>
              )}
            </div>
          )}
          {nav(1, null)}
          </div>
          <aside className="ws-preview"><ModPreview json={v.json} description={description} sources={sources} adult={adult} ident={ident} /></aside>
        </div>
      )}
    </section>
  );
}

function NewProject({ owner, first, onDone }: { owner: string; first: boolean; onDone(ident: string): void }) {
  const backend = useBackend();
  const { act, refresh } = { act: useApp((s) => s.act), refresh: useApp((s) => s.refresh) };
  const [title, setTitle] = useState("");
  const [ident, setIdent] = useState("");
  const [touched, setTouched] = useState(false);
  const [adult, setAdult] = useState(false);
  const adultAccount = useAdultAccount();
  const shown = touched ? ident : title.trim() ? `${owner}/${slug(title)}` : "";
  const ok = IDENT.test(shown) && title.trim().length > 0;
  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    void act(() => backend.workshop.createProject(title, shown, adult), "Project created").then((p) => {
      if (p) { setTitle(""); setIdent(""); setTouched(false); setAdult(false); onDone(p.id); }
      return refresh();
    });
  };
  return (
    <form className={first ? "ws-new ws-new-first" : "ws-new"} onSubmit={submit}>
      <label className="field">Project name<input className="input" placeholder="Gulf Coast Dusk" value={title} onChange={(e) => setTitle(e.target.value)} /></label>
      <div className="ws-fld">
        <label className="field">Identifier (author/slug)<input className="input mono" placeholder={`${owner}/gulf-coast-dusk`} value={shown} onChange={(e) => { setTouched(true); setIdent(e.target.value.toLowerCase()); }} /></label>
        <span className={shown && !ok ? "ws-hint status-warn" : "ws-hint"}>{shown && !ok ? "Use lowercase letters, digits and hyphens: author/name." : "The permanent address of your mod. Filled in from the name."}</span>
      </div>
      <div className="ws-fld">
        <label className="check"><input type="checkbox" checked={adult} disabled={!adultAccount} onChange={(e) => setAdult(e.target.checked)} /> This mod is for adults (18+){!adultAccount && <span className="muted small"> · only for accounts aged 18 or older (set your month of birth in Settings)</span>}</label>
        <span className="ws-hint">Mark it if it has nudity, sexual content or strong violence. Only players aged 18 and over can see and install it. Reviewers can add or remove the mark.</span>
      </div>
      <div><button type="submit" className="btn btn-primary" disabled={!ok}>Create project</button></div>
    </form>
  );
}

/** Proof that the linked repository is yours. Reviewers see the result next to the application. */
/** `choose`: an approved creator names the repository to prove (an application that is still waiting is proven for the link it was sent with). */
function Ownership({ status, onChange, choose = false }: { status: CreatorStatus; onChange(s: CreatorStatus): void; choose?: boolean }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [rid, setRid] = useState("");
  const [pass, setPass] = useState("");
  const [link, setLink] = useState("");
  const proof = status.request?.verified;
  const repos = status.repos ?? [];
  // once another repository is on the list, the fields are empty for the next one
  const had = useRef(repos.length);
  useEffect(() => { if (repos.length > had.current) { setLink(""); setRid(""); } had.current = repos.length; }, [repos.length]);
  // The forge sign-in finishes in the browser: look again when this window gets the focus back.
  useEffect(() => {
    if (!choose) return;
    const look = () => void backend.workshop.creatorStatus().then(onChange, () => undefined);
    window.addEventListener("focus", look);
    return () => window.removeEventListener("focus", look);
  }, [choose, backend, onChange]);
  const how = (p: OwnershipProof) => (p.kind === "radicle" ? "Radicle" : `${KIND_LABEL[p.kind]}, signed in as ${p.as}`);
  if (!choose && proof) return <p className="ws-note ws-ok">Verified: you own <span className="mono">{proof.ref}</span> ({how(proof)}).</p>;
  // An approved creator types the address; a waiting application is proven for the link it was sent with.
  const target = forgeOf(choose ? link : status.request?.link ?? "");
  const form = (
    <>
      <p className="ws-hint">{choose ? "Players download your packs from this repository, so the server needs proof that it is yours. You can verify several repositories; they are kept for all your mods." : "Reviewers see this next to your application. It stops anyone from applying with somebody else's work."}</p>
      {choose && <label className="field">Repository to verify<input className="input" type="url" placeholder="https://github.com/you/your-mods" value={link} onChange={(e) => setLink(e.target.value)} /></label>}
      {(choose || target) && (
        <div>
          <button type="button" className="btn" disabled={!target}
            onClick={() => target && void act(() => backend.workshop.verifyForge(target, choose ? repoLink(link) : undefined), `${KIND_LABEL[target]} sign-in opened in your browser`).then((s) => s && onChange(s))}>
            {target ? `Verify with ${KIND_LABEL[target]}` : "Verify repository"}
          </button>
          <span className="ws-hint"> {target ? `${NEEDS[target]} Finish in your browser; this page updates by itself.` : "Enter a GitHub, GitLab or Codeberg address. For Radicle, use the form below."}</span>
        </div>
      )}
      <form className="ws-new" onSubmit={(e) => { e.preventDefault(); void act(() => backend.workshop.verifyRadicle(rid, pass), "Radicle repository verified").then((s) => { setPass(""); if (s) onChange(s); }); }}>
        <label className="field">Radicle repository id<input className="input mono" placeholder="rad:z3gqcJUoA1n9HaHKufZs5FCSGazv5" value={rid} onChange={(e) => setRid(e.target.value)} /></label>
        <label className="field">Key passphrase (only if your Radicle key has one)<input className="input" type="password" autoComplete="off" value={pass} onChange={(e) => setPass(e.target.value)} /></label>
        <span className="ws-hint">Your key signs a short code on this computer. The key and the passphrase never leave it.</span>
        <div><button type="submit" className="btn" disabled={!/^rad:[1-9A-HJ-NP-Za-km-z]{20,64}$/.test(rid.trim())}>Sign and verify</button></div>
      </form>
    </>
  );
  if (choose && repos.length > 0) {
    return (
      <div className="ws-verify">
        <ul className="ws-repos">
          {repos.map((r) => (
            <li key={`${r.kind}:${r.ref}`} className="ws-note ws-ok">Verified: you own <span className="mono">{r.ref}</span> ({how(r)}).
              <button type="button" className="btn btn-s btn-ghost" aria-label={`Remove ${r.ref}`} onClick={() => void act(() => backend.workshop.removeRepo(repoArg(r.kind, r.ref)), "Repository removed").then((s) => s && onChange(s))}>Remove</button></li>
          ))}
        </ul>
        <details className="ws-more"><summary>Add another repository</summary>{form}</details>
      </div>
    );
  }
  return (
    <div className="ws-verify">
      {!choose && <h3>Prove the repository is yours</h3>}
      {form}
    </div>
  );
}

/** Shown instead of the Workshop while the server still lists the account as a plain user. */
function CreatorApply({ status, onChange }: { status: CreatorStatus; onChange(s: CreatorStatus): void }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [about, setAbout] = useState("");
  const [link, setLink] = useState("");
  const req = status.request;
  // While the application waits, the server changes underneath us: a forge sign-in finishes in the browser, a reviewer decides.
  // Re-read it every few seconds and when the window regains focus, so nobody has to press a button to see it.
  const latest = useRef({ status, onChange });
  latest.current = { status, onChange };
  const waiting = req?.status === "pending";
  useEffect(() => {
    if (!waiting) return;
    const tick = () => {
      if (document.hidden) return;
      backend.workshop.creatorStatus().then((s) => { if (JSON.stringify(s) !== JSON.stringify(latest.current.status)) latest.current.onChange(s); }, () => {});
    };
    const timer = setInterval(tick, 3000);
    window.addEventListener("focus", tick);
    return () => { clearInterval(timer); window.removeEventListener("focus", tick); };
  }, [waiting, backend]);
  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    void act(() => backend.workshop.applyCreator(about, link), "Application sent").then((s) => s && onChange(s));
  };
  const recheck = () => void act(() => backend.workshop.creatorStatus()).then((s) => s && onChange(s));
  return (
    <section className="ws-first" aria-label="Creator application">
      <Cover ident="horizonmods/workshop" size="panel" />
      <div className="ws-first-body">
      <h2>Become a creator</h2>
      <p>Every mod in Discover has a person behind it. Tell us what you make and a reviewer answers here, in the app.</p>
      <p className="ws-flow"><b>1</b> Apply <i aria-hidden="true">›</i> <b>2</b> A reviewer decides <i aria-hidden="true">›</i> <b>3</b> Publish</p>
      {req?.status === "pending" ? (
        <>
          <p className="ws-note">Your application is waiting for a reviewer.</p>
          <Ownership status={status} onChange={onChange} />
          <div><button type="button" className="btn" onClick={recheck}>Check again</button></div>
        </>
      ) : (
        <form className="ws-new" onSubmit={submit}>
          {req?.status === "rejected" && <p className="ws-note">Your last application was not accepted{req.message ? `: ${req.message}` : "."} You can apply again.</p>}
          <label className="field">Link to your work<input className="input" type="url" required placeholder="https://github.com/you/your-mods" value={link} onChange={(e) => setLink(e.target.value)} /></label>
          <span className="ws-hint">A repository, a video or a page where we can see what you have made. Reviewers open it.</span>
          <label className="field">What do you make? (in English)<textarea className="input" rows={4} maxLength={1000} placeholder="Lighting and weather mods for the Gulf Coast. Two finished packs for ViceMods." value={about} onChange={(e) => setAbout(e.target.value)} /></label>
          <div><button type="submit" className="btn btn-primary" disabled={!/^https?:\/\/[^\s/]+\.[^\s/]+/i.test(link.trim()) || about.trim().length < 20}>Send application</button><span className="ws-hint"> A link and at least 20 characters.</span></div>
        </form>
      )}
      </div>
    </section>
  );
}

/** Fades its box in again when another project is put into it. */
function SwitchFade({ id }: { id: string }) {
  const here = useRef<HTMLSpanElement>(null);
  const shown = useRef(id);
  useLayoutEffect(() => {
    if (shown.current !== id && moves()) here.current?.parentElement?.animate?.([{ opacity: 0.2, transform: "translateY(6px)" }, { opacity: 1, transform: "none" }], { duration: 220, easing: "ease-out" });
    shown.current = id;
  }, [id]);
  return <span ref={here} hidden />;
}

export function Workshop() {
  const backend = useBackend();
  const adultAccount = useAdultAccount();
  const { account, projects } = { account: useApp((s) => s.account), projects: useApp((s) => s.projects) };
  const refresh = useApp((s) => s.refresh);
  const [creator, setCreator] = useState<CreatorStatus | null>(null);
  const [sel, setSel] = useState<string | null>(null);
  const [part, setPart] = useState<Part>("version");
  const [stage, setStage] = useState<{ id: string; folder: boolean; built: boolean } | null>(null);
  /** The tab the creator was on before the tutorial moved it. */
  const before = useRef<Part | null>(null);
  const [adding, setAdding] = useState(false);
  const [marking, setMarking] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [whyDelete, setWhyDelete] = useState("");
  const toast = useApp((s) => s.toast);
  const [withdrawing, setWithdrawing] = useState<string | null>(null);
  const [deletingRev, setDeletingRev] = useState<string | null>(null);
  const [why, setWhy] = useState("");
  const [hiding, setHiding] = useState(false);
  const act = useApp((s) => s.act);
  const [tour, setTour] = useState(false);
  const member = account.kind !== "guest";
  // a notice clicked while already here must fetch again
  const arrived = useLocation().key;
  // a notice about one mod opens that mod
  const [query] = useSearchParams();
  const wanted = query.get("mod");
  const wantedId = projects.find((p) => p.ident === wanted)?.id;
  const wantedPart = query.get("tab") === "versions" ? "versions" : "version";
  const [toShots, setToShots] = useState(false);
  const shotsShown = useCallback(() => setToShots(false), []);
  useEffect(() => { if (wantedId) { setSel(wantedId); setPart(wantedPart); } }, [wantedId, wantedPart, arrived]);
  // Opening the Workshop always shows what the server says now: a reviewer may have decided, or a version been withdrawn,
  // since the app started. Offline, the projects already shown stay.
  const store = useAppStore();
  useEffect(() => {
    if (member) void backend.workshop.projects().then((projects) => store.setState({ projects }), () => undefined).finally(() => setListed(true));
  }, [member, backend, store, arrived]);
  /** Whether the server has said what was published: the repository box must not open and then shut under someone's hands. */
  const [asked, setListed] = useState(false);
  const [again, setAgain] = useState(0);
  const [allFor, setAllFor] = useState<string | null>(null); // the project whose older versions are shown too
  useEffect(() => {
    if (member) backend.workshop.creatorStatus().then((c) => { setCreator(c); setCreatorFailed(false); }, () => { setCreator(null); setCreatorFailed(true); });
  }, [member, backend, again]);
  const [creatorFailed, setCreatorFailed] = useState(false);
  const guided = member && creator !== null && creator.role !== "user"; // the tutorial describes the builder, which plain users do not see
  useEffect(() => {
    if (!guided) return;
    const open = () => setTour(true);
    window.addEventListener(WORKSHOP_TOUR_EVENT, open);
    const t = globalThis.localStorage?.getItem(WORKSHOP_TOUR_KEY) ? undefined : setTimeout(open, 600);
    return () => { clearTimeout(t); window.removeEventListener(WORKSHOP_TOUR_EVENT, open); };
  }, [guided]);
  if (account.kind === "guest") return <SignInPanel reason="Publishing needs an account so your mods carry your name. Everything else in HorizonMods works without one." />;
  /** Someone whose creator role was taken away while their mods are out: they can withdraw and delete those, nothing else. */
  const former = creator?.role === "user" && projects.some((p) => p.versions.length > 0);
  const listed = former ? projects.filter((p) => p.versions.length > 0) : projects;
  const project = listed.find((p) => p.id === sel) ?? listed[0];
  // a project never published has nothing under the last two
  const shownPart: Part = (part === "talk" || part === "team" || part === "tokens" || part === "stats") && !project?.versions.length ? "version" : part;
  const owner = account.handle.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "") || "me";
  const lastStatus = (p: WorkshopProject) => p.versions[0]?.status;

  return (
    <div className="ws">
      <header className="ws-head">
        <div>
          <h1>Workshop</h1>
          <p>{former ? "You can still withdraw and delete the mods you published. Publishing and changing them is for approved creators." : creator?.role === "user" ? "Apply to publish your mods. Once a reviewer approves you, you can build packs from your files and share them with the community. You need a public repository on GitHub, GitLab, Codeberg or Radicle, because players download the packs from there." : "Share your mods with the community. Create a project, build a pack from your files and publish it."}</p>
        </div>
        <div className="row-end">
          {guided && <button type="button" className="btn btn-ghost" onClick={() => window.dispatchEvent(new Event(WORKSHOP_TOUR_EVENT))}>Show the tutorial</button>}
        </div>
      </header>

      {creatorFailed && <div className="note note-warn" role="alert">Your creator account could not be loaded, so your repositories are not shown. <button type="button" className="btn btn-s" onClick={() => setAgain((n) => n + 1)}>Try again</button></div>}
      {creator?.role === "user" && <CreatorApply status={creator} onChange={(s) => { setCreator(s); if (s.role !== "user") void refresh(); }} />}
      {member && <Inbox />}
      {member && <SharedMods />}
      {creator?.role === "user" && !former ? null : projects.length === 0 ? (
        <section className="ws-first" aria-label="First project">
          <Cover ident="horizonmods/workshop" size="panel" />
          <div className="ws-first-body">
            <h2>Start your first project</h2>
            <p>A project is one mod. Name it here, then add versions as you improve it.</p>
            <NewProject owner={owner} first onDone={setSel} />
          </div>
        </section>
      ) : (
        <>
        {creator && asked && !former && (projects.some((p) => p.versions.some((v) => v.status === "published"))
          ? <details className="ws-card ws-own" aria-label="Repository"><summary>{creator.repos.length > 0 ? "Your verified repositories" : "Verify your repository"} <span className="muted small">{creator.repos.length > 0 ? "add or remove one" : "needed to publish from GitHub, GitLab, Codeberg or Radicle"}</span></summary><Ownership status={creator} onChange={setCreator} choose /></details>
          : creator.repos.length > 0
          ? <section className="ws-card ws-own" aria-label="Repository"><Ownership status={creator} onChange={setCreator} choose /></section>
          : <details className="ws-card ws-own" aria-label="Repository" open><summary>Verify your repository <span className="muted small">needed to publish from GitHub, GitLab, Codeberg or Radicle</span></summary><Ownership status={creator} onChange={setCreator} choose /></details>)}
        <div className="ws-layout">
          <aside className="ws-projects" aria-label="Projects">
            <div className="sec-head"><h2>{former ? "Your mods" : "Projects"}</h2>{!former && <button type="button" className="btn btn-s" onClick={() => setAdding((a) => !a)}>{adding ? "Cancel" : "+ New"}</button>}</div>
            {adding && !former && <div className="ws-card"><NewProject owner={owner} first={false} onDone={(id) => { setAdding(false); setSel(id); }} /></div>}
            <ul className="ws-plist">{listed.map((p) => {
              const st = lastStatus(p);
              return (
                <li key={p.id}>
                  <button type="button" className="ws-proj" aria-pressed={p.id === project?.id} onClick={() => setSel(p.id)}>
                    <Cover ident={p.ident} size="thumb" />
                    <span className="ws-proj-text"><strong>{p.title}</strong><span className="mono">{p.ident}</span><Badges mod={p} /></span>
                    {st && <span className={`status status-${TONE[st]}`} title={STATUS_LABEL[st]}><span aria-hidden="true">●</span><span className="sr-only">{STATUS_LABEL[st]}</span></span>}
                  </button>
                </li>
              );
            })}</ul>
          </aside>

          {project && (
            <div className="ws-main">
              <SwitchFade id={project.id} />
              <section aria-label="Versions" className="ws-card ws-versions">
                <div className="ws-proj-head"><Cover ident={project.ident} size="thumb" /><div><h2>{project.title}{project.adult && <span className="pill adult-pill">18+</span>}{project.hidden && <span className="pill">Hidden</span>}</h2><span className="mono muted small">{project.ident}</span></div>{project.versions.some((v) => v.status === "published") && <CopyButton className="btn btn-s btn-ghost" copy={async () => (await act(async () => { await navigator.clipboard.writeText(`${SITE}/mods/${project.ident}`); return true; }, "Link copied")) === true}>Copy link</CopyButton>}{!former && !project.adult && (adultAccount || project.versions.length > 0) && <button type="button" className="btn btn-s btn-ghost" onClick={() => setMarking(true)}>Mark as 18+</button>}{former ? null : project.hidden ? <button type="button" className="btn btn-s btn-ghost" onClick={() => void act(() => backend.workshop.setHidden(project.ident, false), "Mod is visible again").then(() => refresh())}>Show again</button> : project.versions.length > 0 && <button type="button" className="btn btn-s btn-ghost" onClick={() => setHiding(true)}>Hide</button>}</div>
                {project.deletion?.status === "requested" && (
                  <div className="note note-warn" role="note">
                    <strong>Waiting for a moderator to delete this mod</strong>
                    <span>You asked on {when(project.deletion.at)}. Until they decide it stays on the site, and you can still withdraw versions.</span>
                    <button type="button" className="btn btn-s" onClick={() => void act(() => backend.workshop.keepProject(project.ident).then(() => true), "Request taken back").then(() => refresh())}>Keep the mod</button>
                  </div>
                )}
                {project.deletion?.status === "rejected" && (
                  <div className="note note-bad" role="note">
                    <strong>Your request to delete this mod was turned down</strong>
                    {project.deletion.message && <span>{project.deletion.message}</span>}
                    <span className="muted">{when(project.deletion.at)}. You can ask again.</span>
                  </div>
                )}
                {deleting && <Confirm title={reviewed(project) ? `Ask to delete ${project.title}?` : `Delete ${project.title}?`} confirmLabel={reviewed(project) ? "Send request" : "Delete mod"} onConfirm={() => void act(() => backend.workshop.deleteProject(project.ident, whyDelete.trim())).then((waiting) => { if (waiting !== undefined) toast("ok", waiting ? "Sent to a moderator" : "Mod deleted"); refresh(); })} onClose={() => setDeleting(false)}>{project.versions.length === 0 ? <p>This project has not been sent to review, so it exists only on this computer. Deleting it is final here. Your files and your repository are not touched.</p> : reviewed(project) ? <>
                  <p>Players could get this mod, so a moderator checks the request. Until then it stays on the site. To stop the downloads now, withdraw its versions.</p>
                  <p>Once deleted, it is gone from the site and from search. Copies people already installed keep working. For 30 days the team can bring it back if you ask; after that it is erased for good.</p>
                  <label className="field">Why delete it? Optional, only the team reads this.<input className="input" value={whyDelete} maxLength={500} onChange={(e) => setWhyDelete(e.target.value)} /></label>
                </> : <p>It disappears from the site and from search, and nobody can download it. Copies people already installed keep working. For 30 days the team can bring it back if you ask, and its name stays yours. After that it is erased for good and cannot be recovered; then the name is free again.</p>}</Confirm>}
                {hiding && <Confirm title={`Hide ${project.title}?`} confirmLabel="Hide mod" danger={false} onConfirm={() => void act(() => backend.workshop.setHidden(project.ident, true), "Mod hidden").then(() => refresh())} onClose={() => setHiding(false)}><p>It disappears from the site, search and bundles, and nobody can download it or get updates. Copies people already installed keep working and are not removed. You can show it again whenever you like.</p></Confirm>}
                {marking && <Confirm title="Mark this mod as 18+?" confirmLabel="Mark as 18+" danger={false} onConfirm={() => void act(() => backend.workshop.markAdult(project.ident), "Marked as 18+").then(() => refresh())} onClose={() => setMarking(false)}><p>Only players aged 18 and over will see and install it. You cannot take the mark off yourself; reviewers can.</p></Confirm>}
                <dl className="ws-stats">
                  <div><dt>Downloads</dt><dd>{count(project.versions.reduce((n, v) => n + v.downloads, 0))}</dd></div>
                  <div><dt>Versions</dt><dd>{project.versions.length}</dd></div>
                  <div><dt>Live version</dt><dd className="mono">{(project.versions.find((v) => v.status === "published" && v.channel === "release") ?? project.versions.find((v) => v.status === "published"))?.rev ?? "none yet"}</dd></div>
                </dl>
                {!former && shownPart !== "versions" && (() => {
                  const v = project.versions[0];
                  if (!v) return <PublishLine label="Progress of your first version" stuck={draftAt({ folder: stage?.id === project.id && stage.folder, built: stage?.id === project.id && stage.built, verified: (creator?.repos.length ?? 0) > 0 })} />;
                  const stuck = v.status === "published" ? null : stuckAt(v);
                  return stuck && <><h3 className="ws-line-head">Version <span className="mono">{v.rev}</span></h3><PublishLine label={`Where ${v.rev} is`} stuck={stuck} /></>;
                })()}
                {!former && project.versions.length === 0 && <FirstSteps verified={(creator?.repos.length ?? 0) > 0} />}
                {!former && <Tabs<Part> id="ws" panel={(t) => `ws-panel-${t}`} label="What to work on" value={shownPart} onChange={setPart} tabs={[["version", "New version"], ["versions", project.versions.some((v) => v.pendingChangelog) ? "Versions (text waiting)" : project.versions[0]?.status === "changes_requested" ? "Versions (changes asked)" : project.versions[0]?.status === "rejected" ? "Versions (rejected)" : project.versions.length ? `Versions (${project.versions.length})` : "Versions"], ["text", project.pendingDescription ? "Page text (waiting)" : project.descriptionRejected ? "Page text (turned down)" : "Page text"], ...(project.versions.length > 0 ? [["talk", <>Comments <Badges key={project.id} mod={project} /></>], ["team", "Co-authors"], ["stats", "Statistics"], ["tokens", "Automation"]] as const : [])]} />}
                <div {...(former ? {} : { id: "ws-panel-versions", role: "tabpanel", "aria-labelledby": "ws-tab-versions", hidden: shownPart !== "versions" })}>
                {project.versions.length === 0 ? (
                  former ? null : <p className="muted small">No versions yet.</p>
                ) : (
                  <ul className="ws-timeline">{project.versions.slice(0, allFor === project.id ? undefined : FEW).map((v) => (
                    <li key={`${project.ident}@${v.rev}`}>
                      <div className="ws-ver"><strong className="mono">{v.rev}</strong><span className="pill">{v.channel}</span><span className={`status status-${TONE[v.status]}`}><span aria-hidden="true">●</span> {STATUS_LABEL[v.status]}</span>{v.revoked && <span className="status status-bad">Revoked</span>}</div>
                      <JustLive ident={project.ident} rev={v.rev} status={v.status} />
                      {v.status === "in_review" && v.checks && v.checks !== "none" && <p className={`small status status-${CHECKS_TONE[v.checks]}`}>{CHECKS_TEXT[v.checks]}</p>}
                      <span className="small muted">{[v.size > 0 ? formatBytes(v.size) : "", when(v.at), v.status === "published" ? `${count(v.downloads)} downloads` : ""].filter(Boolean).join(" · ")}</span>
                      {v.status !== "published" && v.status !== "rejected" && stuckAt(v) && <PublishLine bare label={`Progress of ${v.rev}`} stuck={stuckAt(v)!} />}
                      <p className="small muted">{hint(v, project.hidden)}</p>
                      {v.note && <p className="ws-note small">{v.note}</p>}
                      {!former && v.status === "published" && !v.revoked && <WorksOn ident={project.ident} version={v} onChange={() => refresh()} />}
                      {!former && v.status === "published" && !v.revoked && typeof v.changelog === "string" && <ChangelogEdit key={`${project.id}@${v.rev}`} ident={project.ident} version={v} />}
                      {(v.status === "published" || v.status === "in_review") && withdrawing !== v.rev && (
                        <div><button type="button" className="btn btn-s btn-ghost" onClick={() => { setWithdrawing(v.rev); setWhy(""); }}>Withdraw {v.rev}…</button></div>
                      )}
                      {(v.status === "in_review" || v.status === "changes_requested") && deletingRev !== v.rev && withdrawing !== v.rev && (
                        <div><button type="button" className="btn btn-s btn-ghost" onClick={() => setDeletingRev(v.rev)}>Delete {v.rev}…</button></div>
                      )}
                      {deletingRev === v.rev && (
                        <div className="ws-new" role="group" aria-label={`Delete ${v.rev}`}>
                          <span className="ws-hint">Deletes {v.rev} and the pack you uploaded for it from the server, for example if a private file went in by mistake. The version number can be used again. This can't be undone.</span>
                          <div className="toolbar">
                            <button type="button" className="btn btn-s btn-danger" onClick={() => void act(() => backend.workshop.deleteVersion(project.ident, v.rev).then(() => true), `${v.rev} deleted`).then((ok) => { if (ok) { setDeletingRev(null); refresh(); } })}>Delete version</button>
                            <button type="button" className="btn btn-s btn-ghost" onClick={() => setDeletingRev(null)}>Cancel</button>
                          </div>
                        </div>
                      )}
                      {withdrawing === v.rev && (
                        <form className="ws-new" onSubmit={(e) => {
                          e.preventDefault();
                          void act(() => backend.workshop.withdrawVersion(project.ident, v.rev, why.trim()).then(() => true), `${v.rev} withdrawn`).then((ok) => { if (ok) { setWithdrawing(null); refresh(); } });
                        }}>
                          <label className="field">Why withdraw {v.rev}? Kept for you and the HorizonMods team; players don&apos;t see it.<input className="input" autoFocus value={why} maxLength={500} onChange={(e) => setWhy(e.target.value)} placeholder="Crashes on load with the latest game update" /></label>
                          <span className="ws-hint">It stops downloading at once and cannot be published again under this number. Copies already installed are not removed.</span>
                          <div className="toolbar">
                            <button type="submit" className="btn btn-s btn-danger" disabled={why.trim().length < 3}>Withdraw version</button>
                            <button type="button" className="btn btn-s btn-ghost" onClick={() => setWithdrawing(null)}>Cancel</button>
                          </div>
                        </form>
                      )}
                    </li>
                  ))}
                  {project.versions.length > FEW && allFor !== project.id && <li><button type="button" className="btn btn-s btn-ghost" onClick={() => setAllFor(project.id)}>Show all {project.versions.length} versions</button></li>}</ul>
                )}
                </div>
              </section>
              {!former && <>
                <div id="ws-panel-version" role="tabpanel" aria-labelledby="ws-tab-version" hidden={shownPart !== "version"}><PackBuilder key={project.id} toShots={toShots} onShots={shotsShown} onStage={(folder, built) => setStage({ id: project.id, folder, built })} projectId={project.id} ident={project.ident} adult={project.adult} repos={creator?.repos ?? []} unknown={creatorFailed} sent={project.versions.map((x) => x.rev)} pageText={project.pendingDescription ?? project.description ?? null} /></div>
                <div id="ws-panel-text" role="tabpanel" aria-labelledby="ws-tab-text" hidden={shownPart !== "text"}><PageText key={`text-${project.id}`} project={project} />{shownPart === "text" && project.versions.length > 0 && <Screenshots key={`shots-${project.id}`} ident={project.ident} onEdit={() => { setPart("version"); setToShots(true); }} />}</div>
                {project.versions.length > 0 ? <>
                  <div id="ws-panel-talk" role="tabpanel" aria-labelledby="ws-tab-talk" hidden={shownPart !== "talk"}><CommentsSwitch key={`talk-${project.id}`} project={project} shown={shownPart === "talk"} /></div>
                  <div id="ws-panel-team" role="tabpanel" aria-labelledby="ws-tab-team" hidden={shownPart !== "team"}><TeamCard key={`team-${project.id}`} ident={project.ident} /></div>
                  {/* asked for only when opened */}
                  <div id="ws-panel-tokens" role="tabpanel" aria-labelledby="ws-tab-tokens" hidden={shownPart !== "tokens"}>{shownPart === "tokens" && <PublishTokens key={`tokens-${project.id}`} ident={project.ident} verified={creatorFailed || (creator?.repos.length ?? 0) > 0} />}</div>
                                  {/* asked for only while the tab is open */}
                  <div id="ws-panel-stats" role="tabpanel" aria-labelledby="ws-tab-stats" hidden={shownPart !== "stats"}>{shownPart === "stats" && <section className="ws-card" aria-label="Statistics"><h3>Statistics</h3><CreatorStats key={project.id} ident={project.ident} others={projects.filter((p) => p.versions.length).map((p) => ({ ident: p.ident, title: p.title, downloads: p.versions.reduce((a, v) => a + v.downloads, 0) }))} /></section>}</div>
                </> : <p className="muted small">Comments, bug reports, co-authors and statistics appear here after your first version.</p>}
              </>}
              {project.deletion?.status !== "requested" && <div className="ws-danger"><strong className="small">Danger zone</strong><button type="button" className="btn btn-s btn-danger" onClick={() => { setWhyDelete(""); setDeleting(true); }}>{reviewed(project) ? "Ask to delete" : "Delete"}</button></div>}
            </div>
          )}
        </div>
        </>
      )}
      {tour && <Tour steps={WORKSHOP_STEPS} onStep={(s) => { if (s.tab) { before.current ??= part; setPart(s.tab); } }} onClose={() => { if (before.current) setPart(before.current); before.current = null; globalThis.localStorage?.setItem(WORKSHOP_TOUR_KEY, "1"); setTour(false); }} />}
    </div>
  );
}
