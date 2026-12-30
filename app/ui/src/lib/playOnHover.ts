/** Moving Fluxer pictures stand still until the pointer or the keyboard is on the profile they belong to. The server marks them with `a=1`. */
const still = (src: string) => src.replace("&play=1", "");

function set(area: Element, play: boolean) {
  for (const img of area.matches("img") ? [area] : area.querySelectorAll("img")) {
    const src = img.getAttribute("src") ?? "";
    if (!src.includes("&a=1")) continue;
    const next = play ? `${still(src)}&play=1` : still(src);
    if (next !== src) img.setAttribute("src", next);
  }
}

/** The widest thing that is one profile: a marked block (a comment, a card, a profile head), else the picture itself. */
const areaOf = (t: EventTarget | null) => (t instanceof Element ? (t.closest("[data-motion]") ?? t.closest(".face, .avatar, img")) : null);

export function playOnHover(doc: Document = document): () => void {
  let on: Element | null = null;
  const move = (area: Element | null) => {
    if (area === on) return;
    if (on) set(on, false);
    on = area;
    if (on && !doc.defaultView?.matchMedia?.("(prefers-reduced-motion: reduce)").matches) set(on, true);
  };
  const over = (e: Event) => move(areaOf(e.target));
  const left = (e: Event) => move(areaOf((e as MouseEvent).relatedTarget));
  const events: [string, (e: Event) => void][] = [["pointerover", over], ["focusin", over], ["focusout", left], ["pointerout", left]];
  for (const [n, f] of events) doc.addEventListener(n, f);
  return () => { move(null); for (const [n, f] of events) doc.removeEventListener(n, f); };
}
