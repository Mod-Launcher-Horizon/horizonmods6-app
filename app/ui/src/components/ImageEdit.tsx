import { useEffect, useRef, useState, type PointerEvent, type ReactNode } from "react";
import type { MyLook } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";
import { Cover } from "./ui";

/** Own pictures and banners are off for now (the server refuses them). */
const OWN_IMAGES: boolean = false;
type Kind = "avatar" | "banner";
const THEMES = ["", ...Array.from({ length: 12 }, (_, i) => `t${i + 1}`)];
const SPEC = {
  avatar: { out: [256, 256], max: 140_000, frame: [200, 200], round: true, noun: "picture" },
  banner: { out: [1200, 300], max: 430_000, frame: [400, 100], round: false, noun: "banner" },
} as const;
const VIEW = [440, 240] as const;

/** The server's own words when a moderator locked the profile while this was open; the other failures keep our plain sentence. */
const said = (e: unknown) => (e instanceof Error && /locked your picture/i.test(e.message) ? e.message : null);

function Camera() {
  return (
    <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M4 8h3l1.5-2h7L17 8h3a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V9a1 1 0 0 1 1-1z" />
      <circle cx="12" cy="13" r="3.5" />
    </svg>
  );
}

/** Your picture or banner with a dark camera layer on hover: menu, chooser, then a crop editor. */
export function EditableImage({ kind, handle, mayUpload, look, onLook, children }: { kind: Kind; handle: string; mayUpload: boolean; look: MyLook | null; onLook: (l: MyLook) => void; children: ReactNode }) {
  const backend = useBackend();
  const [menu, setMenu] = useState(false);
  const [dialog, setDialog] = useState(false);
  const toast = useApp((s) => s.toast);
  const spec = SPEC[kind];
  const uploaded = kind === "avatar" ? look?.avatarMode === "upload" : look?.bannerMode === "upload";
  const remove = () => {
    setMenu(false);
    const job = uploaded ? backend.account.removeImage(kind) : kind === "avatar" ? backend.account.setLook({ avatar: "none" }) : backend.account.setLook({ banner: "theme", theme: "" });
    void job.then(onLook, (e: unknown) => toast("error", said(e) ?? "Could not save that. Try again."));
  };
  useEffect(() => {
    if (!menu) return;
    const off = (e: KeyboardEvent) => e.key === "Escape" && setMenu(false);
    window.addEventListener("keydown", off);
    return () => window.removeEventListener("keydown", off);
  }, [menu]);
  return (
    <div className={`ie-wrap ie-${kind}`}>
      {children}
      {!look?.locked && <button type="button" className="ie-cam" aria-label={`Change ${spec.noun}`} aria-haspopup="menu" aria-expanded={menu} onClick={() => setMenu((v) => !v)}><Camera /></button>}
      {menu && (
        <>
          <div className="ie-back" onClick={() => setMenu(false)} />
          <div className="ie-menu" role="menu">
            <button type="button" role="menuitem" onClick={() => { setMenu(false); setDialog(true); }}>Change {spec.noun}</button>
            <button type="button" role="menuitem" className="danger" onClick={remove}>Remove {spec.noun}</button>
          </div>
        </>
      )}
      {dialog && <ImageDialog kind={kind} handle={handle} mayUpload={mayUpload} look={look} onLook={onLook} onClose={() => setDialog(false)} />}
    </div>
  );
}

