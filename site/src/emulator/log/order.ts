// The module records a frame when it ends and an event of the world when it
// happens, so a frame can come after an event that followed its start. The
// page holds what came in the last WINDOW_MS of emulated time and lets it out
// sorted by time (then by record), so the log reads in the order of the air.
export const WINDOW_MS = 50;

export interface Timed {
  t: number;
  seq: number;
}

const order = (a: Timed, b: Timed): number => a.t - b.t || a.seq - b.seq;

export class Reorder<T extends Timed> {
  private held: T[] = [];

  constructor(private readonly window = WINDOW_MS) {}

  get size(): number {
    return this.held.length;
  }

  push(items: readonly T[]): void {
    for (const i of items) this.held.push(i);
  }

  /** What is older than `now` minus the window, sorted; with `all`, everything held. */
  take(now: number, all = false): T[] {
    if (!this.held.length) return [];
    this.held.sort(order);
    const edge = all ? Infinity : now - this.window;
    let n = 0;
    while (n < this.held.length && this.held[n]!.t <= edge) n++;
    return this.held.splice(0, n);
  }

  clear(): void {
    this.held = [];
  }
}
