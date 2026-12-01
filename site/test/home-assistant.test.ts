// The Home Assistant page: every page links to it from the menu, it is built,
// its table of contents points at its sections, and every screenshot it or the
// home page shows exists, is small, has both themes and a description.

import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");
const read = (path: string) => readFileSync(join(site, path), "utf8");
const page = read("home-assistant.html");
const home = read("index.html");
const PAGES = ["index.html", "why.html", "bulbs.html", "sensing.html", "install.html", "home-assistant.html", "flasher/index.html", "console/index.html", "emulator.html"];
const shotsDir = join(site, "public", "home-assistant");
const shots = (html: string) => [...html.matchAll(/(?:src|srcset)="\/home-assistant\/([^"]+)"/g)].map((m) => m[1]!);

describe("home-assistant.html", () => {
  test("every page's menu links to it once, and only it is marked as the current page", () => {
    for (const path of PAGES) {
      const prefix = path.includes("/") ? "../" : "";
      const links = [...read(path).matchAll(/<a href="([^"]*home-assistant\.html)"( aria-current="page")?>Home Assistant<\/a>/g)];
      expect(links.map((m) => m[1]), path).toEqual([`${prefix}home-assistant.html`]);
      expect(Boolean(links[0]![2]), path).toBe(path === "home-assistant.html");
    }
  });

  test("is an input of the build", () => {
    expect(read("vite.config.ts")).toMatch(/resolve\(import\.meta\.dirname, "home-assistant\.html"\)/);
  });

  test("its table of contents points at its sections", () => {
    const ids = new Set([...page.matchAll(/\sid="([^"]+)"/g)].map((m) => m[1]));
    const toc = [...page.matchAll(/<nav class="toc"[^>]*>([\s\S]*?)<\/nav>/g)][0]![1]!;
    const targets = [...toc.matchAll(/href="#([^"]+)"/g)].map((m) => m[1]!);
    expect(targets.length).toBeGreaterThan(3);
    for (const id of targets) expect(ids.has(id), id).toBe(true);
    for (const m of page.matchAll(/href="#([^"]+)"/g)) expect(ids.has(m[1]), m[1]).toBe(true);
  });

  test("points to the integration's repository, its README, HACS and the issue tracker", () => {
    expect(page).toContain("<code>https://github.com/outglow/outglow-ha</code>");
    expect(page).toContain('href="https://github.com/outglow/outglow-ha#readme"');
    expect(page).toContain('href="https://github.com/outglow/outglow-ha/issues"');
    expect(page).toContain("https://my.home-assistant.io/redirect/hacs_repository/?owner=outglow&amp;repository=outglow-ha&amp;category=integration");
    expect(home).toContain('href="home-assistant.html"');
  });

  test("says it is experimental and what it needs", () => {
    expect(page).toMatch(/Early version, experimental/);
    expect(home).toMatch(/Early version/);
    for (const html of [page, home]) {
      expect(html).toMatch(/Zigbee2MQTT/);
      expect(html).toMatch(/motion sensing/i);
      expect(html).toMatch(/HACS/);
    }
  });

  test("links within the site point at files and sections that exist", () => {
    for (const m of page.matchAll(/href="([a-z-]+\.html)(?:#([^"]+))?"/g)) {
      expect(existsSync(join(site, m[1]!)), m[1]).toBe(true);
      if (m[2]) expect(read(m[1]!), `${m[1]}#${m[2]}`).toContain(`id="${m[2]}"`);
    }
  });
});

describe("motion sensing status", () => {
  test("no page still says it has only run in the emulator, and each says it runs in one test home", () => {
    for (const path of ["index.html", "why.html", "sensing.html", "install.html"]) {
      const html = read(path);
      expect(html, path).not.toMatch(/not yet run on a (real|physical) bulb|tested in the emulator only|not yet been validated on real bulbs|Measured in the emulator only/);
      expect(html, path).toMatch(/one test home/);
    }
  });
});

describe("Home Assistant screenshots", () => {
  test("every picture shown exists, is WebP and small", () => {
    const used = [...shots(page), ...shots(home)];
    expect(used.length).toBeGreaterThan(4);
    for (const name of used) {
      const file = join(shotsDir, name);
      expect(existsSync(file), name).toBe(true);
      expect(name, name).toMatch(/\.webp$/);
      expect(readFileSync(file).subarray(8, 12).toString("latin1"), name).toBe("WEBP");
      expect(statSync(file).size, name).toBeLessThan(200 * 1024);
    }
  });

  test("every file is used, each in a light and a dark version", () => {
    const used = new Set([...shots(page), ...shots(home)]);
    const files = readdirSync(shotsDir);
    expect(files.filter((f) => !used.has(f))).toEqual([]);
    for (const f of files) {
      const other = f.includes("-light.") ? f.replace("-light.", "-dark.") : f.replace("-dark.", "-light.");
      expect(files, f).toContain(other);
    }
  });

  test("the recording has still frames for reduced motion and for Pause", () => {
    const live = page.match(/<figure class="shot" id="live-shot">([\s\S]*?)<\/figure>/)![1]!;
    for (const theme of ["light", "dark"]) {
      expect(live).toContain(`/home-assistant/ha-live-${theme}.webp`);
      expect(live).toContain(`/home-assistant/ha-live-still-${theme}.webp`);
    }
    expect(live).toMatch(/media="\(prefers-reduced-motion: reduce\)" srcset="\/home-assistant\/ha-live-still-light\.webp"/);
    expect(live).toMatch(/media="\(prefers-color-scheme: dark\) and \(prefers-reduced-motion: reduce\)" srcset="\/home-assistant\/ha-live-still-dark\.webp"/);
    expect([...live.matchAll(/data-anim/g)]).toHaveLength(2);
    expect(live).toMatch(/<button type="button" class="pause" aria-pressed="false" hidden>Pause<\/button>/);
  });

  test("every picture has a description and its size", () => {
    for (const html of [page, home]) {
      for (const m of html.matchAll(/<img src="\/home-assistant\/[^"]+"[^>]*>/g)) {
        expect(m[0]).toMatch(/alt="[^"]{40,}"/);
        expect(m[0]).toMatch(/width="\d+" height="\d+"/);
      }
    }
  });
});
