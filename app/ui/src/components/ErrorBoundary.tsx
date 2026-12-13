import { Component, type ReactNode } from "react";
import { issueUrl } from "../lib/issue";
import { useBackend } from "../state/store";

function SendIssue({ error }: { error: Error }) {
  const backend = useBackend();
  return (
    <button type="button" className="btn btn-primary" onClick={() => void backend.system.openUrl(issueUrl(error, window.location.hash || "/"))}>Send issue</button>
  );
}

/** A screen that throws while drawing shows what went wrong instead of an empty window. */
export class ErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) { return { error }; }
  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <div className="page" role="alert">
        <h1>This screen could not be shown</h1>
        <p className="muted">Something went wrong while drawing it. The rest of the app still works: pick another tab, or try again.</p>
        <pre className="mono small crash">{error.stack ?? error.message}</pre>
        <p className="small muted">Send issue opens a prefilled report on GitHub. You read it and press submit yourself; it holds the error text and your browser engine, nothing else.</p>
        <div className="toolbar"><SendIssue error={error} /><button type="button" className="btn" onClick={() => this.setState({ error: null })}>Try again</button></div>
      </div>
    );
  }
}
