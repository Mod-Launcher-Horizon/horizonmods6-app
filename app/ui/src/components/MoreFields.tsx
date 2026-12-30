import type { ReactNode } from "react";

type Json = Record<string, unknown>;
const text = (v: unknown) => (typeof v === "string" ? v : "");
const rows = (v: unknown): Json[] => (Array.isArray(v) ? v.map((x) => (typeof x === "object" && x !== null && !Array.isArray(x) ? (x as Json) : {})) : []);
/** A name a setting can have in pack.json, made from its label. */
export const settingKey = (label: string) => label.toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^[_0-9]+/, "").slice(0, 32).replace(/_$/, "");

/** One list of pack.json: a row per entry, a button to add one and one to take each out. */
function Rows({ title, hint, add, error, items, blank, name, onChange, children }: {
  title: string; hint: string; add: string; error?: string | undefined; items: Json[]; blank: Json; /** What a row is called for a screen reader. */ name: string;
  onChange(items: Json[]): void; children(row: Json, set: (change: Json) => void, label: (what: string) => string): ReactNode;
}) {
  const put = (n: number, change: Json) => onChange(items.map((r, i) => {
    if (i !== n) return r;
    const next = { ...r, ...change };
    for (const k of Object.keys(next)) if (next[k] === undefined) delete next[k];
    return next;
  }));
  return (
    <fieldset className="ws-fld ws-rows">
      <legend>{title}</legend>
      <span className={error ? "ws-hint ws-err" : "ws-hint"}>{error ?? hint}</span>
      {items.map((r, n) => (
        <div key={n} className="ws-rowitem" role="group" aria-label={`${name} ${n + 1}`}>
          {children(r, (c) => put(n, c), (what) => `${name} ${n + 1}: ${what}`)}
          <button type="button" className="btn btn-s btn-ghost" aria-label={`Remove ${name.toLowerCase()} ${n + 1}`} onClick={() => onChange(items.filter((_, i) => i !== n))}>Remove</button>
        </div>
      ))}
      <span><button type="button" className="btn btn-s" onClick={() => onChange([...items, blank])}>{add}</button></span>
    </fieldset>
  );
}

const input = (label: string, value: string, set: (v: string) => void, placeholder: string) => (
  <input className="input" aria-label={label} placeholder={placeholder} value={value} onChange={(e) => set(e.target.value)} />
);

/** What the mod needs from outside HorizonMods. */
export function ExternalFields({ json, err, onChange }: { json: Json; err(path: string): string | undefined; onChange(json: Json): void }) {
  const set = (k: string, v: unknown) => {
    const next = { ...json, [k]: v };
    if (v === undefined) delete next[k];
    onChange(next);
  };
  return (
        <Rows title="What players need from elsewhere" hint="Something your mod needs that is not on HorizonMods, like a script extender. Players get the link and are told it is not checked. A mod that is on HorizonMods goes under From HorizonMods above." add="Add a requirement" name="Requirement" error={err("externalNeeds")}
          items={rows(json.externalNeeds)} blank={{ name: "", url: "" }} onChange={(e) => (e.length ? onChange({ ...json, schema: 2, externalNeeds: e }) : set("externalNeeds", undefined))}>
          {(e, put, label) => <>
            {input(label("name"), text(e.name), (v) => put({ name: v }), "Name, like VISE")}
            {input(label("address"), text(e.url), (v) => put({ url: v }), "https://github.com/… (or GitLab, Codeberg, Radicle, git.gtahub.st)")}
            {input(label("version"), text(e.version), (v) => put({ version: v || undefined }), "Version (optional)")}
            {input(label("note"), text(e.note), (v) => put({ note: v || undefined }), "Where to put it (optional)")}
          </>}
        </Rows>
  );
}

