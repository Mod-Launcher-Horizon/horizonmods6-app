/** The website, for the links a person passes on. */
export const SITE = "https://horizonmods.horizon-gateway.workers.dev";
/** The page of a code on the website, for somebody who has no launcher yet. */
export const webLink = (code: string) => `${SITE}/bundles/${code.toLowerCase()}`;

/** The 6-character code a bundle is shared by (no I, O, 0 or 1), typed any way: "dusk23" is DUSK23. Undefined when it is not one. */
export function bundleCode(text: string): string | undefined {
  const t = text.trim().toUpperCase().replace(/^HORIZON:\/\/BUNDLE\//, "");
  return /^[A-HJ-NP-Z2-9]{6}$/.test(t) ? t : undefined;
}

/**
 * The same, for a search box, where most six-letter words also fit the alphabet (a misspelled "trafic" would). Only a link,
 * or text with a digit or all in capitals, is taken for a code there.
 */
export function typedBundleCode(text: string): string | undefined {
  const t = text.trim();
  return /^horizon:|\d/i.test(t) || t === t.toUpperCase() ? bundleCode(t) : undefined;
}
