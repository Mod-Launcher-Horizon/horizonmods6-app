import { useState } from "react";
import { Icon } from "../components/icons";
import { Cover, Empty, Status } from "../components/ui";
import { moveFree } from "../lib/sequence";
import { useApp } from "../state/store";

export function Sequence() {
  const { mods, sequence, setSequence, autoSort } = { mods: useApp((s) => s.mods), sequence: useApp((s) => s.sequence), setSequence: useApp((s) => s.setSequence), autoSort: useApp((s) => s.autoSort) };
  const [drag, setDrag] = useState<number | null>(null);
  const [announce, setAnnounce] = useState("");
  const { order, locked, clashes } = sequence;
  const on = order.filter((id) => mods.find((m) => m.ident === id)?.enabled).length;
  const clashCount = clashes.filter((c) => c.idents.some((id) => mods.find((m) => m.ident === id)?.enabled)).length;
  const title = (id: string) => mods.find((m) => m.ident === id)?.title ?? id;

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

  return (
    <div className="home">
      <div className="home-main">
        <div className="row-between">
          <h1>Sequence</h1>
          <button type="button" className="btn btn-primary" onClick={() => void autoSort()}>Auto-sort</button>
        </div>
        <p className="muted small">Mods lower in the list load later and win when two mods write the same file. Drag a row, or focus it and press Alt with the arrow keys.</p>
        {order.length > 0 && <p className="page-sub mono small">{on} on · {order.length - on} off · {clashCount} {clashCount === 1 ? "clash" : "clashes"}</p>}
        {order.length === 0 ? <Empty title="Nothing to order">Install a mod first.</Empty> : (
          <ol className="seq" aria-label="Load sequence">
            {order.map((id, i) => {
              const m = mods.find((x) => x.ident === id);
              const isLocked = locked.includes(id);
              return (
                <li
                  key={id} className={`seq-row${drag === i ? " dragging" : ""}${m?.enabled ? "" : " dim"}${m?.enabled && clashes.some((c) => c.idents.includes(id)) ? " clash" : ""}${isLocked ? " locked" : ""}`} tabIndex={0} draggable={!isLocked}
                  aria-label={`${i + 1}. ${title(id)}${m?.enabled ? "" : ", off"}${isLocked ? ", locked" : ""}`}
                  onDragStart={() => setDrag(i)} onDragEnd={() => setDrag(null)} onDragOver={(e) => e.preventDefault()}
                  onDrop={() => { if (drag !== null && !isLocked) move(drag, i); setDrag(null); }}
                  onKeyDown={(e) => {
                    if (e.altKey && e.key === "ArrowUp" && !isLocked) { e.preventDefault(); move(i, i - 1); }
                    if (e.altKey && e.key === "ArrowDown" && !isLocked) { e.preventDefault(); move(i, i + 1); }
                  }}
                >
                  <span className="seq-grip" aria-hidden="true">⠿</span><span className="mono muted seq-n">{i + 1}</span>
                  <Cover ident={id} size="thumb" />
                  <span className="grow"><strong>{title(id)}</strong> {!m?.enabled && <span className="muted small">off</span>}</span>
                  {clashes.some((c) => c.idents.includes(id)) && m?.enabled && <Status tone="warn">Clash</Status>}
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
      <aside aria-label="Clashes" className="panel-side">
        <h2>Clashes</h2>
        {clashes.length === 0 && <p className="muted small">No clashes. Everything that is on can load together.</p>}
        {clashes.map((c) => (
          <div key={c.explanation} className="note note-warn">
            <strong>{c.kind === "file" ? "Same file" : c.kind === "declared" ? "Declared conflict" : "Order loop"}</strong>
            <p className="small">{c.explanation}</p>
            {c.files.length > 0 && <ul className="mono small">{c.files.map((f) => <li key={f}>{f}</li>)}</ul>}
            {c.kind === "file" && c.winner && c.idents[0] && (
              <button type="button" className="btn btn-s" disabled={!canWin(c.idents[0], c.winner)} title={canWin(c.idents[0], c.winner) ? undefined : "A locked row is in the way. Unlock it first."} onClick={() => letWin(c.idents[0] as string, c.winner as string)}>Let {title(c.idents[0])} win</button>
            )}
          </div>
        ))}
      </aside>
    </div>
  );
}
