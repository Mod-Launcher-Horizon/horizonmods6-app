import type { CSSProperties } from "react";
import type { WorkshopVersion } from "../ipc/contract";

/** The stations of a version on its way to Discover. */
export const STATIONS = ["Folder", "Details", "Checks", "Moderator", "Published"] as const;
export type Station = (typeof STATIONS)[number];

export type Stuck = {
  /** Where it is now; null once it is published. */
  at: Station | null;
  tone: "warn" | "bad" | "ok";
  now: string;
  next: string;
  /** No automatic checks ran on it, so the line has no such station. */
  unchecked?: boolean;
};

const NOTHING = "Nothing to do. You get a notification when it is decided.";

/** Where a version the server has is, from what the server says about it; null for one that is not on the way (withdrawn, revoked). */
export function stuckAt(v: WorkshopVersion): Stuck | null {
  if (v.revoked || v.status === "withdrawn") return null;
  const checks = v.checks ?? "none";
  const unchecked = checks === "none";
  switch (v.status) {
    case "published": return { at: null, tone: "ok", now: "Published.", next: "To update the mod, publish a new version.", unchecked };
    case "uploading":
    case "processing": return { at: "Checks", tone: "warn", now: "The server is checking the pack.", next: NOTHING };
    case "changes_requested": return { at: "Moderator", tone: "warn", now: "A moderator asked for changes.", next: "Read the note, fix it, then publish a new version.", unchecked };
    case "rejected": return { at: "Moderator", tone: "bad", now: "A moderator did not accept it.", next: "Read the note. A fixed version needs a higher number.", unchecked };
    case "in_review":
      if (checks === "queued") return { at: "Checks", tone: "warn", now: "Waiting for the automatic checks to start.", next: NOTHING };
      if (checks === "running") return { at: "Checks", tone: "warn", now: "The automatic checks are running.", next: NOTHING };
      if (checks === "failed") return { at: "Checks", tone: "bad", now: "The automatic checks found a problem.", next: "A moderator tells you what to fix. You can also delete this version and send a fixed one under the same number." };
      if (checks === "error") return { at: "Checks", tone: "warn", now: "The automatic checks did not finish.", next: "Nothing to do: a moderator runs them again." };
      return { at: "Moderator", tone: "warn", now: "Waiting for a moderator.", next: NOTHING, unchecked };
  }
}

/** The version that says how a project stands (newest first): taking a newer one back leaves the one before it as it was. */
export const newestStanding = (versions: WorkshopVersion[]) => versions.find((v) => v.status !== "withdrawn") ?? versions[0];

/** Changes were asked for in this version, and a newer one has come since: its note is history, not something to do. */
export const answered = (versions: WorkshopVersion[], v: WorkshopVersion) =>
  v.status === "changes_requested" && !v.revoked && versions.slice(0, versions.indexOf(v)).some((n) => n.status !== "withdrawn");

/** A project nothing was sent from yet: how far the builder below has got. */
export function draftAt({ folder, built, verified }: { folder: boolean; built: boolean; verified: boolean }): Stuck {
  if (!folder) return { at: "Folder", tone: "warn", now: "Not started.", next: "Choose your mod's folder below." };
  if (!built) return { at: "Details", tone: "warn", now: "Your folder is chosen.", next: "Fill in the details, then build the pack." };
  return { at: "Details", tone: "warn", now: "The pack is built, but not sent.", next: verified ? "Commit and push the pack, then publish it from your repository." : "Verify your repository above, then push the pack and publish it." };
}

/** Folder, details, checks, moderator, published: where it stands and what comes next. `bare` draws the line without the sentence. */
export function PublishLine({ stuck, label, bare = false }: { stuck: Stuck; label: string; bare?: boolean }) {
  const stations = STATIONS.filter((s) => !(s === "Checks" && stuck.unchecked));
  const at = stuck.at === null ? stations.length : stations.indexOf(stuck.at);
  return (
    <div className={`ws-line ws-line-${stuck.tone}${stuck.next === NOTHING ? " ws-line-wait" : ""}`}>
      <ol className="ws-track" aria-label={label}>
        {stations.map((s, n) => (
          <li key={s} className={n < at ? "done" : n === at ? "on" : ""} style={{ "--n": n } as CSSProperties} aria-current={n === at ? "step" : undefined}>
            <span aria-hidden="true" className="ws-mark">{n < at ? "✓ " : n === at && stuck.tone === "bad" ? "✕ " : ""}</span>{s}
            {n < at && <span className="sr-only"> (done)</span>}
          </li>
        ))}
      </ol>
      {!bare && <p className="ws-line-say"><strong>{stuck.now}</strong> <span>{stuck.next}</span></p>}
    </div>
  );
}
