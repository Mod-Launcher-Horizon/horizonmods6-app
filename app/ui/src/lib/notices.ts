import type { Notice } from "../ipc/contract";

/** Notices about something written under a mod: they open its comments, not the top of its page. */
export const TALK = new Set(["comment", "reply", "mention", "like"]);

/** Where a message from the server leads, or null when there is nothing to open. */
export function noticeTarget(n: Notice): string | null {
  if (n.kind === "team" || /^(release|description|changelog|application|gallery)_/.test(n.kind)) {
    // a team message about a mod starts with its identifier: the Workshop then opens on that mod
    const ident = /^[\w-]+\/[\w-]+/.exec(n.title)?.[0];
    return (ident ? `/workshop?mod=${ident}` : "/workshop") + (n.kind.startsWith("changelog_") ? "&tab=versions" : "");
  }
  if (!n.ident) return null;
  return `/discover?mod=${n.ident}${n.kind === "bug" || n.bug ? "&tab=bugs" : TALK.has(n.kind) ? "&tab=comments" : ""}`;
}
