// Adding a node to the module's world, shared by the worker's load and its
// runner (and the tests in node, which load no worker).
import { E, NODE_KIND, type Exports, type NodeSpec } from "../protocol.ts";
import { outBytes, outText, put } from "../webemu.ts";

const encoder = new TextEncoder();

/** Adds a node to the world; returns its number, or the module's error as text. */
export function addNode(x: Exports, n: NodeSpec): number | string {
  put(x, x.arg_buf, encoder.encode(n.name));
  let code: number;
  if (n.kind === "chip") {
    const c = n.chip;
    put(x, x.image_buf, new Uint8Array(c.image));
    put(x, x.elf_buf, c.elf ? new Uint8Array(c.elf) : new Uint8Array(0));
    code = x.sim_add(NODE_KIND.device, n.x, n.y, c.shift, c.idle?.[0] ?? 0, c.idle?.[1] ?? 0, c.counterAt, c.macAt);
    if (code === E.ok && c.fwlog !== null) {
      const node = outBytes(x)[0]!;
      x.sim_select(node);
      x.sim_fwlog(c.fwlog);
      x.out_clear();
      put(x, x.arg_buf, new Uint8Array(0));
      return node;
    }
  } else {
    code = x.sim_add(NODE_KIND[n.kind], n.x, n.y, -1, 0, 0, -1, -1);
  }
  if (code !== E.ok) return `${n.name}: ${outText(x)}`;
  const node = outBytes(x)[0]!;
  x.out_clear();
  return node;
}
