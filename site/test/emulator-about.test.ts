// What the emulator page says under the GPL: the license, the exact source of
// the site and of each image, the licenses of the module's packages, that a
// user's file stays in the browser and that the drawing is the page's own.
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";

import { commitOf, licenseUrl, packagesOf, REPOSITORY, sourcesOf, sourceUrl } from "../src/emulator/about";
import { LILYGO } from "../src/emulator/board/lilygo";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");
const html = readFileSync(join(site, "emulator.html"), "utf8");
const H = "0123456789abcdef0123456789abcdef01234567";

describe("the license and the source", () => {
  test("the footer names the license, its text, the source and the list of packages", () => {
    const footer = html.slice(html.indexOf('<footer class="site">'));
    expect(footer).toMatch(/The emulator and the images: <strong>GPL-3\.0-or-later<\/strong>/);
    for (const id of ["emu-license-text", "emu-source", "emu-commit", "emu-packages"]) expect(footer).toContain(`id="${id}"`);
    expect(footer).toContain('href="emulator/licenses.json"');
  });

  test("the source and the license text at the exact commit, the repository without one", () => {
    expect(sourceUrl(H)).toBe(`${REPOSITORY}/tree/${H}`);
    expect(licenseUrl(H)).toBe(`${REPOSITORY}/blob/${H}/LICENSE`);
    expect(sourceUrl(null)).toBe(REPOSITORY);
    expect(licenseUrl(null)).toBe(`${REPOSITORY}/blob/main/LICENSE`);
    expect(commitOf("ab12")).toBeNull();
    expect(commitOf(`${H}/../x`)).toBeNull();
    expect(commitOf(H.toUpperCase())).toBeNull();
  });

  test("the commits of index.json, of the site and of each image", () => {
    const s = sourcesOf({ source_commit: H, images: [{ id: "A", source_commit: "abcdef1" }, { id: "B", source_commit: null }, { source_commit: H }, 7] });
    expect(s.commit).toBe(H);
    expect([...s.images]).toEqual([["A", "abcdef1"], ["B", null]]);
    expect(sourcesOf(null)).toEqual({ commit: null, images: new Map() });
  });

  test("the packages of licenses.json, what is not one skipped", () => {
    expect(packagesOf({ packages: [{ name: "tc32emu", version: "0.1.0", license: "Apache-2.0", source: "this repository" }, { name: "x" }] })).toEqual([{ name: "tc32emu", version: "0.1.0", license: "Apache-2.0" }]);
    expect(packagesOf("no")).toEqual([]);
  });
});

describe("the user's file and the drawing", () => {
  test("beside the file field: the file stays in the browser, and the page brings no maker's firmware", () => {
    const setup = html.slice(html.indexOf('id="own-files"'), html.indexOf('id="error"'));
    expect(setup).toMatch(/A file you open stays in this browser: the page reads it from your disk and sends it nowhere\./);
    expect(setup).toMatch(/This page brings no firmware of a bulb's or a board's maker, and such images\s+are not yours to pass on\./);
  });

  test("the drawing says it is the page's own and the board's name only descriptive", () => {
    expect(LILYGO.note).toMatch(/not the manufacturer's artwork/);
    expect(LILYGO.note).toMatch(/The name LILYGO T-Zigbee only says which board this is; Outglow has no connection with LILYGO\./);
  });

  test("the page fetches nothing but its own resources: no absolute URL in the emulator's code", () => {
    const sources = ["main.ts", "about.ts", "worker.ts", "catalog.ts", "image.ts", "bench/page.ts", "bench/worker.ts"].map((f) => readFileSync(join(site, "src/emulator", f), "utf8"));
    for (const s of sources) {
      for (const m of s.matchAll(/fetch\(([^)]*)\)/g)) expect(m[1]).not.toMatch(/https?:/);
      expect(s).not.toMatch(/sendBeacon|XMLHttpRequest|WebSocket|EventSource/);
    }
  });
});
