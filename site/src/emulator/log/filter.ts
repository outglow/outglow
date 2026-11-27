// The filters of the log: the sender, the top layer, the ZCL cluster, without
// acknowledgements, without Link Status, and a text to find.
import type { Entry, Layer } from "./entries.ts";

export interface Filter {
  from: string;
  layer: Layer | "";
  cluster: number | null;
  noAck: boolean;
  noLinkStatus: boolean;
  text: string;
}

export const NO_FILTER: Filter = { from: "", layer: "", cluster: null, noAck: false, noLinkStatus: false, text: "" };

export function isEmpty(f: Filter): boolean {
  return !f.from && !f.layer && f.cluster === null && !f.noAck && !f.noLinkStatus && !f.text.trim();
}

export function matcher(f: Filter): (e: Entry) => boolean {
  const text = f.text.trim().toLowerCase();
  return (e) => {
    if (f.from && e.from !== f.from) return false;
    if (f.layer && e.layer !== f.layer) return false;
    if (f.cluster !== null && e.cluster !== f.cluster) return false;
    if (f.noAck && e.ack) return false;
    if (f.noLinkStatus && e.linkStatus) return false;
    if (text && !`${e.from} ${e.to} ${e.layer} ${e.text}`.toLowerCase().includes(text)) return false;
    return true;
  };
}
