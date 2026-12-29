import { useState } from "react";
import type { RepoRef } from "../ipc/contract";
import { useApp, useBackend } from "../state/store";
import { FEATURE_TEXT, PERMISSION_TEXT } from "./WhatItDoes";

type Json = Record<string, unknown>;
type Output = { file: string; sha256: string };
const obj = (v: unknown): Json => (typeof v === "object" && v !== null && !Array.isArray(v) ? (v as Json) : {});
const list = <T,>(v: unknown): T[] => (Array.isArray(v) ? (v as T[]) : []);
const text = (v: unknown) => (typeof v === "string" ? v : "");
const HOST = { github: "https://github.com/", gitlab: "https://gitlab.com/", codeberg: "https://codeberg.org/", radicle: "" } as const;

/** Files of a pack the game can load as a plugin. */
export const isProgram = (f: string) => /\.(dll|so|asi)$/i.test(f);
export const entriesOf = (json: Json | null) => list<unknown>(json?.entry).map((e) => text(obj(e).file)).filter(Boolean);
/** Whether the server's rules for code apply: it says what it does, and either shows its source or is marked closed. */
export const hasCode = (json: Json | null) => !!json && (json.class === "plugin" || json.class === "hook" || entriesOf(json).length > 0 || json.launch !== undefined);

/** The programs a pack lists, with the hash each has right now. The launcher program of a hook counts too. */
export async function withOutputs(json: Json, hash: (file: string) => Promise<string>): Promise<Json> {
  const files = [...new Set([...entriesOf(json), text(obj(json.launch).exe)].filter(Boolean))];
  const { build, ...source } = obj(json.source);
  if (files.length === 0) return json.source === undefined ? json : { ...json, source };
  const outputs: Output[] = [];
  for (const file of files) outputs.push({ file, sha256: await hash(file) });
  return { ...json, source: { ...source, build: { toolchain: "", command: "", reproducible: false, ...obj(build), outputs } } };
}

/**
 * What a mod with a program in it has to say about itself (pack.json schema 2): which files the game loads and what they do.
 * Publishing the source is the creator's choice; with it, where it is and how it was built. The hashes are worked out by the app.
 */
