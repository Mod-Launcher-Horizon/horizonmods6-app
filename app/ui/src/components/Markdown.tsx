import { Component, type ReactNode, useId } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkBreaks from "remark-breaks";
import remarkGfm from "remark-gfm";
import { useApp, useBackend } from "../state/store";

/** Only whole https addresses become links: nothing relative, no other scheme. */
const httpsOnly = (url: string) => (/^https:\/\/[^\s]+$/i.test(url) ? url : "");

const flat = (n: ReactNode): string => (typeof n === "string" ? n : Array.isArray(n) ? n.map(flat).join("") : "");

/** The address of a video in the one short form, for every way YouTube hands it out; null for anything else. */
export function videoAddress(raw: string): string | null {
  let url: URL;
  try { url = new URL(raw.trim()); } catch { return null; }
  if (url.protocol !== "https:" || url.port || url.username || url.password) return null;
  const host = url.hostname.replace(/^(www|m)\./, "");
  const id = host === "youtu.be" ? url.pathname.slice(1)
    : host !== "youtube.com" ? "" : url.pathname === "/watch" ? url.searchParams.get("v") ?? "" : /^\/(?:shorts|live)\/([^/]+)$/.exec(url.pathname)?.[1] ?? "";
  // a start time comes as seconds or as 1h2m3s
  const t = /^(?:(\d+)h)?(?:(\d+)m)?(?:(\d+)s?)?$/.exec(url.searchParams.get("t") ?? "");
  const at = t ? Number(t[1] ?? 0) * 3600 + Number(t[2] ?? 0) * 60 + Number(t[3] ?? 0) : 0;
  return /^[\w-]{11}$/.test(id) ? `https://youtu.be/${id}${at ? `?t=${at}` : ""}` : null;
}

/** The address, when a paragraph is nothing but one YouTube video. */
function videoIn(node: { children: { type: string; tagName?: string; properties?: { href?: unknown } }[] } | undefined): string | null {
  const [only, more] = node?.children ?? [];
  const href = !more && only?.tagName === "a" ? only.properties?.href : undefined;
  // a link with words of its own keeps them: only a bare address becomes the video line
  const words = (only as { children?: { value?: string }[] } | undefined)?.children?.map((x) => x.value ?? "").join("");
  return typeof href === "string" && words === href ? videoAddress(href) : null;
}

/** Where a link really goes, when its words do not already say so. */
function elsewhere(href: string, words: string): string {
  let host = "";
  try {
    const url = new URL(href);
    host = url.host;
    // "https://github.com@elsewhere" reads as github and is not: always say where that goes
    if (url.username || url.password) return host;
  } catch { return ""; }
  const said = words.trim().replace(/^https:\/\//i, "").replace(/\/$/, "").toLowerCase();
  return said === href.slice(8).replace(/\/$/, "").toLowerCase() || said === host ? "" : host;
}

/** One kind of line ending and no byte order mark: the checks below must see the lines the parser sees. */
export const plainLines = (text: string) => text.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n").replace(TURNING, "");

/** Marks that turn the reading direction round: they make words read as others. */
const TURNING = /[\u202A-\u202E\u2066-\u2069]/g;

type Piece = { value?: string; alt?: string | null; children?: Piece[] };
/** Takes them out of the words once they are parsed: only then is it known which were written as a character reference. */
const noTurning = () => (tree: Piece) => {
  for (const todo = [tree]; todo.length;) {
    const n = todo.pop()!;
    if (n.value) n.value = n.value.replace(TURNING, "");
    if (n.alt) n.alt = n.alt.replace(TURNING, "");
    if (n.children) todo.push(...n.children);
  }
};

/**
 * List or quote markers piled up further than anyone writes, anywhere in a line: a footnote or definition can start a list in
 * the middle of one. A list marker counts only with a space after it, so a rule of dashes does not. Each step consumes its
 * marker, so the expression can't backtrack.
 */
const PILED = /(?:(?:[-*+]|\d{1,9}[.)])[ \t]+|>[ \t]*){24,}|\[{24,}/;

/** Runs of emphasis marks: reading them nested takes seconds in the thousands, and nobody writes hundreds. */
const MAX_MARK_RUNS = 800;

/**
 * Text that would freeze the page or use up its memory is shown as typed. A table pads every row out to the width of its
 * head, so its size is the widest line times all the lines.
 */
export function tooMuch(raw: string): boolean {
  const text = plainLines(raw);
  if (PILED.test(text) || (text.match(/\*+|_+|~+/g)?.length ?? 0) > MAX_MARK_RUNS) return true;
  const lines = text.split("\n");
  const widest = lines.reduce((w, l) => Math.max(w, l.split("|").length - 1), 0);
  return widest > 1 && (widest > 30 || widest * lines.length > 4000);
}

const asTyped = (text: string) => plainLines(text).replace(/\n{3,}/g, "\n\n");

/** A text nested so deeply that drawing it fails is shown as it was typed. */
class AsTyped extends Component<{ text: string; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() { return { failed: true }; }
  render() { return this.state.failed ? <p className="md-raw">{asTyped(this.props.text)}</p> : this.props.children; }
}

/**
 * A creator's words in Markdown. No HTML is interpreted, no picture is loaded from anywhere (screenshots are the reviewed
 * way to show one), and headings start below the page's own.
 */
export function Markdown({ text, top = 3 }: { text: string; top?: 3 | 4 | 5 }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
  // two texts on one page must not share the ids of their footnotes
  const clobberPrefix = `md${useId().replace(/\W/g, "")}-`;
  const H1 = `h${top}` as "h3", H2 = `h${Math.min(top + 1, 6)}` as "h4";
  const components: Components = {
    h1: ({ children }) => <H1>{children}</H1>, h2: ({ children }) => <H1>{children}</H1>,
    h3: ({ children }) => <H2>{children}</H2>, h4: ({ children }) => <H2>{children}</H2>, h5: ({ children }) => <H2>{children}</H2>, h6: ({ children }) => <H2>{children}</H2>,
    img: ({ alt }) => <>{alt}</>,
    p: ({ node, children }) => {
      const video = videoIn(node);
      return <p>{video ? <button type="button" className="md-video linkish" title={video} onClick={() => void act(() => backend.system.openUrl(video))}>▶ Watch the video on YouTube</button> : children}</p>;
    },
    table: ({ children }) => <div className="md-table"><table>{children}</table></div>,
    a: ({ href, children, node }) => {
      // the way back from a footnote leads nowhere without its link
      if (node?.properties && "dataFootnoteBackref" in node.properties) return null;
      if (!href) return <>{children}</>;
      const host = elsewhere(href, flat(children));
      return <><button type="button" className="linkish" title={href} onClick={() => void act(() => backend.system.openUrl(href))}>{children}</button>{host && <span className="md-host"> ({host.length > 60 ? `…${host.slice(-60)}` : host})</span>}</>;
    },
  };
  return (
    <div className="md">
      {tooMuch(text) ? <p className="md-raw">{asTyped(text)}</p> : (
        <AsTyped key={text} text={text}>
          <ReactMarkdown remarkPlugins={[remarkGfm, remarkBreaks, noTurning]} urlTransform={httpsOnly} components={components} remarkRehypeOptions={{ clobberPrefix, footnoteLabel: "Notes" }}>{plainLines(text)}</ReactMarkdown>
        </AsTyped>
      )}
    </div>
  );
}
