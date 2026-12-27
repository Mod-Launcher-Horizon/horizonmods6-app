import { useEffect, useRef, useState } from "react";
import { junkFiles } from "../lib/files";

/** Key files, whatever folder they are in. */
const KEY_FILE = /^(id_(rsa|dsa|ecdsa|ed25519)(_sk)?(\.pub)?|.+\.(pem|key|p12|pfx|ppk|kdbx|keystore|jks)|credentials?(\.[a-z0-9]+)?)$/i;
/** Notes and settings whose name says they are private. Only text-like files: a texture called "secret_cave.png" is the mod. */
const PRIVATE_WORD = /(^|[^a-z])(secrets?|passwords?|passwd|tokens?|private)([^a-z]|$)/i;
const TEXT_LIKE = /(\.(txt|md|json|env|ya?ml|ini|cfg|conf|toml|csv|log)|^[^.]+)$/i;

/** Source code of a plugin and the files that build it: players get the built .dll or .so. */
const SOURCE = /(\.(rs|c|cc|cpp|cxx|h|hh|hpp|hxx|cs|go|zig|asm|sln|csproj|vcxproj)|(^|\/)(cargo\.(toml|lock)|cmakelists\.txt|makefile))$/i;

/** What starts out left off: hidden files, the readme (not the licence, which has to travel with the files), source code, and anything that looks like a key, password or private
 *  note, so nothing private is shipped by accident. */
export function defaultLeftOut(files: string[]): string[] {
  return files.filter((f) => {
    const parts = f.split("/");
    const name = parts[parts.length - 1]!;
    return parts.some((s) => s.startsWith(".")) || /^readme(\.|$)/i.test(f) || SOURCE.test(f) || KEY_FILE.test(name) || (TEXT_LIKE.test(name) && PRIVATE_WORD.test(name));
  });
}

/** The shortest list that names the same files: a folder when everything below it is out, else single files. */
export function collapse(files: string[], out: Set<string>): string[] {
  const kids = new Map<string, string[]>();
  for (const f of files) {
    const parts = f.split("/");
    for (let i = 1; i < parts.length; i++) {
      const dir = parts.slice(0, i).join("/");
      kids.set(dir, [...(kids.get(dir) ?? []), f]);
    }
  }
  const dirOut = (d: string) => (kids.get(d) ?? []).every((f) => out.has(f));
  const result: string[] = [];
  for (const f of files) {
    if (!out.has(f)) continue;
    const parts = f.split("/");
    let top = -1;
    for (let i = 1; i < parts.length; i++) if (dirOut(parts.slice(0, i).join("/"))) { top = i; break; }
    result.push(top > 0 ? parts.slice(0, top).join("/") + "/" : f);
  }
  return [...new Set(result)];
}

type Node = { name: string; path: string; dirs: Map<string, Node>; files: string[] };
function tree(files: string[]): Node {
  const root: Node = { name: "", path: "", dirs: new Map(), files: [] };
  for (const f of files) {
    const parts = f.split("/");
    let at = root;
    for (let i = 0; i < parts.length - 1; i++) {
      const path = parts.slice(0, i + 1).join("/");
      if (!at.dirs.has(parts[i]!)) at.dirs.set(parts[i]!, { name: parts[i]!, path, dirs: new Map(), files: [] });
      at = at.dirs.get(parts[i]!)!;
    }
    at.files.push(f);
  }
  return root;
}
const below = (n: Node): string[] => [...n.files, ...[...n.dirs.values()].flatMap(below)];

function Folder({ node, out, set }: { node: Node; out: Set<string>; set(paths: string[], leftOut: boolean): void }) {
  const [open, setOpen] = useState(false);
  const all = below(node);
  const n = all.filter((f) => out.has(f)).length;
  const box = useRef<HTMLInputElement>(null);
  useEffect(() => { if (box.current) box.current.indeterminate = n > 0 && n < all.length; }, [n, all.length]);
  return (
    <li>
      <div className="fp-row">
        <button type="button" className="fp-twist" aria-expanded={open} aria-label={`${open ? "Close" : "Open"} ${node.path}`} onClick={() => setOpen(!open)}>{open ? "▾" : "▸"}</button>
        <label className="check"><input ref={box} type="checkbox" checked={n < all.length} aria-label={`Include ${node.path}/`} onChange={(e) => set(all, !e.target.checked)} /> <span className="mono">{node.name}/</span></label>
        <span className="muted small">{all.length - n} of {all.length}</span>
      </div>
      {open && <Items node={node} out={out} set={set} />}
    </li>
  );
}

function Items({ node, out, set }: { node: Node; out: Set<string>; set(paths: string[], leftOut: boolean): void }) {
  return (
    <ul className="fp-list">
      {[...node.dirs.values()].sort((a, b) => a.name.localeCompare(b.name)).map((d) => <Folder key={d.path} node={d} out={out} set={set} />)}
      {[...node.files].sort().map((f) => (
        <li key={f} className="fp-row"><label className="check"><input type="checkbox" checked={!out.has(f)} aria-label={`Include ${f}`} onChange={(e) => set([f], !e.target.checked)} /> <span className="mono">{f.split("/").pop()}</span></label></li>
      ))}
    </ul>
  );
}

/** The files of the chosen folder as a tree with a box on each file and folder: ticked goes into the pack. `out` holds the files left out. */
export function FilePicker({ files, out, onChange }: { files: string[]; out: Set<string>; onChange(next: Set<string>): void }) {
  const root = tree(files);
  const set = (paths: string[], leftOut: boolean) => {
    const next = new Set(out);
    for (const p of paths) (leftOut ? next.add(p) : next.delete(p));
    onChange(next);
  };
  const kept = files.length - files.filter((f) => out.has(f)).length;
  return (
    <details className="fp">
      <summary>Choose the files that go into the pack <span className="muted small">{kept} of {files.length}</span></summary>
      <p className="ws-hint">Tick what belongs to the mod. A repository also holds source code, notes and tool settings that players do not need. Hidden files, the readme and licence, source code, and anything named like a key, password or private note start out left off. Everyone who installs the mod gets every ticked file.</p>
      <div className="toolbar">
        <button type="button" className="btn btn-s btn-ghost" onClick={() => onChange(new Set())}>Include all</button>
        <button type="button" className="btn btn-s btn-ghost" onClick={() => onChange(new Set([...defaultLeftOut(files), ...junkFiles(files)]))}>Back to the suggestion</button>
      </div>
      <Items node={root} out={out} set={set} />
    </details>
  );
}