function ImageDialog({ kind, handle, mayUpload, look, onLook, onClose }: { kind: Kind; handle: string; mayUpload: boolean; look: MyLook | null; onLook: (l: MyLook) => void; onClose: () => void }) {
  const backend = useBackend();
  const [file, setFile] = useState<File | null>(null);
  const [err, setErr] = useState("");
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const off = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", off);
    return () => window.removeEventListener("keydown", off);
  }, [onClose]);
  const fluxerOn = !!look?.hasFluxerBanner && !!look.banner && look.bannerMode === "theme" && look.theme === "";
  const choose = (change: Parameters<typeof backend.account.setLook>[0]) => void backend.account.setLook(change).then((l) => { onLook(l); onClose(); }, (e: unknown) => setErr(said(e) ?? "Could not save that. Try again."));
  const send = (data: string) => void backend.account.setImage(kind, data).then((l) => { onLook(l); onClose(); }, (e: unknown) => { setErr(said(e) ?? "That image could not be used. Try a PNG, JPEG or WebP."); setFile(null); });
  return (
    <div className="scrim" onClick={(e) => e.detail < 2 && onClose()}>
      <div className="dialog ie-dialog" role="dialog" aria-modal="true" aria-label={file ? "Edit image" : "Choose image"} onClick={(e) => e.stopPropagation()}>
        <button type="button" className="ie-x" aria-label="Close" onClick={onClose}>×</button>
        {file ? (
          <Cropper file={file} kind={kind} onCancel={() => setFile(null)} onApply={send} />
        ) : (
          <>
            <h2>Choose image</h2>
            <div className="ie-choose">
              <input ref={input} type="file" accept="image/png,image/jpeg,image/webp" hidden onChange={(e) => { setErr(""); setFile(e.target.files?.[0] ?? null); e.target.value = ""; }} />
              {OWN_IMAGES && <button type="button" className="ie-tile" disabled={!mayUpload} onClick={() => input.current?.click()}>
                <strong>Upload image</strong>
                {!mayUpload && <span className="muted small">for creators</span>}
              </button>}
              {kind === "avatar" && (
                <>
                  <button type="button" className={`ie-tile${look?.avatarMode === "auto" ? " on" : ""}`} onClick={() => choose({ avatar: "auto" })}><strong>Fluxer picture</strong><span className="muted small">from your account</span></button>
                  <button type="button" className={`ie-tile${look?.avatarMode === "none" ? " on" : ""}`} onClick={() => choose({ avatar: "none" })}><strong>Letter</strong><span className="muted small">{handle.slice(0, 1).toUpperCase()}</span></button>
                </>
              )}
            </div>
            {kind === "banner" && (
              <>
                {look && !look.hasFluxerBanner && <p className="muted small">Have a banner on Fluxer? Sign out and in again to bring it here.</p>}
                {look?.hasFluxerBanner && <div className="ie-choose"><button type="button" className={`ie-tile${fluxerOn ? " on" : ""}`} aria-pressed={fluxerOn} onClick={() => choose({ banner: "fluxer" })}><strong>Fluxer banner</strong><span className="muted small">from your account</span></button></div>}
                <p className="muted small ie-sub">Ready-made banners</p>
                <div className="themes" role="radiogroup" aria-label="Banner theme">
                  {THEMES.map((t) => {
                    const on = look?.bannerMode === "theme" && look.theme === t && !(t === "" && fluxerOn);
                    return (
                      <button key={t || "default"} type="button" role="radio" aria-checked={on} aria-label={t ? `Theme ${t.slice(1)}` : "Default theme"} className={`theme${on ? " on" : ""}`} onClick={() => choose({ banner: "theme", theme: t })}>
                        <Cover ident={t ? `theme/${t}` : `creator/${handle}`} size="thumb" />
                      </button>
                    );
                  })}
                </div>
              </>
            )}
            {OWN_IMAGES && !mayUpload && <p className="small muted">Your own picture is for creators. Apply in the Workshop.</p>}
            {err && <p role="alert" className="small field-error">{err}</p>}
          </>
        )}
      </div>
    </div>
  );
}

