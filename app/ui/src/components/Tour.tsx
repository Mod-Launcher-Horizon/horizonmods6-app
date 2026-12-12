import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useNavigate } from "react-router";

export const TOUR_KEY = "hz.tour";
export const TOUR_EVENT = "hz:tour";

type Step = { side?: "right"; target?: string; route?: string; title: string; text: string };

const STEPS: Step[] = [
  { route: "/", title: "Welcome to HorizonMods", text: "A two-minute tour of the places you will use most. Nothing here changes your game files, and you can leave at any time with Esc." },
  { side: "right", target: ".game-entry", title: "Your game", text: "HorizonMods finds GTA VI from the folder you chose. To change it, use “Add or change game” below this card." },
  { route: "/", target: ".hero-art, .hero", title: "Home", text: "Your starting point: what is ready, which loadout is active and how many mods are on, with the load horizon bar and the list of your mods below." },
  { route: "/discover", target: ".discover", title: "Discover", text: "Browse mods from the community, filter by category on the left and press Get. They land in your Garage, ready to switch on." },
  { route: "/garage", target: ".table-wrap", title: "Garage", text: "Everything you have installed. Switch mods on or off, pin a version, change options or uninstall. You can also drop a .hzpack file on the window." },
  { route: "/sequence", target: ".main", title: "Sequence", text: "When two mods change the same file, the one lower in the list wins. Sequence shows clashes in plain words and lets you pick the winner." },
  { route: "/", target: ".btn-launch", title: "Launch", text: "Starts the game with your mods. Modded uses your loadout, Stock runs the untouched game, Safe finds the mod that crashes it." },
  { route: "/", target: ".hero-actions .btn-ghost:last-child", title: "Always a way back", text: "Reset to stock puts every original file back. HorizonMods keeps a journal of what it changed, so this works even if something goes wrong." },
  { target: ".search-pill", title: "Find anything", text: "Press Ctrl+K from anywhere to jump to a mod, a page or an action. Settings has this tour again whenever you want it." },
];

export function Tour({ onClose }: { onClose(): void }) {
  const navigate = useNavigate();
  const [i, setI] = useState(0);
  const [rect, setRect] = useState<DOMRect | null>(null);
  const next = useRef<HTMLButtonElement>(null);
  const step = STEPS[i]!;
  const last = i === STEPS.length - 1;

  const measure = useCallback(() => {
    const el = step.target ? document.querySelector(step.target) : null;
    setRect(el ? el.getBoundingClientRect() : null);
  }, [step]);

  useEffect(() => { if (step.route) navigate(step.route); }, [step, navigate]);
  // the page may still be mounting after a route change, so measure again shortly after
  useLayoutEffect(() => {
    measure();
    const t = setTimeout(measure, 250);
    const t2 = setTimeout(measure, 800);
    window.addEventListener("resize", measure);
    return () => { clearTimeout(t); clearTimeout(t2); window.removeEventListener("resize", measure); };
  }, [measure]);
  useEffect(() => { next.current?.focus(); }, [i]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      else if (e.key === "ArrowRight") setI((n) => Math.min(n + 1, STEPS.length - 1));
      else if (e.key === "ArrowLeft") setI((n) => Math.max(n - 1, 0));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const pad = 6;
  const W = 340;
  const vw = window.innerWidth, vh = window.innerHeight;
  const big = !!rect && (rect.height > vh * 0.45 || rect.width > vw * 0.6);
  const pos: React.CSSProperties = big
    ? { left: vw - W - 24, top: vh - 262 }
    : rect && step.side === "right"
    ? { left: rect.right + pad + 16, top: Math.min(Math.max(12, rect.top - 8), vh - 232) }
    : rect
    ? { left: Math.min(Math.max(12, rect.left), vw - W - 12), top: rect.bottom + pad + 14 + 190 > vh ? Math.max(12, rect.top - 14 - 190) : rect.bottom + pad + 14 }
    : { left: (vw - W) / 2, top: vh / 2 - 110 };

  return createPortal(
    <div className="tour" role="dialog" aria-modal="true" aria-label="Tutorial">
      {rect ? <div className="tour-hole" style={{ left: rect.left - pad, top: rect.top - pad, width: rect.width + pad * 2, height: rect.height + pad * 2 }} /> : <div className="tour-dim" />}
      <div className="tour-card" style={{ ...pos, width: W }}>
        <span className="eyebrow">STEP {i + 1} OF {STEPS.length}</span>
        <h2>{step.title}</h2>
        <p>{step.text}</p>
        <div className="tour-dots" aria-hidden="true">{STEPS.map((_, n) => <i key={n} className={n === i ? "on" : ""} />)}</div>
        <div className="tour-actions">
          <button type="button" className="btn btn-ghost btn-s" onClick={onClose}>{last ? "Close" : "Skip"}</button>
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
