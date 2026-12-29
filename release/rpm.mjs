// Reads an .rpm far enough to tell whether a signed copy is the same package as the unsigned one. Signing only rewrites the
// signature header: everything from the main header on stays byte for byte.

const LEAD = 96;
const MAGIC = Buffer.from([0x8e, 0xad, 0xe8]);
// RSAHEADER, DSAHEADER, OPENPGP (rpm 6): a signature over the header, which holds the payload's digest
const SIGNATURE_TAGS = new Set([267, 268, 278]);

function signatureHeader(buf) {
  if (buf.length < LEAD + 16 || !buf.subarray(LEAD, LEAD + 3).equals(MAGIC)) throw new Error("not an .rpm file");
  const count = buf.readUInt32BE(LEAD + 8);
  const size = buf.readUInt32BE(LEAD + 12);
  const end = LEAD + 16 + count * 16 + size;
  const body = end + ((8 - (end % 8)) % 8);
  if (body >= buf.length) throw new Error("the .rpm file is cut short");
  return { count, body };
}

export const rpmBody = (buf) => buf.subarray(signatureHeader(buf).body);

export function rpmIsSigned(buf) {
  const { count } = signatureHeader(buf);
  for (let i = 0; i < count; i++) if (SIGNATURE_TAGS.has(buf.readUInt32BE(LEAD + 16 + i * 16))) return true;
  return false;
}

/** Why `signed` can't stand in for the `built` package, or "" when it can. */
export function refuseSignedRpm(built, signed) {
  if (!rpmIsSigned(signed)) return "it carries no GPG signature: run release/sign-rpm.sh on it first";
  if (!rpmBody(signed).equals(rpmBody(built))) return "it is not the package this run built";
  return "";
}
