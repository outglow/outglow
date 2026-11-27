// The pcap the module writes (LINKTYPE_IEEE802_15_4_WITHFCS: every frame ends
// in its FCS), read back to count and check it, and handed to the reader as a
// download.
export const PCAP_MAGIC = 0xa1b2c3d4;
export const LINKTYPE_IEEE802_15_4_WITHFCS = 195;
export const LINKTYPE_IEEE802_15_4_NOFCS = 230;

export interface PcapRecord {
  t: number;
  data: Uint8Array;
  origLen: number;
}

export interface Pcap {
  version: [number, number];
  snaplen: number;
  linktype: number;
  records: PcapRecord[];
}

/** Reads a little-endian microsecond pcap, refusing anything malformed. */
export function readPcap(b: Uint8Array): Pcap {
  if (b.length < 24) throw new Error(`pcap of ${b.length} B: shorter than its header`);
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const magic = v.getUint32(0, true);
  if (magic !== PCAP_MAGIC) throw new Error(`pcap magic 0x${magic.toString(16)}`);
  const snaplen = v.getUint32(16, true);
  const p: Pcap = { version: [v.getUint16(4, true), v.getUint16(6, true)], snaplen, linktype: v.getUint32(20, true), records: [] };
  let at = 24;
  while (at < b.length) {
    if (at + 16 > b.length) throw new Error(`pcap record at ${at}: its header is cut`);
    const sec = v.getUint32(at, true), usec = v.getUint32(at + 4, true), incl = v.getUint32(at + 8, true), orig = v.getUint32(at + 12, true);
    if (usec >= 1_000_000) throw new Error(`pcap record at ${at}: ${usec} µs`);
    if (incl > snaplen || incl > orig) throw new Error(`pcap record at ${at}: ${incl} B kept of ${orig}, snaplen ${snaplen}`);
    if (at + 16 + incl > b.length) throw new Error(`pcap record at ${at}: ${incl} B past the end`);
    p.records.push({ t: sec * 1000 + usec / 1000, data: b.subarray(at + 16, at + 16 + incl), origLen: orig });
    at += 16 + incl;
  }
  return p;
}

/** CRC-16/KERMIT, the FCS of IEEE 802.15.4. */
export function fcs(b: Uint8Array): number {
  let c = 0;
  for (const x of b) {
    c ^= x;
    for (let i = 0; i < 8; i++) c = c & 1 ? (c >>> 1) ^ 0x8408 : c >>> 1;
  }
  return c;
}

export function fcsOk(psdu: Uint8Array): boolean {
  if (psdu.length < 2) return false;
  const n = psdu.length - 2;
  return fcs(psdu.subarray(0, n)) === ((psdu[n] ?? 0) | ((psdu[n + 1] ?? 0) << 8));
}

export function pcapName(now: Date, emulatedMs: number): string {
  const p = (n: number) => String(n).padStart(2, "0");
  const d = `${now.getFullYear()}${p(now.getMonth() + 1)}${p(now.getDate())}-${p(now.getHours())}${p(now.getMinutes())}${p(now.getSeconds())}`;
  return `outglow-emulator-${d}-${Math.floor(emulatedMs / 1000)}s.pcap`;
}

export function download(bytes: Uint8Array<ArrayBuffer>, name: string, type = "application/vnd.tcpdump.pcap"): void {
  const url = URL.createObjectURL(new Blob([bytes], { type }));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
