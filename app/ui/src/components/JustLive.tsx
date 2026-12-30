import { useEffect, useState } from "react";
import { Link } from "react-router";
import { useBackend } from "../state/store";

/** The status each version had when the Workshop last showed it, in this run. */
const seen = new WeakMap<object, Map<string, string>>();

/** Answers the moment a version goes live: its row lights up and offers the way to its page. Silent for one that was live already. */
export function JustLive({ ident, rev, status }: { ident: string; rev: string; status: string }) {
  const backend = useBackend();
  const [live, setLive] = useState(false);
  useEffect(() => {
    let known = seen.get(backend);
    if (!known) seen.set(backend, (known = new Map()));
    const key = `${ident}@${rev}`, before = known.get(key);
    known.set(key, status);
    if (before && before !== status && status === "published") setLive(true);
  }, [backend, ident, rev, status]);
  return live ? <Link className="band-link small just-live" to={`/discover?mod=${ident}`}>Live in Discover</Link> : null;
}
