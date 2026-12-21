/** The 6-character code a bundle is shared by (no I, O, 0 or 1), typed any way: "dusk23" is DUSK23. Undefined when it is not one. */
export function bundleCode(text: string): string | undefined {
  const t = text.trim().toUpperCase().replace(/^HORIZON:\/\/BUNDLE\//, "");
  return /^[A-HJ-NP-Z2-9]{6}$/.test(t) ? t : undefined;
}
