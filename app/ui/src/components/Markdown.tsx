import { Component, type ReactNode } from "react";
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
    : host !== "youtube.com" ? "" : url.pathname === "/watch" ? url.searchParams.get("v") ?? "" : /^\/shorts\/([^/]+)$/.exec(url.pathname)?.[1] ?? "";
  const at = url.searchParams.get("t");
  return /^[\w-]{11}$/.test(id) ? `https://youtu.be/${id}${at && /^\d+s?$/.test(at) ? `?t=${at}` : ""}` : null;
}

/** The address, when a paragraph is nothing but one YouTube video. */
function videoIn(node: { children: { type: string; tagName?: string; properties?: { href?: unknown } }[] } | undefined): string | null {
  const [only, more] = node?.children ?? [];
  const href = !more && only?.tagName === "a" ? only.properties?.href : undefined;
  return typeof href === "string" ? videoAddress(href) : null;
}

/** Where a link really goes, when its words do not already say so. */
function elsewhere(href: string, words: string): string {
  let host = "";
  try { host = new URL(href).host; } catch { return ""; }
  const said = words.trim().replace(/^https:\/\//i, "").replace(/\/$/, "").toLowerCase();
  return said === href.slice(8).replace(/\/$/, "").toLowerCase() || said === host ? "" : host;
}

/** Marks piled up further than anyone writes. Each marker is one step for the expression, so it can't backtrack. */
const PILED = /(?:^|\n)(?:[ \t]*(?:>|[-*+]|\d{1,9}[.)])){24,}|\[{24,}/;

/**
 * Text that would freeze the page or use up its memory is shown as typed. A table pads every row out to the width of its
 * head, so its size is the widest line times all the lines.
 */
export function tooMuch(text: string): boolean {
  if (PILED.test(text)) return true;
  const lines = text.split("\n");
  const widest = lines.reduce((w, l) => Math.max(w, l.split("|").length - 1), 0);
  return widest > 1 && (widest > 30 || widest * lines.length > 4000);
}

/** A text nested so deeply that drawing it fails is shown as it was typed. */
class AsTyped extends Component<{ text: string; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() { return { failed: true }; }
  render() { return this.state.failed ? <p className="md-raw">{this.props.text}</p> : this.props.children; }
}

/**
 * A creator's words in Markdown. No HTML is interpreted, no picture is loaded from anywhere (screenshots are the reviewed
 * way to show one), and headings start below the page's own.
 */
export function Markdown({ text, top = 3 }: { text: string; top?: 3 | 4 | 5 }) {
  const backend = useBackend();
  const act = useApp((s) => s.act);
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
    a: ({ href, children }) => {
      if (!href) return <>{children}</>;
      const host = elsewhere(href, flat(children));
      return <><button type="button" className="linkish" title={href} onClick={() => void act(() => backend.system.openUrl(href))}>{children}</button>{host && <span className="md-host"> ({host})</span>}</>;
    },
  };
  return (
    <div className="md">
      {tooMuch(text) ? <p className="md-raw">{text}</p> : (
        <AsTyped key={text} text={text}>
          <ReactMarkdown remarkPlugins={[remarkGfm, remarkBreaks]} urlTransform={httpsOnly} components={components}>{text}</ReactMarkdown>
        </AsTyped>
      )}
    </div>
  );
}
