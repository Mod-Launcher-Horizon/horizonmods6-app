import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useNavigate } from "react-router";

export const TOUR_KEY = "hz.tour";
export const TOUR_EVENT = "hz:tour";
export const WORKSHOP_TOUR_KEY = "hz.tour.workshop";
export const WORKSHOP_TOUR_EVENT = "hz:tour-workshop";

type Step = { side?: "right"; target?: string; route?: string; /** The Workshop tab the target is on. */ tab?: "version" | "versions" | "stats" | "tokens"; title: string; text: string };

const MAIN_STEPS: Step[] = [
  { route: "/", title: "Welcome to HorizonMods", text: "A two-minute tour of the places you will use most. Nothing here changes your game files, and you can leave at any time with Esc." },
  { side: "right", target: ".game-entry", title: "Your game", text: "HorizonMods finds the game from the folder you chose. To change it, use “Add or change game” below this card." },
  { route: "/", target: ".hero-art, .hero", title: "Home", text: "Your starting point: what is ready, which loadout is active and how many mods are on, with a bar that shows the state of each one and the list of your mods below." },
  { route: "/discover", target: ".discover", title: "Discover", text: "Browse mods from the community, filter by category on the left and press Get. They land in your Garage, ready to switch on." },
  { route: "/garage", target: ".table-wrap", title: "Garage", text: "Everything you have installed. Switch mods on or off, pin a version, change options or uninstall. You can also drop a .hzpack file on the window." },
  { route: "/sequence", target: ".main", title: "Sequence", text: "When two mods change the same file, the one lower in the list wins. Sequence shows conflicts in plain words and lets you pick the winner." },
  { route: "/", target: ".btn-launch", title: "Launch", text: "Starts the game with your mods. Modded uses your loadout, Stock runs the untouched game, Safe finds the mod that crashes it." },
  { route: "/", target: ".hero-actions > .btn:last-child", title: "Always a way back", text: "Reset to stock puts every original file back. HorizonMods keeps a journal of what it changed, so this works even if something goes wrong." },
  { title: "Find anything", text: "Press Ctrl+K from anywhere to jump to a mod, a page or an action. Settings has this tour again whenever you want it." },
];

export const WORKSHOP_STEPS: Step[] = [
  { route: "/workshop", title: "Welcome to the Workshop", text: "This is where you share your own mods. It takes three steps: choose your files and screenshots, describe the mod while a preview builds beside it, then build the pack and publish it from your own public repository (GitHub, GitLab, Codeberg or Radicle). Nothing is public until it has been reviewed." },
  { side: "right", target: ".ws-projects, .ws-first", title: "Projects", text: "One project is one mod. Its versions live inside it, so players always get your updates under the same name." },
  { target: ".ws-steps", tab: "version", title: "Three steps", text: "This bar shows where you are. You can go back to any step you have finished." },
  { target: ".ws-folder", tab: "version", title: "Your files", text: "Pick the folder with your finished mod. Keep the same folder layout the game uses, because the pack keeps it. HorizonMods lists what it found." },
  { target: ".ws-shots", tab: "version", title: "Screenshots", text: "The pictures found in your folder show up here. Click the ones players should see, in the order you want. They are optional, and a reviewer approves them before anyone sees them." },
  { target: ".ws-versions", tab: "versions", title: "Review and status", text: "After you publish, a version goes through the automatic checks and waits for a moderator before it is Published. The line above shows where it is. If changes are asked for, the note says what to fix and you publish a new version." },
  { target: "#ws-tab-stats", tab: "stats", title: "Statistics", text: "Once a version was sent, this shows downloads, followers and ratings, in totals only: never who. A download is not a player count." },
  { target: "#ws-tab-tokens", tab: "tokens", title: "Automation", text: "A publish token lets a script or CI send new versions from your repository to review. It can do nothing else, and you are told each time it sends one." },
  { target: ".ws-head .btn", title: "Come back any time", text: "This tutorial is always one click away from here." },
];