export function CodeFields({ json, files, folder, repo, place, err, onChange }: {
  json: Json; files: string[]; folder: string; repo: RepoRef | null; place(file: string): { src: string; dest: string }[]; err(path: string): string | undefined; onChange(json: Json): void;
}) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  const [busy, setBusy] = useState(false);
  const chosen = entriesOf(json);
  const programs = [...new Set([...files.filter(isProgram), ...chosen])];
  const source = obj(json.source), build = obj(source.build);
  const perms = list<string>(json.permissions);
  const hash = (f: string) => backend.system.fileHash(`${folder}/${f}`).then((h) => h.sha256);
  /** Schema 2 without a source: the creator keeps the code to themselves. */
  const closed = json.schema === 2 && json.source === undefined;
  const close = () => {
    const { source: _source, ...rest } = json;
    onChange({ ...rest, schema: 2 });
  };

  const complete = async (next: Json) => {
    setBusy(true);
    const done = await act(async () => {
      if (closed && next.source === undefined) return next;
      const src = obj(next.source);
      const commit = text(src.commit) || (await backend.workshop.pushedCommits(folder).then((c) => c[0]?.sha ?? "", () => ""));
      const from = text(src.repo) || (repo ? HOST[repo.kind] + repo.name : "");
      return withOutputs({ ...next, schema: 2, source: { ...src, repo: from, commit } }, hash);
    });
    setBusy(false);
    if (done) onChange(done);
  };
  const toggle = (file: string, on: boolean) => {
    const rest = list<unknown>(json.entry).filter((e) => text(obj(e).file) !== file);
    const placed = list<{ src: string; dest: string | null }>(json.place);
    const covered = placed.some((p) => p.dest !== null && (p.src === file || file.startsWith(p.src.endsWith("/") ? p.src : `${p.src}/`)));
    void complete({
      ...json, entry: on ? [...rest, { file, kind: /\.asi$/i.test(file) ? "asi" : "pulse" }] : rest,
      ...(on && !covered ? { place: [...placed, ...place(file)] } : {}),
    });
  };
  const setSource = (k: string, v: string) => onChange({ ...json, source: { ...source, [k]: v } });
  const setBuild = (change: Json) => {
    const next: Json = { ...build, ...change };
    for (const k of Object.keys(next)) if (next[k] === undefined) delete next[k];
    onChange({ ...json, source: { ...source, build: next } });
  };
  const setPerm = (p: string, on: boolean) => {
    const permissions = on ? [...perms, p] : perms.filter((x) => x !== p);
    const { menu: _menu, ...features } = obj(json.features);
    onChange({ ...json, schema: 2, permissions, features: permissions.includes("menu") ? { ...features, menu: true } : features });
  };
  const setFeature = (f: string, on: boolean) => {
    const { [f]: _old, ...rest } = obj(json.features);
    onChange({ ...json, schema: 2, features: on ? { ...rest, [f]: true } : rest });
  };
  const line = (label: string, path: string, hint: string, value: string, set: (v: string) => void, placeholder = "") => {
    const e = err(path);
    return (
      <div className="ws-fld"><label className="field">{label}<input className="input" value={value} placeholder={placeholder} spellCheck={false} aria-invalid={!!e} aria-describedby={`ws-${path}`} onChange={(ev) => set(ev.target.value)} /></label>
        <span id={`ws-${path}`} className={e ? "ws-hint ws-err" : "ws-hint"}>{e ?? hint}</span></div>
    );
  };

  return (
    <fieldset className="ws-code" disabled={busy}>
      <legend>Code in this mod</legend>
      <p className="ws-help">Say which files the game loads and what they do. You choose whether to publish the source; players see it if you keep it private.</p>
      <div className="ws-fld">
        <strong className="small">Files the game loads</strong>
        {programs.length === 0 ? <p className="ws-hint">No .dll, .so or .asi file in this folder. Build the plugin, copy it here and choose the folder again.</p> : (
          <div className="ws-chips">{programs.map((f) => <label key={f} className="ws-chip mono"><input type="checkbox" checked={chosen.includes(f)} onChange={(e) => toggle(f, e.target.checked)} /> {f}</label>)}</div>
        )}
        {err("entry") && <span className="ws-hint ws-err">{err("entry")}</span>}
      </div>
      {json.class === "hook" && <p className="ws-hint">A hook also needs <span className="mono">launch</span> or <span className="mono">provides</span>. They are under More, below.</p>}
      {json.schema !== 2 ? (
        <div className="note note-warn"><strong>pack.json says nothing about the code yet,</strong> so the server can refuse this version.{" "}
          <button type="button" className="btn btn-s" onClick={() => void complete(json)}>Publish the source</button>{" "}
          <button type="button" className="btn btn-s btn-ghost" onClick={close}>Keep the source private</button></div>
      ) : (
        <>
          <div className="ws-fld">
            <strong className="small">What the code does</strong>
            <div className="ws-chips">{Object.entries(PERMISSION_TEXT).map(([p, label]) => <label key={p} className="ws-chip"><input type="checkbox" checked={perms.includes(p)} onChange={(e) => setPerm(p, e.target.checked)} /> {label}</label>)}
              {Object.entries(FEATURE_TEXT).filter(([f]) => f !== "menu").map(([f, label]) => <label key={f} className="ws-chip"><input type="checkbox" checked={obj(json.features)[f] === true} onChange={(e) => setFeature(f, e.target.checked)} /> {label}</label>)}</div>
            {obj(json.features).network === true && <span className="ws-hint">Say in the changelog what the mod connects to and why. Reviewers look at this closely.</span>}
            <span className={err("permissions") ? "ws-hint ws-err" : "ws-hint"}>{err("permissions") ?? "Players see this before they install the mod."}</span>
          </div>
          <label className="ws-chip"><input type="checkbox" checked={!closed} onChange={(e) => (e.target.checked ? void complete({ ...json, source: {} }) : close())} /> Publish the source code</label>
          {closed ? <p className="ws-hint">Players are told that the source of this mod is not published.</p> : <>
          <div className="form-grid">
            {line("Source repository", "source.repo", "Public, on GitHub, GitLab, Codeberg or Radicle.", text(source.repo), (v) => setSource("repo", v.trim()), "https://github.com/you/your-mod")}
            {line("Commit it was built from", "source.commit", "The full id. Your latest pushed commit is filled in; change it if you built another one.", text(source.commit), (v) => setSource("commit", v.trim().toLowerCase()))}
            {line("Tools", "source.build.toolchain", "The compiler or SDK and its version.", text(build.toolchain), (v) => setBuild({ toolchain: v }), "MSVC 19.42")}
            {line("Build command", "source.build.command", "What you ran to build it.", text(build.command), (v) => setBuild({ command: v }), "cmake --build build --config Release")}
          </div>
          <label className="ws-chip"><input type="checkbox" checked={build.reproducible === true} onChange={(e) => setBuild({ reproducible: e.target.checked })} /> Building this commit again gives exactly the same file</label>
          {build.reproducible !== true && line("GitHub Actions workflow that built it", "source.build.workflow", "Needed when a second build differs: the workflow must publish a GitHub attestation of the file.", text(build.workflow),
            (v) => setBuild(v.trim() ? { workflow: v.trim(), attestation: "github" } : { workflow: undefined, attestation: undefined }), ".github/workflows/release.yml")}
          {err("source.build") && <span className="ws-hint ws-err">{err("source.build")}</span>}
          </>}
        </>
      )}
    </fieldset>
  );
}
