import assert from "node:assert/strict";
import { test } from "node:test";
import { refuseSignedRpm } from "./rpm.mjs";

// a lead, a signature header with the given tags, and a body
function rpm(tags, body) {
  const head = Buffer.alloc(96 + 16 + tags.length * 16);
  Buffer.from([0x8e, 0xad, 0xe8, 0x01]).copy(head, 96);
  head.writeUInt32BE(tags.length, 104);
  tags.forEach((t, i) => head.writeUInt32BE(t, 112 + i * 16));
  return Buffer.concat([head, Buffer.alloc((8 - (head.length % 8)) % 8), Buffer.from(body)]);
}

test("a signed copy of the same package is taken", () => {
  assert.equal(refuseSignedRpm(rpm([273], "payload"), rpm([268, 273], "payload")), "");
});

test("an unsigned or a different package is refused", () => {
  assert.match(refuseSignedRpm(rpm([273], "payload"), rpm([273], "payload")), /no GPG signature/);
  assert.match(refuseSignedRpm(rpm([273], "payload"), rpm([268], "another")), /not the package/);
  assert.throws(() => refuseSignedRpm(Buffer.from("x"), Buffer.from("y")), /not an .rpm/);
});
