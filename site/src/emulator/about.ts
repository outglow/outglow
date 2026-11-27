// What the page owes under the GPL: the license of the module and the images,
// the exact source they were built from (the commit of emulator/index.json,
// and of each image its own), the licenses of the Rust packages in the module
// (emulator/licenses.json, written by cargo xtask web). That a board's
// drawing is the page's own says the drawing's note (board/*.json).
export const REPOSITORY = "https://github.com/outglow/outglow";
export const LICENSE = "GPL-3.0-or-later";

const COMMIT = /^[0-9a-f]{7,40}$/;

export const commitOf = (v: unknown): string | null => (typeof v === "string" && COMMIT.test(v) ? v : null);
export const sourceUrl = (commit: string | null): string => (commit ? `${REPOSITORY}/tree/${commit}` : REPOSITORY);
export const licenseUrl = (commit: string | null): string => `${REPOSITORY}/blob/${commit ?? "main"}/LICENSE`;

export interface Sources {
  commit: string | null;
  images: Map<string, string | null>;
}

// The commits of a raw index.json, of the site and of each image; anything
// else in it is the catalog's business.
export function sourcesOf(index: unknown): Sources {
  const i = index as { source_commit?: unknown; images?: unknown } | null;
  const images = new Map<string, string | null>();
  for (const raw of Array.isArray(i?.images) ? (i.images as unknown[]) : []) {
    const im = raw as { id?: unknown; source_commit?: unknown } | null;
    if (typeof im?.id === "string") images.set(im.id, commitOf(im.source_commit));
  }
  return { commit: commitOf(i?.source_commit), images };
}

export interface Package {
  name: string;
  version: string;
  license: string;
}

export function packagesOf(list: unknown): Package[] {
  const l = list as { packages?: unknown } | null;
  return (Array.isArray(l?.packages) ? (l.packages as unknown[]) : []).flatMap((raw) => {
    const p = raw as Partial<Package> | null;
    return typeof p?.name === "string" && typeof p.version === "string" && typeof p.license === "string" ? [{ name: p.name, version: p.version, license: p.license }] : [];
  });
}

const short = (c: string): string => c.slice(0, 12);

function link(href: string, text: string): HTMLAnchorElement {
  const a = document.createElement("a");
  a.href = href;
  a.textContent = text;
  return a;
}

export class About {
  private sources: Sources = { commit: null, images: new Map() };
  private readonly source = document.getElementById("emu-source") as HTMLAnchorElement;
  private readonly license = document.getElementById("emu-license-text") as HTMLAnchorElement;
  private readonly commit = document.getElementById("emu-commit")!;
  private readonly imageLine = document.getElementById("image-source")!;
  private readonly packages = document.getElementById("emu-packages")!;

  index(raw: unknown): void {
    this.sources = sourcesOf(raw);
    const c = this.sources.commit;
    this.source.href = sourceUrl(c);
    this.source.dataset.commit = c ?? "";
    this.license.href = licenseUrl(c);
    this.commit.textContent = c ? ` at commit ${short(c)}` : " (this copy of the site names no commit: the latest source)";
    void this.loadPackages();
  }

  // The image chosen: one of ours by its id, or null for the user's own file.
  image(id: string | null): void {
    this.imageLine.replaceChildren();
    if (id === null) {
      this.imageLine.textContent = "Your own file: its source and license are what its author says.";
      return;
    }
    const c = this.sources.images.get(id) ?? null;
    this.imageLine.append(`${LICENSE}, built from `, link(sourceUrl(c), c ? `the source at ${short(c)}` : "this repository (commit not recorded)"), ".");
    this.imageLine.dataset.commit = c ?? "";
  }

  private async loadPackages(): Promise<void> {
    try {
      const r = await fetch(new URL("emulator/licenses.json", location.href));
      if (!r.ok) return;
      const list = packagesOf(await r.json());
      this.packages.replaceChildren(...list.map((p) => {
        const li = document.createElement("li");
        li.textContent = `${p.name} ${p.version}: ${p.license}`;
        return li;
      }));
    } catch {
      return;
    }
  }
}