/** Pan, zoom and turn the image under a fixed frame; the result is cropped to exactly that frame and returned as base64. */
function Cropper({ file, kind, onCancel, onApply }: { file: File; kind: Kind; onCancel: () => void; onApply: (data: string) => void }) {
  const spec = SPEC[kind];
  const [fw, fh] = spec.frame;
  const [url, setUrl] = useState("");
  const [size, setSize] = useState<[number, number] | null>(null);
  const [zoom, setZoom] = useState(1);
  const [turn, setTurn] = useState(0);
  const [pos, setPos] = useState<[number, number]>([0, 0]);
  const [busy, setBusy] = useState(false);
  const [bad, setBad] = useState(false);
  const drag = useRef<{ x: number; y: number; px: number; py: number } | null>(null);

  useEffect(() => {
    let live = true; // a stale run must not report a revoked address as a broken image
    const u = URL.createObjectURL(file);
    setUrl(u);
    const img = new Image();
    img.onload = () => live && setSize([img.naturalWidth, img.naturalHeight]);
    img.onerror = () => live && setBad(true);
    img.src = u;
    return () => { live = false; URL.revokeObjectURL(u); };
  }, [file]);

  const [iw, ih] = size ?? [1, 1];
  const [ew, eh] = turn % 2 ? [ih, iw] : [iw, ih];
  const s = Math.max(fw / ew, fh / eh) * zoom;
  const clamp = (p: [number, number]): [number, number] => {
    const mx = Math.max(0, (ew * s - fw) / 2);
    const my = Math.max(0, (eh * s - fh) / 2);
    return [Math.min(mx, Math.max(-mx, p[0])), Math.min(my, Math.max(-my, p[1]))];
  };
  const at = clamp(pos);
  useEffect(() => setPos((p) => clamp(p)), [zoom, turn, size]); // keep the frame covered after a zoom or turn

  const down = (e: PointerEvent) => { (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId); drag.current = { x: e.clientX, y: e.clientY, px: at[0], py: at[1] }; };
  const move = (e: PointerEvent) => { const d = drag.current; if (d) setPos(clamp([d.px + e.clientX - d.x, d.py + e.clientY - d.y])); };
  const up = () => { drag.current = null; };

  const apply = async () => {
    if (!size) return;
    setBusy(true);
    try {
      const bmp = await createImageBitmap(file);
      const [ow, oh] = spec.out;
      const k = ow / fw;
      const canvas = document.createElement("canvas");
      canvas.width = ow;
      canvas.height = oh;
      const ctx = canvas.getContext("2d");
      if (!ctx) throw new Error("no canvas");
      ctx.translate(ow / 2 + at[0] * k, oh / 2 + at[1] * k);
      ctx.rotate((turn * Math.PI) / 2);
      ctx.scale(s * k, s * k);
      ctx.drawImage(bmp, -iw / 2, -ih / 2);
      const encode = (type: string, q: number) => new Promise<Blob | null>((res) => canvas.toBlob(res, type, q));
      let type = "image/webp";
      for (let q = 0.9; q > 0.3; q -= 0.1) {
        let blob = await encode(type, q);
        // A web view that cannot write WebP hands back a PNG, whose size no quality lowers: when it is too large, the picture goes out as a JPEG.
        if (blob && blob.size > spec.max && blob.type === "image/png") { type = "image/jpeg"; blob = await encode(type, q); }
        if (blob && blob.size <= spec.max) {
          let bin = "";
          for (const b of new Uint8Array(await blob.arrayBuffer())) bin += String.fromCharCode(b);
          return onApply(btoa(bin));
        }
      }
      throw new Error("too_large");
    } catch {
      setBad(true);
      setBusy(false);
    }
  };

  if (bad) return <><h2>Edit image</h2><p role="alert" className="small field-error">That image could not be read. Try a PNG, JPEG or WebP.</p><div className="ie-foot"><button type="button" className="btn" onClick={onCancel}>Back</button></div></>;
  return (
    <>
      <h2>Edit image</h2>
      <div className="ie-crop" style={{ width: VIEW[0], height: VIEW[1] }} onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
        {url && size && <img src={url} alt="" draggable={false} style={{ width: iw, height: ih, transform: `translate(-50%, -50%) translate(${at[0]}px, ${at[1]}px) rotate(${turn * 90}deg) scale(${s})` }} />}
        <div className={`ie-frame${spec.round ? " round" : ""}`} style={{ width: fw, height: fh }} />
      </div>
      <div className="ie-tools">
        <label className="ie-zoom"><span className="muted small">Zoom</span><input type="range" min={1} max={4} step={0.01} value={zoom} aria-label="Zoom" onChange={(e) => setZoom(Number(e.target.value))} /></label>
        <button type="button" className="btn btn-ghost" aria-label="Turn right" onClick={() => setTurn((t) => (t + 1) % 4)}>↻</button>
      </div>
      <div className="ie-foot">
        <button type="button" className="linkish" onClick={() => { setZoom(1); setTurn(0); setPos([0, 0]); }}>Reset</button>
        <span className="grow" />
        <button type="button" className="btn btn-ghost" onClick={onCancel}>Cancel</button>
        <button type="button" className="btn btn-primary" disabled={busy || !size} onClick={() => void apply()}>Apply</button>
      </div>
    </>
  );
}
