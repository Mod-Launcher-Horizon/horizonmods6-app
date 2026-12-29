import { useId, useRef, useState } from "react";
import { Markdown } from "./Markdown";

/** What each button puts around the selected words, or in front of the line. */
const MARKS: { label: string; before: string; after: string; line?: boolean }[] = [
  { label: "Bold", before: "**", after: "**" },
  { label: "Heading", before: "## ", after: "", line: true },
  { label: "List", before: "- ", after: "", line: true },
  { label: "Link", before: "[", after: "](https://)" },
];

/** A Markdown field with a preview of what players will see. */
export function PageEditor({ label, value, onChange, rows = 12, hideLabel }: { label: string; value: string; onChange(v: string): void; rows?: number; hideLabel?: boolean }) {
  const [preview, setPreview] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);
  const id = useId();
  const put = ({ label: kind, before, after, line }: (typeof MARKS)[number]) => {
    const el = box.current;
    if (!el) return;
    const from = line ? (el.selectionStart === 0 ? 0 : value.lastIndexOf("\n", el.selectionStart - 1) + 1) : el.selectionStart;
    // a selection that ends with the line break does not reach into the next line
    const last = el.selectionEnd > el.selectionStart && value[el.selectionEnd - 1] === "\n" ? el.selectionEnd - 1 : el.selectionEnd;
    const end = line ? value.indexOf("\n", last) : el.selectionEnd;
    const to = end < 0 ? value.length : end;
    const picked = value.slice(from, to);
    // every chosen line gets the mark once: pressing Heading again does not pile them up
    const marked = line ? picked.split("\n").map((l, _, all) => (all.length > 1 && !l.trim() ? l : before + (kind === "Heading" ? l.replace(/^#{1,6}\s+/, "") : l.startsWith(before) ? l.slice(before.length) : l))).join("\n") : before + picked + after;
    const next = value.slice(0, from) + marked + value.slice(to);
    if (next.length > 20000) return;
    onChange(next);
    const at: [number, number] = line ? [from + marked.length, from + marked.length] : [from + before.length, to + before.length];
    requestAnimationFrame(() => { el.focus(); el.setSelectionRange(...at); });
  };
  return (
    <div className="pe">
      <label className={hideLabel ? "sr-only" : "pe-label"} htmlFor={id}>{label}</label>
      <div className="pe-bar">
        <div role="group" aria-label={`${label}: view`}>
          {[false, true].map((p) => <button key={String(p)} type="button" className={preview === p ? "btn btn-s btn-ghost on" : "btn btn-s btn-ghost"} aria-pressed={preview === p} onClick={() => setPreview(p)}>{p ? "Preview" : "Write"}</button>)}
        </div>
        {!preview && <div role="group" aria-label={`${label}: formatting`}>
          {MARKS.map((m) => <button key={m.label} type="button" className="btn btn-s btn-ghost" onClick={() => put(m)}>{m.label}</button>)}
        </div>}
      </div>
      <textarea id={id} ref={box} className="input" rows={rows} maxLength={20000} value={value} onChange={(e) => onChange(e.target.value)} hidden={preview} />
      {preview && <div className="pe-preview">{value.trim() ? <Markdown text={value} top={4} /> : <p className="muted small">Nothing to show yet.</p>}</div>}
    </div>
  );
}