/** The parts of pack.json most mods do without: settings players can change, more people, other people's work, a loader's start. */
export function MoreFields({ json, locked, err, onChange }: { json: Json; /** The mod has code whose source is not named yet: `reuses` needs that first. */ locked: boolean; err(path: string): string | undefined; onChange(json: Json): void }) {
  const set = (k: string, v: unknown) => {
    const next = { ...json, [k]: v };
    if (v === undefined || (Array.isArray(v) && v.length === 0)) delete next[k];
    onChange(next);
  };
  const credits = rows(json.credits);
  const person = credits.slice(1).map((_, i) => err(`credits.${i + 1}`)).find(Boolean);
  const launch = rows([json.launch])[0]!;
  const provides = Array.isArray(json.provides) ? json.provides : [];
  const kindOf = (kind: string): Json => (kind === "toggle" ? { kind, default: true, min: undefined, max: undefined, choices: undefined }
    : kind === "number" ? { kind, default: 0, min: 0, max: 100, choices: undefined } : { kind, choices: ["low", "high"], default: "low", min: undefined, max: undefined });
  return (
    <div className="stack">
        <Rows title="Settings players can change" hint="Shown in the Garage under your mod. Your mod's code has to read them." add="Add a setting" name="Setting" error={err("tunables")}
          items={rows(json.tunables)} blank={{ key: "", label: "", kind: "toggle", default: true }} onChange={(t) => set("tunables", t)}>
          {(t, put, label) => {
            const auto = text(t.key) === settingKey(text(t.label));
            const number = (k: "default" | "min" | "max", what: string) => <label className="small">{what} <input className="input ws-num" type="number" step="any" aria-label={label(what)} value={typeof t[k] === "number" ? t[k] : ""} onChange={(e) => put({ [k]: e.target.value === "" ? null : Number(e.target.value) })} /></label>;
            const choices = Array.isArray(t.choices) ? t.choices.map(text) : [];
            return (
              <>
                {input(label("name"), text(t.label), (v) => put({ label: v, ...(auto ? { key: settingKey(v) } : {}) }), "Name, like Fog strength")}
                {input(label("key"), text(t.key), (v) => put({ key: v }), "key, like fog_strength")}
                <select aria-label={label("kind")} value={text(t.kind)} onChange={(e) => put(kindOf(e.target.value))}><option value="toggle">On or off</option><option value="number">Number</option><option value="choice">List</option></select>
                {t.kind === "toggle" && <label className="small"><input type="checkbox" checked={t.default === true} onChange={(e) => put({ default: e.target.checked })} /> on at first</label>}
                {t.kind === "number" && <>{number("min", "from")}{number("max", "to")}{number("default", "at first")}</>}
                {t.kind === "choice" && <>
                  <input key={n(choices)} className="input" aria-label={label("choices")} placeholder="low, medium, high" defaultValue={choices.join(", ")}
                    onBlur={(e) => { const c = [...new Set(e.target.value.split(",").map((x) => x.trim()).filter(Boolean))]; put({ choices: c, ...(c.includes(text(t.default)) ? {} : { default: c[0] ?? "" }) }); }} />
                  <label className="small">at first <select aria-label={label("at first")} value={text(t.default)} onChange={(e) => put({ default: e.target.value })}>{choices.map((c) => <option key={c}>{c}</option>)}</select></label></>}
              </>
            );
          }}
        </Rows>
        <Rows title="More people to credit" hint="Everyone besides the author who worked on this mod." add="Add a person" name="Person" error={person} items={credits.slice(1)} blank={{ who: "", role: "" }}
          onChange={(more) => set("credits", [...credits.slice(0, 1), ...more])}>
          {(c, put, label) => <>
            {input(label("name"), text(c.who), (v) => put({ who: v }), "Name")}
            {input(label("role"), text(c.role), (v) => put({ role: v }), "What they did, like textures")}
            {input(label("link"), text(c.link), (v) => put({ link: v || undefined }), "https:// link (optional)")}
          </>}
        </Rows>
        {locked ? <p className="ws-hint">To name other people&apos;s work in this mod, first choose Publish the source or Keep the source private in the Code section.</p> : (
          <Rows title="Work by others in this mod" hint="Anything you did not make: models, textures, code. Players and reviewers see where it comes from." add="Add a work" name="Work" error={err("reuses")}
            items={rows(json.reuses)} blank={{ name: "", url: "", author: "", licence: "" }} onChange={(r) => (r.length ? onChange({ ...json, schema: 2, reuses: r }) : set("reuses", undefined))}>
            {(r, put, label) => <>
              {input(label("name"), text(r.name), (v) => put({ name: v }), "Name of the work")}
              {input(label("author"), text(r.author), (v) => put({ author: v }), "Who made it")}
              {input(label("address"), text(r.url), (v) => put({ url: v }), "https:// where it is from")}
              {input(label("licence"), text(r.licence), (v) => put({ licence: v }), "Its licence, like CC-BY-4.0")}
              {input(label("permission"), text(r.permission), (v) => put({ permission: v || undefined }), "https:// permission (if the licence needs one)")}
              <label className="small"><input type="checkbox" checked={r.modified === true} onChange={(e) => put({ modified: e.target.checked || undefined })} /> I changed it</label>
            </>}
          </Rows>
        )}
        {json.class === "hook" && (
          <fieldset className="ws-fld ws-rows">
            <legend>How this mod loader starts</legend>
            <span className={err("launch") ?? err("provides") ? "ws-hint ws-err" : "ws-hint"}>{err("launch") ?? err("provides") ?? "Give the program that starts the game, or tick what other mods get from it."}</span>
            <div className="ws-rowitem">
              {input("Program that starts the game", text(launch.exe), (exe) => set("launch", exe ? { ...launch, exe } : undefined), "loader.exe, as in the pack")}
              {text(launch.exe) !== "" && input("Arguments", (Array.isArray(launch.args) ? launch.args : []).join(" "), (a) => set("launch", { ...launch, args: a === "" ? [] : a.split(" ") }), "arguments, separated by spaces")}
            </div>
            <div className="ws-chips">{[["pulse-1", "Loads plugins (.dll)"], ["asi-loader", "Loads .asi files"]].map(([id, label]) => (
              <label key={id} className="ws-chip"><input type="checkbox" checked={provides.includes(id)} onChange={(e) => { const p = e.target.checked ? [...provides, id] : provides.filter((x) => x !== id); if (p.length) onChange({ ...json, schema: 2, provides: p }); else set("provides", undefined); }} /> {label}</label>
            ))}</div>
          </fieldset>
        )}
    </div>
  );
}
/** Remounts the choices box when the list changes from outside. */
const n = (choices: string[]) => choices.join("\u0000");
