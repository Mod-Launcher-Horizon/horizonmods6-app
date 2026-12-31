export const NEW_ISSUE = "https://github.com/Mod-Launcher-Horizon/horizonmods6-app/issues/new";

/** A GitHub issue form filled with what went wrong. Nothing is sent from here: the person reviews it in the browser and submits it themselves. */
export function issueUrl(error: Error, screen: string): string {
  const stack = (error.stack ?? error.message).slice(0, 2500);
  const body = [
    "**What were you doing?**",
    "",
    "(describe it here)",
    "",
    `**Screen:** ${screen}`,
    `**Browser engine:** ${navigator.userAgent}`,
    "",
    "**Error**",
    "```",
    stack,
    "```",
  ].join("\n");
  const q = new URLSearchParams({ title: `Screen crashed: ${error.message.slice(0, 80)}`, body });
  return `${NEW_ISSUE}?${q.toString()}`;
}
