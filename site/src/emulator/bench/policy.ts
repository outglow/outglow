// The choice of cpi. The page starts at cpi 3, the only one Bluetooth stands
// (WEB-19); a device whose capacity stays under ×1.2 for 5 s of running is
// offered the next cpi of the page (12, then 24), which the Zigbee logic
// stands, 3–4 times faster. With Bluetooth active nothing is offered. Samples
// while paused, hidden or before the first measurement do not count, and
// break a stretch.
import { CPIS } from "../catalog.ts";

export const LOW_CAPACITY = 1.2;
export const LOW_FOR_MS = 5_000;

export interface Sample {
  now: number;
  capacity: number;
  cpi: number;
  running: boolean;
  ble: boolean;
}

export function nextCpi(cpi: number): number | null {
  return CPIS.find((c) => c > cpi) ?? null;
}

export class CpiPolicy {
  private lowSince: number | null = null;

  reset(): void {
    this.lowSince = null;
  }

  // The cpi to offer, or null.
  observe(s: Sample): number | null {
    if (!s.running || s.capacity <= 0 || s.ble) {
      this.lowSince = null;
      return null;
    }
    if (s.capacity >= LOW_CAPACITY) {
      this.lowSince = null;
      return null;
    }
    this.lowSince ??= s.now;
    return s.now - this.lowSince >= LOW_FOR_MS ? nextCpi(s.cpi) : null;
  }
}
