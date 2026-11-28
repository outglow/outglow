// The speed the emulation reaches, said honestly: under ×1.00 the speed in
// the strip turns to a warning with "emulation slower than real time" (unless
// a slower speed was chosen, which it reaches), and when the device stays
// short of capacity the policy's next cpi is offered with a button. The log
// keeps emulated time throughout.
import type { Frame } from "../status.ts";
import { CpiPolicy } from "./policy.ts";

export const SLOW = 0.98;

export type Pace = "unknown" | "real" | "chosen" | "slow";

// Whether the speed reached is real time, a slower speed chosen, or slower
// than real time because the device does not keep up.
export function paceOf(rate: number, chosen: number, running: boolean): Pace {
  if (!running || rate <= 0) return "unknown";
  if (rate >= SLOW) return "real";
  if (chosen > 0 && chosen < 1 && rate >= chosen * SLOW) return "chosen";
  return "slow";
}

export class SpeedNotice {
  private readonly policy = new CpiPolicy();
  private offered: number | null = null;
  private dismissed = false;
  private readonly text: HTMLElement;
  private readonly button: HTMLButtonElement;
  private readonly close: HTMLButtonElement;

  constructor(
    private readonly cell: HTMLElement,
    private readonly host: HTMLElement,
    switchTo: (cpi: number) => void,
  ) {
    this.text = host.querySelector(".speed-text")!;
    this.button = host.querySelector(".speed-switch")!;
    this.close = host.querySelector(".speed-dismiss")!;
    this.button.addEventListener("click", () => {
      if (this.offered !== null) switchTo(this.offered);
    });
    this.close.addEventListener("click", () => {
      this.dismissed = true;
      this.offered = null;
      this.render("unknown");
    });
  }

  reset(): void {
    this.policy.reset();
    this.offered = null;
    this.dismissed = false;
    this.cell.classList.remove("slow");
    this.host.hidden = true;
  }

  update(f: Frame, cpi: number, chosen: number, ble = false): void {
    const running = !f.paused && !f.hidden;
    const pace = paceOf(f.rate, chosen, running);
    this.cell.classList.toggle("slow", pace === "slow");
    this.cell.title = pace === "slow" ? "emulation slower than real time" : pace === "chosen" ? "slower than real time, as chosen" : "";
    const offer = this.policy.observe({ now: performance.now(), capacity: f.capacity, cpi, running, ble });
    if (ble) this.offered = null;
    else if (offer !== null && !this.dismissed) this.offered = offer;
    this.render(pace, cpi);
  }

  private render(pace: Pace, cpi = 0): void {
    const slow = pace === "slow";
    const offer = this.offered;
    this.host.hidden = !slow && offer === null;
    this.host.classList.toggle("slow", slow);
    const parts: string[] = [];
    if (slow) parts.push("Emulation slower than real time: this device does not keep up, the times in the log stay emulated time.");
    if (offer !== null) parts.push(`At cpi ${cpi} this device has less than ×1.2 to spare; cpi ${offer} runs the Zigbee logic 3–4 times faster (a restart).`);
    this.text.textContent = parts.join(" ");
    this.button.hidden = offer === null;
    this.button.textContent = offer === null ? "" : `Restart at cpi ${offer}`;
    this.close.hidden = offer === null;
  }
}
