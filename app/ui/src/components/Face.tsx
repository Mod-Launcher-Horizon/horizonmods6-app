import { useState } from "react";

/** A small round picture of a person; their first letter when there is none, or it does not load. */
export function Face({ handle, src }: { handle: string; src?: string | null | undefined }) {
  const [failed, setFailed] = useState<string | null>(null);
  return (
    <span className="face" aria-hidden="true">
      {src && failed !== src ? <img src={src} alt="" loading="lazy" decoding="async" referrerPolicy="no-referrer" onError={() => setFailed(src)} /> : handle.slice(0, 1).toUpperCase()}
    </span>
  );
}
