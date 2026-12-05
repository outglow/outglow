// The Rust crates page: every page's menu links to it, it is built, it links
// the API documentation of every library crate of the workspace, and CI and
// the site build that documentation with the same command.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");
const root = join(site, "..");
const read = (path: string) => readFileSync(join(site, path), "utf8");
const page = read("crates.html");
const PAGES = ["index.html", "why.html", "bulbs.html", "sensing.html", "install.html", "home-assistant.html", "crates.html", "flasher/index.html", "console/index.html", "emulator.html"];
const NOT_DOCUMENTED = ["memcap", "outglow", "xtask"];
const DOC = `cargo doc --workspace --no-deps --all-features ${NOT_DOCUMENTED.map((c) => `--exclude ${c}`).join(" ")}`;

const members = () => {
  const list = readFileSync(join(root, "Cargo.toml"), "utf8").match(/^members = \[([^\]]*)\]/m)![1]!;
  return [...list.matchAll(/"([^"]+)"/g)].map((m) => m[1]!.split("/").pop()!);
};

describe("crates.html", () => {
  test("every page's menu links to it once, and only it is marked as the current page", () => {
    for (const path of PAGES) {
      const prefix = path.includes("/") ? "../" : "";
      const links = [...read(path).matchAll(/<a href="([^"]*crates\.html)"( aria-current="page")?>Rust crates<\/a>/g)];
      expect(links.map((m) => m[1]), path).toEqual([`${prefix}crates.html`]);
      expect(Boolean(links[0]![2]), path).toBe(path === "crates.html");
    }
  });

  test("is an input of the build", () => {
    expect(read("vite.config.ts")).toMatch(/resolve\(import\.meta\.dirname, "crates\.html"\)/);
  });

  test("links the documentation of every library crate of the workspace once", () => {
    const linked = [...page.matchAll(/<a href="api\/([a-z0-9_]+)\/index\.html"><code>([a-z0-9-]+)<\/code><\/a>/g)];
    expect(linked.map((m) => m[1]), "the directory is the crate's name with underscores").toEqual(linked.map((m) => m[2]!.replaceAll("-", "_")));
    const documented = members().filter((c) => !NOT_DOCUMENTED.includes(c));
    expect(linked.map((m) => m[2]).sort()).toEqual(documented.sort());
  });

  test("CI checks the documentation the site publishes, built by the same command", () => {
    const ci = readFileSync(join(root, ".github/workflows/ci.yml"), "utf8");
    const pages = readFileSync(join(root, ".github/workflows/site.yml"), "utf8");
    expect(ci).toContain(DOC);
    expect(pages).toContain(DOC);
    expect(pages).toMatch(/cp -R target\/doc site\/dist\/api/);
  });
});
