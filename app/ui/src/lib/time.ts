/** "just now", "5 min ago", "3 h ago", "2 days ago", then a plain date. `now` is injectable for tests. */
export function ago(iso: string, now = Date.now()): string {
  const t = Date.parse(iso);
  if (Number.isNaN(t)) return "";
  const s = Math.max(0, Math.round((now - t) / 1000));
  if (s < 60) return "just now";
  const m = Math.round(s / 60);
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} h ago`;
  const d = Math.round(h / 24);
  if (d < 14) return d === 1 ? "yesterday" : `${d} days ago`;
  return new Date(t).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" });
}

/** True when something has waited more than a day. */
export const isLate = (iso: string, now = Date.now()) => now - Date.parse(iso) > 24 * 3600 * 1000;

/** The year, for a date that is not in this one. */
export const otherYear = (t: number, now = Date.now()) => (new Date(t).getFullYear() === new Date(now).getFullYear() ? {} : { year: "numeric" as const });

/** "Today", "Yesterday" or a long date, for grouping a timeline. */
export function dayLabel(iso: string, now = Date.now()): string {
  const day = (t: number) => new Date(t).setHours(0, 0, 0, 0);
  const diff = Math.round((day(now) - day(Date.parse(iso))) / 86_400_000);
  if (diff <= 0) return "Today";
  if (diff === 1) return "Yesterday";
  return new Date(iso).toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long", ...otherYear(Date.parse(iso), now) });
}

export const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
