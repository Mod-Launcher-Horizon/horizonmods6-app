import { Component, type ReactNode } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkBreaks from "remark-breaks";
import remarkGfm from "remark-gfm";
import { useApp, useBackend } from "../state/store";

/** Only whole https addresses become links: nothing relative, no other scheme. */
const httpsOnly = (url: string) => (/^https:\/\/[^\s]+$/i.test(url) ? url : "");

const flat = (n: ReactNode): string => (typeof n === "string" ? n : Array.isArray(n) ? n.map(flat).join("") : "");

const VIDEO = /^https:\/\/(?:www\.youtube\.com\/watch\?v=|youtu\.be\/)[\w-]{11}(?:[?&]t=\d+s?)?$/;

/** The address, when a paragraph is nothing but one YouTube video. */
function videoIn(node: { children: { type: string; tagName?: string; properties?: { href?: unknown } }[] } | undefined): string | null {
  const [only, more] = node?.children ?? [];
  const href = !more && only?.tagName === "a" ? only.properties?.href : undefined;
  return typeof href === "string" && VIDEO.test(href) ? href : null;
}

/** Where a link really goes, when its words do not already say so. */
function elsewhere(href: string, words: string): string {
  let host = "";
  try { host = new URL(href).host; } catch { return ""; }
  const said = words.trim().replace(/^https:\/\//i, "").replace(/\/$/, "").toLowerCase();
  return said === href.slice(8).replace(/\/$/, "").toLowerCase() || said === host ? "" : host;
}

/** Marks piled up further than anyone writes: reading them would freeze the page, so such a text is shown as typed. */
const PILED = /(?:^|\n)(?:[ \t]{0,3}(?:>|[-*+]|\d{1,9}[.)])[ \t]*){24,}|\[{24,}/;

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
      {PILED.test(text) ? <p className="md-raw">{text}</p> : (
        <AsTyped key={text} text={text}>
          <ReactMarkdown remarkPlugins={[remarkGfm, remarkBreaks]} urlTransform={httpsOnly} components={components}>{text}</ReactMarkdown>
        </AsTyped>
      )}
    </div>
  );
}
