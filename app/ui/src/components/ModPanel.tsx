import { useEffect, useState, type ReactNode } from "react";
import { WhatItDoes } from "./WhatItDoes";
import { createPortal } from "react-dom";
import { useNavigate } from "react-router";
import { useBackend, useApp } from "../state/store";
import type { LibraryMod } from "../ipc/contract";
import { ChooseGameFolder, Confirm, Cover, GameIcon, OrbitRing, Status, Switch } from "./ui";
import { formatBytes, modStatus, revokedReason } from "../lib/status";
import { useModUpdate } from "../lib/installState";
import { lacks } from "../lib/needs";
import { compareRev } from "../lib/version";
import { ExternalNeeds } from "./ExternalNeeds";
import { useOpenClashes } from "../lib/settled";
import { useGameHero } from "../lib/hero";

/** The panel lives in the app frame (right edge, full height), so it is rendered into the shell's slot. */
function PanelSlot({ children }: { children: ReactNode }) {
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  useEffect(() => setSlot(document.getElementById("panel-slot")), []);
  return slot ? createPortal(children, slot) : null;
}

export function ModPanel({ mod, detailed = false }: { mod: LibraryMod | undefined; detailed?: boolean }) {
  const navigate = useNavigate();
  const backend = useBackend();
  const clashes = useOpenClashes();
  const mods = useApp((s) => s.mods);
  const { setEnabled, uninstall, pin, act, streamer } = {
    setEnabled: useApp((s) => s.setEnabled), uninstall: useApp((s) => s.uninstall), pin: useApp((s) => s.pin), act: useApp((s) => s.act),
    streamer: useApp((s) => s.settings?.streamerMode ?? false),
  };
  const game = useApp((s) => s.game);
  const toast = useApp((s) => s.toast);
  const install = useApp((s) => s.installFromCatalog);
  const [confirm, setConfirm] = useState(false);
  const newer = useModUpdate(mod?.ident);
  const gameHero = useGameHero(backend, game?.activeId ?? undefined);
  const refresh = useApp((s) => s.refresh);
  /** Saves an option and reads the library again, which is what the switches and fields show. */
  const tune = (ident: string, key: string, value: boolean | number | string) => void act(() => backend.library.setTunable(ident, key, value)).then(() => refresh()).catch(() => undefined);

  if (!mod) {
    const g = game?.installs.find((i) => i.id === game.activeId);
    return (
      <PanelSlot><aside key="game" aria-label="Game" className="panel-side">
        <div className="game-banner" style={gameHero ? { backgroundImage: `url(${gameHero})` } : undefined}>
          {!gameHero && <Cover ident="horizonmods/game" size="panel" />}
        </div>
        <div className="game-head">
          <GameIcon src={g?.icon} size={64} />
          <div><h2>Game</h2><span className="muted small">{g ? `${g.store.charAt(0).toUpperCase()}${g.store.slice(1)} · ${game?.running ? "running" : "ready"}` : "Not set up yet"}</span></div>
        </div>
        <dl className="game-facts">
          <div><dt>Mods installed</dt><dd>{mods.length}</dd></div>
          <div><dt>Turned on</dt><dd>{mods.filter((m) => m.enabled).length}</dd></div>
          {g && !streamer && <div><dt>Location</dt><dd className="mono game-path" title={g.path}>…/{g.path.split(/[\\/]/).slice(-2).join("/")}</dd></div>}
        </dl>
        <p className="muted small">Select a mod in the list to see its details here.</p>
        <div className="grow" />
        <ChooseGameFolder label={g ? "Add a game folder" : "Choose game folder"} />
      </aside></PanelSlot>
    );
  }
  const mine = clashes.filter((c) => c.idents.includes(mod.ident) && mod.enabled);
  const why = lacks(mod, mods);
  const st = modStatus(mod, mine.length > 0, why.length > 0);
  const missing = mod.needs.filter((n) => !mods.some((m) => m.ident === n && m.enabled));
  // `rev` is the version in use, which a pin makes an older one
  const revs = [mod.rev, ...mod.otherRevs].sort((a, b) => compareRev(b, a));

  return (
    <PanelSlot><aside key={mod.ident} aria-label="Selected mod" className="panel-side">
      <Cover ident={mod.ident} size="panel" />
      <div>
        <h2>{mod.title}</h2>
        <span className="muted small">by {mod.owner}{mod.verifiedCreator ? " (verified)" : ""} · {mod.topic} · v{mod.rev}</span>
      </div>
      {mine.map((c) => <div key={c.explanation} className="note note-warn"><strong>{c.kind === "cycle" ? "Order problem" : "Clash"}</strong> {c.explanation}</div>)}
      {why.length > 0 && <div className="note note-warn"><strong>Cannot start yet</strong> It needs {why.join(" and ")}. {!mod.needsOther?.length && <button type="button" className="btn btn-s" onClick={() => void setEnabled(mod.ident, true)}>Fix it</button>}</div>}
      <p className="small">{mod.blurb}</p>
      {mod.startsGame && <p className="small" role="note">Mod loader: HorizonMods starts the game through <code>{mod.startsWith ?? "a program in this mod"}</code>.</p>}
      {mod.hostNote && <p className="small" role="note">Heads up: {mod.hostNote}. It can still be switched on.</p>}
      {mod.revoked && <div className="note note-bad" role="alert"><strong>{mod.revoked === "withdrawn" ? "Withdrawn by its creator" : "Revoked by HorizonMods moderators"}</strong>{mod.revoked !== "withdrawn" && revokedReason(mod.revoked) ? ` (${revokedReason(mod.revoked)})` : ""}. It stays switched off. Remove it, or install another version.</div>}
      {mod.withdrawn && !mod.revoked && (
        <div className="note note-warn" role="note">
          <strong>Withdrawn by its creator</strong> Version {mod.rev} is no longer offered. It still works, but it won't get fixes.
          {mod.offeredRev && mod.offeredRev !== mod.rev
            ? <> Version {mod.offeredRev} is the one offered now. <button type="button" className="btn btn-s" onClick={() => void install(mod.ident, mod.offeredRev ?? undefined, `Downloading ${mod.offeredRev}`)}>Install {mod.offeredRev}</button></>
            : " No other version is offered."}
        </div>
      )}
      {(mod.externalNeeds?.length ?? 0) > 0 && <div className="note" role="note"><strong>Needs from outside HorizonMods</strong> Not checked by it; you get these yourself.<ExternalNeeds needs={mod.externalNeeds!} /></div>}
      {mod.codeChanged && <div className="note note-bad" role="alert"><strong>Files changed on this PC</strong> A file of this mod is no longer the reviewed one, so it cannot be launched. Repair downloads the reviewed copy again.</div>}
      {mod.review !== "reviewed" && mod.nativeCode && <div className="note note-warn" role="note"><strong>Unreviewed code</strong> This copy holds a DLL or program that HorizonMods moderators have not reviewed (for example a pack you installed from a file). Only switch it on if you trust where it came from.</div>}
      <WhatItDoes licence={mod.licence} permissions={mod.permissions} features={mod.features} />
      <ul className="facts small muted">
        <li>Status: <Status tone={st.tone}>{st.label}</Status></li>
        <li>Size: {formatBytes(mod.size)}</li>
        <li>Scan: {mod.scan === "clean" ? "clean, scanned for viruses before it was published" : "HorizonMods has not scanned this copy"}</li>
        {mod.review && mod.review !== "unknown" && <li>Review: {mod.review === "reviewed" ? "the release moderators approved" : "not a reviewed release (a file from elsewhere, changed, or the reviewed list is not loaded yet)"}</li>}
        {mod.nativeCode && <li>Contains code: a DLL or program that runs with the game</li>}
        {mod.needs.length > 0 && <li>Needs: {mod.needs.map((n) => <span key={n}>{mods.find((m) => m.ident === n)?.title ?? n}{missing.includes(n) ? " (off)" : ""} </span>)}</li>}
        {streamer ? null : <li className="mono">{mod.files.length} file{mod.files.length === 1 ? "" : "s"} written</li>}
      </ul>
      {detailed && (
        <>
          <label className="field">Version
            <select value={mod.pinnedRev ?? ""} onChange={(e) => void pin(mod.ident, e.target.value || null)}>
              <option value="">Latest installed ({mod.latestRev ?? mod.rev})</option>
              {revs.map((r) => { const out = mod.revokedRevs?.includes(r) ?? false; return <option key={r} value={r} disabled={out}>Pin {r}{out ? " (revoked)" : ""}</option>; })}
            </select>
          </label>
          {mod.tunables.length > 0 && (
            <fieldset className="field"><legend>Options</legend>
              {mod.tunables.map((t) => t.kind === "toggle" ? (
                <label key={t.key} className="row-between">{t.label}
                  <Switch label={t.label} checked={t.value === true} onChange={(v) => tune(mod.ident, t.key, v)} />
                </label>
              ) : t.kind === "choice" ? (
                <label key={t.key} className="row-between">{t.label}
                  <select value={String(t.value)} onChange={(e) => tune(mod.ident, t.key, e.target.value)}>
                    {(t.choices ?? [String(t.value)]).map((c) => <option key={c} value={c}>{c}</option>)}
                  </select>
                </label>
              ) : (
                <label key={t.key} className="row-between"><span>{t.label}{t.range && <span className="muted small"> ({t.range[0]} to {t.range[1]})</span>}</span>
                  <input className="input input-s" type="number" step="any" min={t.range?.[0]} max={t.range?.[1]} key={String(t.value)} defaultValue={Number(t.value)} onBlur={(e) => {
                    const n = e.target.valueAsNumber;
                    if (Number.isNaN(n)) e.target.value = String(t.value); // left empty: keep the value it had
                    else if (t.range && (n < t.range[0] || n > t.range[1])) { e.target.value = String(t.value); toast("error", `${t.label} takes a number from ${t.range[0]} to ${t.range[1]}.`); }
                    else if (n !== Number(t.value)) tune(mod.ident, t.key, n);
                  }} />
                </label>
              ))}
            </fieldset>
          )}
        </>
      )}
      <div className="grow" />
      {newer.to && <button type="button" className="btn btn-primary" disabled={newer.queued} onClick={newer.update}>{newer.label}</button>}
      {mine.length > 0
        ? <button type="button" className="btn btn-primary" onClick={() => navigate("/sequence")}>Resolve conflict</button>
        : <button type="button" className="btn btn-primary" onClick={() => void setEnabled(mod.ident, !mod.enabled)}>{mod.enabled ? "Turn off" : "Turn on"}</button>}
      {(mod.damaged || mod.codeChanged) && <button type="button" className="btn btn-primary" onClick={() => void act(() => backend.library.repair(mod.ident), "Downloading the files again")}>Repair</button>}
      <button type="button" className="btn" onClick={() => setConfirm(true)}>Uninstall</button>
      {confirm && (
        <Confirm title={`Uninstall ${mod.title}?`} confirmLabel="Uninstall" onConfirm={() => void uninstall(mod.ident)} onClose={() => setConfirm(false)}>
          <p>Its files are taken out of the game right away. {mod.review === "reviewed" ? "You can install it again from Discover while it is there." : "This copy did not come from Discover, so keep its file if you may want it again."}</p>
        </Confirm>
      )}
    </aside></PanelSlot>
  );
}
