import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";

import { sha256, sha256Plain } from "../src/emulator/image.ts";

const hex = (b: Uint8Array) => [...b].map((x) => x.toString(16).padStart(2, "0")).join("");

test("the plain SHA-256 used without crypto.subtle gives the known digests", () => {
  assert.equal(hex(sha256Plain(new Uint8Array())), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
  assert.equal(hex(sha256Plain(new TextEncoder().encode("abc"))), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
});

test("the plain SHA-256 agrees with node's on every length around the block edges and on a bulb-sized image", () => {
  const data = new Uint8Array(200_000).map((_, i) => (i * 131 + (i >> 7)) & 0xff);
  for (const n of [1, 55, 56, 57, 63, 64, 65, 119, 120, 128, 1000, 188_324]) {
    const part = data.subarray(0, n);
    assert.equal(hex(sha256Plain(part)), createHash("sha256").update(part).digest("hex"), `length ${n}`);
  }
});

test("sha256 falls back to the plain one when the page has no crypto.subtle", async () => {
  const bytes = new TextEncoder().encode("outglow");
  const want = createHash("sha256").update(bytes).digest("hex");
  assert.equal(await sha256(bytes), want);
  const saved = Object.getOwnPropertyDescriptor(globalThis, "crypto");
  Object.defineProperty(globalThis, "crypto", { value: {}, configurable: true });
  try {
    assert.equal(await sha256(bytes), want);
  } finally {
    Object.defineProperty(globalThis, "crypto", saved!);
  }
});
