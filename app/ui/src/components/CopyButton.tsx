import { useEffect, useRef, useState } from "react";

/** A copy button that says so itself for a moment; the toast is what is read out. */
export function CopyButton({ className, label, children, copy }: { className: string; label?: string; children: string; copy(): Promise<boolean> }) {
  const [done, setDone] = useState(0);
  const times = useRef(0);
  const width = useRef(0); // held, so that the buttons beside it stay where they are
  useEffect(() => {
    if (!done) return;
    const t = setTimeout(() => setDone(0), 1500);
    return () => clearTimeout(t);
  }, [done]);
  return (
    <button type="button" className={`${className}${done ? " copied" : ""}`} aria-label={label} style={done && width.current ? { minWidth: width.current } : undefined}
      onClick={(e) => { if (!done) width.current = e.currentTarget.offsetWidth; void copy().then((ok) => { if (ok) setDone(++times.current); }); }}>
      {done ? <><span className="copied-mark" aria-hidden="true">✓</span> Copied</> : children}
    </button>
  );
}