export function Tour({ onClose, steps = MAIN_STEPS, onStep }: { /** `settings`: closed with the keys that open the settings. */ onClose(settings?: boolean): void; steps?: Step[]; onStep?(step: Step): void }) {
  const navigate = useNavigate();
  const [i, setI] = useState(0);
  const [rect, setRect] = useState<DOMRect | null>(null);
  const next = useRef<HTMLButtonElement>(null);
  const card = useRef<HTMLDivElement>(null);
  const step = steps[i]!;
  const last = i === steps.length - 1;

  const measure = useCallback(() => {
    const found = step.target ? document.querySelector(step.target) : null;
    const el = found?.closest("[hidden]") ? null : found;
    el?.scrollIntoView?.({ block: "nearest" });
    setRect(el ? el.getBoundingClientRect() : null);
  }, [step]);

  useEffect(() => { if (step.route) navigate(step.route); }, [step, navigate]);
  useEffect(() => { onStep?.(step); }, [step]); // eslint-disable-line react-hooks/exhaustive-deps -- once a step
  // the page may still be mounting after a route change, so measure again shortly after
  useLayoutEffect(() => {
    measure();
    const t = setTimeout(measure, 250);
    const t2 = setTimeout(measure, 800);
    window.addEventListener("resize", measure);
    // a bar that appears above the page moves everything below it
    const main = document.querySelector(".content > main");
    const seen = main && typeof ResizeObserver !== "undefined" ? new ResizeObserver(measure) : null;
    if (main) seen?.observe(main);
    return () => { seen?.disconnect(); clearTimeout(t); clearTimeout(t2); window.removeEventListener("resize", measure); };
  }, [measure]);
  useEffect(() => { next.current?.focus(); }, [i]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      // the search and the settings open at once, not unseen beneath the tour (its last step names Ctrl+K)
      else if ((e.ctrlKey || e.metaKey) && (e.key.toLowerCase() === "k" || e.key === ",")) onClose(e.key === ",");
      else if (e.key === "Tab") {
        // the page behind is dimmed and out of reach until the tour is closed
        const f = [...(card.current?.querySelectorAll<HTMLElement>("button") ?? [])];
        const n = f.indexOf(document.activeElement as HTMLElement);
        e.preventDefault();
        f[(n + (e.shiftKey ? -1 : 1) + f.length) % f.length]?.focus();
      }
      else if (e.key === "ArrowRight") setI((n) => Math.min(n + 1, steps.length - 1));
      else if (e.key === "ArrowLeft") setI((n) => Math.max(n - 1, 0));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const [tall, setTall] = useState(220);
  useLayoutEffect(() => { setTall(card.current?.offsetHeight || 220); }, [i, rect]);
  const pad = 6;
  const W = 340;
  const vw = window.innerWidth, vh = window.innerHeight;
  const big = !!rect && (rect.height > vh * 0.45 || rect.width > vw * 0.6);
  const pos: React.CSSProperties = big
    ? { left: vw - W - 24, top: vh - tall - 40 }
    : rect && step.side === "right"
    ? { left: rect.right + pad + 16, top: Math.min(Math.max(12, rect.top - 8), Math.max(12, vh - tall - 12)) }
    : rect
    ? { left: Math.min(Math.max(12, rect.left), vw - W - 12), top: rect.bottom + pad + 14 + tall <= vh ? rect.bottom + pad + 14 : Math.max(12, rect.top - pad - 14 - tall) }
    : { left: (vw - W) / 2, top: vh / 2 - 110 };

  return createPortal(
    <div className="tour" role="dialog" aria-modal="true" aria-label="Tutorial">
      {rect ? <div className="tour-hole" style={{ left: rect.left - pad, top: rect.top - pad, width: rect.width + pad * 2, height: rect.height + pad * 2 }} /> : <div className="tour-dim" />}
      <div ref={card} className="tour-card" style={{ ...pos, width: W }}>
        <span className="eyebrow">STEP {i + 1} OF {steps.length}</span>
        <h2>{step.title}</h2>
        <p>{step.text}</p>
        <div className="tour-dots" aria-hidden="true">{steps.map((_, n) => <i key={n} className={n === i ? "on" : ""} />)}</div>
        <div className="tour-actions">
          <button type="button" className="btn btn-ghost btn-s" onClick={() => onClose()}>{last ? "Close" : "Skip"}</button>
          <span>
            {i > 0 && <button type="button" className="btn btn-s" onClick={() => setI(i - 1)}>Back</button>}{" "}
            <button ref={next} type="button" className="btn btn-primary btn-s" onClick={() => (last ? onClose() : setI(i + 1))}>{last ? "Done" : "Next"}</button>
          </span>
        </div>
      </div>
    </div>,
    document.body,
  );
}
