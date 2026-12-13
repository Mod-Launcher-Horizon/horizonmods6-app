import { Component, type ReactNode } from "react";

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
        <button type="button" className="btn" onClick={() => this.setState({ error: null })}>Try again</button>
      </div>
    );
  }
}
