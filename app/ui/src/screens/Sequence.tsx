import { useFlip } from "../lib/motion";
import { useState, useEffect, useRef } from "react";
import { Icon } from "../components/icons";
import { Cover, Empty, Status } from "../components/ui";
import type { Clash } from "../ipc/contract";
import { moveFree } from "../lib/sequence";
import { isSettled, useOpenClashes } from "../lib/settled";
import { useApp } from "../state/store";

/** How many files of one clash are listed. */
const SHOWN = 6;

export function Sequence() {
  const { mods, sequence, setSequence, autoSort } = { mods: useApp((s) => s.mods), sequence: useApp((s) => s.sequence), setSequence: useApp((s) => s.setSequence), autoSort: useApp((s) => s.autoSort) };
  const [q, setQ] = useState("");
  const [drag, setDrag] = useState<number | null>(null);
  const [over, setOver] = useState<number | null>(null);
  // Pointer events, not HTML5 drag and drop: the window takes files dropped on it, and on Windows that switches the other off.
  useEffect(() => {
    if (drag === null) return;
    const end = () => { setDrag(null); setOver(null); };
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
    return () => { window.removeEventListener("pointerup", end); window.removeEventListener("pointercancel", end); };
  }, [drag]);
  const [at, setAt] = useState<string | null>(null); // the row whose new position is being typed
  const [announce, setAnnounce] = useState("");
  const { order, locked, clashes } = sequence;
  const on = order.filter((id) => mods.find((m) => m.ident === id)?.enabled).length;
  const open = useOpenClashes();
  const { settled, settleClash } = { settled: useApp((s) => s.settled), settleClash: useApp((s) => s.settleClash) };
  const clashCount = open.filter((c) => c.idents.some((id) => mods.find((m) => m.ident === id)?.enabled)).length;
  const title = (id: string) => mods.find((m) => m.ident === id)?.title ?? id;
  const list = useRef<HTMLOListElement>(null);
  useFlip(list);
  // the rows of a clash that has just been solved light up green
  const clashing = [...new Set(open.flatMap((c) => c.idents))].sort().join(" ");
  const before = useRef(clashing);
  const [solved, setSolved] = useState<string[]>([]);
  useEffect(() => {
    const now = clashing.split(" ");
    const gone = before.current.split(" ").filter((id) => id && !now.includes(id));
    before.current = clashing;
    // one that clashes again is not solved, whatever was said a moment ago
    setSolved((was) => (gone.length ? gone : was.filter((id) => !now.includes(id))));
  }, [clashing]);
  useEffect(() => {
    if (!solved.length) return;
    const t = setTimeout(() => setSolved([]), 900);
    return () => clearTimeout(t);
  }, [solved]);

  const move = (from: number, to: number) => {
    if (to < 0 || to >= order.length || from === to) return;
    const id = order[from] as string;
    const next = moveFree(order, locked, from, to);
    if (next.indexOf(id) === from) return;
    void setSequence(next, locked);
    setAnnounce(`${title(id)} moved to position ${next.indexOf(id) + 1} of ${order.length}`);
  };
  /** False at the end of the list, or when only locked rows are left that way. */
  const canMove = (from: number, to: number) => to >= 0 && to < order.length && !locked.includes(order[from] as string) && moveFree(order, locked, from, to)[from] !== order[from];
  const flip = (id: string) => void setSequence(order, locked.includes(id) ? locked.filter((l) => l !== id) : [...locked, id]);
  // The later mod wins a file clash, so letting the earlier one win means moving it behind the other.
  const letWin = (winner: string, loser: string) => {
    const w = order.indexOf(winner), l = order.indexOf(loser);
    if (w > l) return;
    move(w, l);
  };

  const canWin = (winner: string, loser: string) => {
    const next = moveFree(order, locked, order.indexOf(winner), order.indexOf(loser));
    return next.indexOf(winner) > next.indexOf(loser);
  };

  /** Choosing a winner is the decision, so the same clash with that winner is not reported again. */
  const choose = (c: Clash, winner: string) => { settleClash({ ...c, winner }, true); letWin(winner, c.winner as string); };

  return (
    <div className="home">
      <div className="home-main">
        <div className="row-between">
          <h1>Sequence</h1>
          <button type="button" className="btn btn-primary" onClick={() => void autoSort()}>Auto-sort</button>
        </div>
        <p className="muted small">Mods lower in the list load later and win when two mods write the same file. Drag a row, click its number to type a new place, or focus it and press Alt with the arrow keys, Home or End.</p>
        {order.length > 0 && <p className="page-sub mono small">{on} on · {order.length - on} off · {clashCount} {clashCount === 1 ? "conflict" : "conflicts"}</p>}
        {order.length > 8 && <label className="search"><span className="sr-only">Find in the Sequence</span><input className="input" type="search" placeholder="Find a mod in the list" value={q} onChange={(e) => setQ(e.target.value)} /></label>}
        {order.length > 0 && q.trim() !== "" && !order.some((id) => title(id).toLowerCase().includes(q.trim().toLowerCase())) && <p className="muted small" role="status">No mod in the list has this in its name.</p>}
        {order.length === 0 ? <Empty title="Nothing to order">Install a mod first.</Empty> : (
          <ol ref={list} className="seq" aria-label="Load sequence">
            {order.map((id, i) => {
              const m = mods.find((x) => x.ident === id);
              const isLocked = locked.includes(id);
              if (order.length > 8 && !title(id).toLowerCase().includes(q.trim().toLowerCase())) return null; // the numbers stay those of the whole list
              return (
                <li
                  key={id} className={`seq-row${drag === i ? " dragging" : ""}${drag !== null && over === i && drag !== i && !isLocked ? " over" : ""}${m?.enabled ? "" : " dim"}${m?.enabled && open.some((c) => c.idents.includes(id)) ? " clash" : ""}${isLocked ? " locked" : ""}${solved.includes(id) ? " solved" : ""}`} data-flip={id} tabIndex={0}
                  aria-label={`${i + 1}. ${title(id)}${m?.enabled ? "" : ", off"}${isLocked ? ", locked" : ""}`}
                  onPointerDown={(e) => { if (e.button !== 0 || isLocked || (e.target as Element).closest("button, input")) return; const t = e.target as Element;
                    // a finger scrolls the list, except on the grip
                    if (e.pointerType === "touch" && !t.closest(".seq-grip")) return;
                    // a touch stays with the row it started on unless let go, and the other rows would never hear of it
                    if (t.hasPointerCapture?.(e.pointerId)) t.releasePointerCapture(e.pointerId); e.preventDefault(); e.currentTarget.focus(); setDrag(i); }}
                  onPointerEnter={(e) => { if (drag !== null) { setOver(i); e.currentTarget.scrollIntoView?.({ block: "nearest" }); } }}
                  onPointerUp={() => { if (drag !== null && !isLocked) move(drag, i); }}
                  onKeyDown={(e) => {
                    if (e.altKey && e.key === "ArrowUp" && !isLocked) { e.preventDefault(); move(i, i - 1); }
                    if (e.altKey && e.key === "Home" && !isLocked) { e.preventDefault(); move(i, 0); }
                    if (e.altKey && e.key === "End" && !isLocked) { e.preventDefault(); move(i, order.length - 1); }
                    if (e.altKey && e.key === "ArrowDown" && !isLocked) { e.preventDefault(); move(i, i + 1); }
                  }}
                >
                  <span className="seq-grip" aria-hidden="true">⠿</span>{at === id ? (
                    <input className="input input-s seq-to" type="number" min={1} max={order.length} defaultValue={i + 1} autoFocus aria-label={`New place of ${title(id)}, 1 to ${order.length}`} onFocus={(e) => e.target.select()} onBlur={() => setAt(null)}
                      onKeyDown={(e) => { if (e.key === "Escape") setAt(null); if (e.key === "Enter") { const n = Math.round(Number(e.currentTarget.value)); setAt(null); if (n > 0) move(i, Math.min(n, order.length) - 1); } }} />
                  ) : <button type="button" className="muted seq-n" disabled={isLocked} aria-label={`Place ${i + 1}. Move ${title(id)} to another place`} onClick={() => setAt(id)}>{i + 1}</button>}
                  <Cover ident={id} size="thumb" />
                  <span className="grow"><strong>{title(id)}</strong> {!m?.enabled && <span className="muted small">off</span>}</span>
                  {open.some((c) => c.idents.includes(id)) && m?.enabled && <Status tone="warn">Conflict</Status>}
                  <button type="button" className="btn btn-s btn-ico" aria-pressed={isLocked} aria-label={`${isLocked ? "Unlock" : "Lock"} ${title(id)}`} title={isLocked ? "Locked in place. Click to unlock" : "Lock in place"} onClick={() => flip(id)}><Icon name="lock" size={14} /></button>
                  <button type="button" className="btn btn-s btn-ico" disabled={!canMove(i, i - 1)} aria-label={`Move ${title(id)} up`} title="Load earlier" onClick={() => move(i, i - 1)}><span className="ico-up"><Icon name="chevron-right" size={14} /></span></button>
                  <button type="button" className="btn btn-s btn-ico" disabled={!canMove(i, i + 1)} aria-label={`Move ${title(id)} down`} title="Load later" onClick={() => move(i, i + 1)}><span className="ico-down"><Icon name="chevron-right" size={14} /></span></button>
                </li>
              );
            })}
          </ol>
        )}
        <span role="status" className="sr-only">{announce}</span>
      </div>
      <aside aria-label="Conflicts" className="panel-side">
        <h2>Conflicts</h2>
        {clashes.length === 0 && <p className="muted small">No conflicts. Everything that is on can load together.</p>}
        {clashes.map((c) => (
          <div key={c.explanation} className={isSettled(c, settled) ? "note" : "note note-warn"}>
            <strong>{isSettled(c, settled) ? "Decided" : c.kind === "file" ? "Same file" : c.kind === "declared" ? "Declared conflict" : "Order loop"}</strong>
            <p className="small">{c.explanation}</p>
            {c.files.length > 0 && <ul className="mono small">{c.files.slice(0, SHOWN).map((f) => <li key={f}>{f}</li>)}{c.files.length > SHOWN && <li className="muted">and {c.files.length - SHOWN} more</li>}</ul>}
            {c.kind === "file" && c.winner && c.idents.filter((id) => id !== c.winner).map((id) => (
              <button key={id} type="button" className="btn btn-s" disabled={!canWin(id, c.winner!)} title={canWin(id, c.winner!) ? undefined : "A locked row is in the way. Unlock it first."} onClick={() => choose(c, id)}>Let {title(id)} win</button>
            ))}
            {c.kind === "file" && c.winner && <button type="button" className="btn btn-s btn-ghost" onClick={() => settleClash(c, !isSettled(c, settled))}>{isSettled(c, settled) ? "Warn me again" : `Keep ${title(c.winner)}`}</button>}
          </div>
        ))}
      </aside>
    </div>
  );
}
