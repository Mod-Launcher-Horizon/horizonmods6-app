import { useEffect, useState } from "react";

/** A copy button that says so itself for a moment. Its accessible name stays; the toast is what is read out. */
export function CopyButton({ className, label, children, copy }: { className: string; label?: string; children: string; copy(): Promise<boolean> }) {
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!done) return;
    const t = setTimeout(() => setDone(false), 1500);
    return () => clearTimeout(t);
  }, [done]);
  return (
    <button type="button" className={`${className}${done ? " copied" : ""}`} aria-label={label} onClick={() => void copy().then(setDone)}>
      {done ? <><span className="copied-mark" aria-hidden="true">✓</span> Copied</> : children}
    </button>
  );
}
