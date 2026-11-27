// The pins of the chip and its six PWM channels, as the observation gives them.
import { O } from "../protocol.ts";
import type { Frame } from "../status.ts";

export class PinsPanel {
  private readonly cells: HTMLElement[] = [];
  private readonly fills: HTMLElement[] = [];
  private readonly values: HTMLElement[] = [];

  constructor(host: HTMLElement) {
    const grid = document.createElement("div");
    grid.className = "pin-grid";
    for (let port = 0; port < 4; port++) {
      const head = document.createElement("span");
      head.textContent = `P${"ABCD"[port]}`;
      grid.append(head);
      for (let pin = 0; pin < 8; pin++) {
        const cell = document.createElement("span");
        cell.className = "pin-cell";
        cell.title = `P${"ABCD"[port]}${pin}`;
        grid.append(cell);
        this.cells.push(cell);
      }
    }
    const bars = document.createElement("div");
    bars.className = "pwm-bars";
    for (let ch = 0; ch < 6; ch++) {
      const name = document.createElement("span");
      name.textContent = `PWM${ch}`;
      const bar = document.createElement("span");
      bar.className = "meter";
      const fill = document.createElement("i");
      bar.append(fill);
      const value = document.createElement("span");
      value.textContent = "off";
      bars.append(name, bar, value);
      this.fills.push(fill);
      this.values.push(value);
    }
    host.replaceChildren(grid, bars);
  }

  update(f: Frame): void {
    const o = f.obs;
    for (let i = 0; i < 32; i++) this.cells[i]!.style.setProperty("--v", (o[O.pins + i] ?? 0).toFixed(3));
    const en = o[O.pwmEn] ?? 0;
    for (let ch = 0; ch < 6; ch++) {
      const d = o[O.duty + ch] ?? 0;
      this.fills[ch]!.style.width = `${(d * 100).toFixed(1)}%`;
      this.values[ch]!.textContent = (en >> ch) & 1 ? `${(d * 100).toFixed(1)} %` : "off";
    }
  }
}
