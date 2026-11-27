// The supply and reset of the TLSR8258, as the board has them: a switch for
// its supply (on the LILYGO T-Zigbee the ESP32-C3's GPIO0 enables the LDO
// U4, on a bulb it is the wall switch), RESETB pulled low and let go, the
// stock factory reset by power-ons with its progress, and a flash erased but
// for the image. Below them, what started the chip last and the firmware's
// power-on counter as it stands in flash.
import { CAUSE_NAMES } from "../log/entries.ts";
import { FACTORY, O, type ToWorker } from "../protocol.ts";
import { fmtTime } from "../status.ts";

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

const s = (ms: number): string => `${(ms / 1000).toLocaleString("en", { maximumFractionDigits: 1 })} s`;

export function sequenceText(): string {
  const short = FACTORY.sequence.filter((l) => !l).length;
  const long = FACTORY.sequence.length - short;
  return (
    `The stock sequence, with the firmware's times: ${short} power-ons shorter than ${s(FACTORY.longMs)} (here ${s(FACTORY.shortOnMs)}), ` +
    `${long} between ${s(FACTORY.longMs)} and ${s(FACTORY.commitMs)} (here ${s(FACTORY.longOnMs)}), ${s(FACTORY.cutMs)} off between them; ` +
    `the power-on after them resets. A power-on of ${s(FACTORY.commitMs)} or more ends the sequence.`
  );
}

// What the factory reset is doing, from the observation.
export function planText(o: Float64Array): string | null {
  const total = o[O.planMs] ?? 0;
  if (!total) return null;
  const done = o[O.planDoneMs] ?? 0;
  const k = o[O.planStep] ?? 0;
  const n = o[O.planSteps] ?? 0;
  if (!done) {
    const c = o[O.counter] ?? -1;
    return `Waiting for this power-on to count as one that lasted${c > 0 ? ` (the counter reads ${c})` : ""}, at most ${s(FACTORY.settleMs)}…`;
  }
  const on = (o[O.power] ?? 0) === 1;
  return `${on ? `Power-on ${k} of ${n}` : `Off, ${k} of ${n} power-ons done`} · ${s(done)} of ${s(total)}`;
}

export function startLine(o: Float64Array): string {
  if ((o[O.power] ?? 0) !== 1) return "No power: the chip stands still, its RAM is lost, its flash keeps the network.";
  const cause = CAUSE_NAMES[o[O.cause] ?? 0] ?? "?";
  const c = o[O.counter] ?? -1;
  const counter = c < 0 ? "power-on counter unknown (no flash layout)" : c === 0 ? "power-on counter 0 (none open)" : `power-on counter ${c}`;
  return `Started by ${cause}, ${fmtTime(o[O.upMs] ?? 0)} ago · ${counter} · ${o[O.resets] ?? 0} restarts`;
}

export class PowerPanel {
  private readonly sw: HTMLButtonElement;
  private readonly swLabel: HTMLElement;
  private readonly swSub: HTMLElement;
  private readonly resetBtn: HTMLButtonElement;
  private readonly factoryBtn: HTMLButtonElement;
  private readonly eraseBtn: HTMLButtonElement;
  private readonly progress: HTMLProgressElement;
  private readonly planEl: HTMLElement;
  private readonly startEl: HTMLElement;
  private on = true;
  private running = false;
  private stopped = false;
  // After the sequence: until the device left its network and joined one again.
  private after: { phase: "leave" | "join"; until: number } | null = null;
  private last = "";

  constructor(
    host: HTMLElement,
    private readonly send: (m: ToWorker) => void,
  ) {
    this.sw = el("button", "power-switch");
    this.sw.type = "button";
    this.sw.id = "power-switch";
    this.sw.setAttribute("role", "switch");
    this.sw.setAttribute("aria-checked", "true");
    this.swLabel = el("span", "power-label", "Supply");
    this.swSub = el("span", "power-sub muted small");
    const knob = el("span", "power-knob");
    knob.setAttribute("aria-hidden", "true");
    this.sw.append(knob, this.swLabel);
    this.sw.addEventListener("click", () => this.power(!this.on));
    this.resetBtn = el("button", "", "Reset (RESETB)");
    this.resetBtn.type = "button";
    this.resetBtn.id = "resetb";
    this.resetBtn.title = "RESETB pulled low and let go: the chip restarts with its supply and RAM; the firmware takes it for a warm start and counts no power-on";
    this.resetBtn.addEventListener("click", () => this.send({ type: "reset" }));
    this.factoryBtn = el("button", "", "Factory reset");
    this.factoryBtn.type = "button";
    this.factoryBtn.id = "factory-reset";
    this.factoryBtn.addEventListener("click", () => {
      if (this.running) {
        this.stopped = true;
        this.power(true);
      } else {
        this.stopped = false;
        this.after = null;
        this.send({ type: "factoryReset" });
      }
    });
    this.eraseBtn = el("button", "", "Erase NV");
    this.eraseBtn.type = "button";
    this.eraseBtn.id = "erase-nv";
    this.eraseBtn.title = "Every byte of flash but the image's erased, then power on: the image starts as on its first day, without a network";
    this.eraseBtn.addEventListener("click", () => this.send({ type: "eraseNv" }));
    this.progress = el("progress", "factory-progress");
    this.progress.id = "factory-progress";
    this.progress.max = 1;
    this.progress.value = 0;
    this.progress.hidden = true;
    this.progress.setAttribute("aria-label", "Factory reset");
    this.planEl = el("p", "factory-state small");
    this.planEl.id = "factory-state";
    this.planEl.setAttribute("role", "status");
    this.startEl = el("p", "start-state muted small");
    this.startEl.id = "start-state";
    const note = el("p", "muted small", sequenceText());
    const row = el("div", "power-row");
    row.append(this.sw, this.resetBtn, this.factoryBtn, this.eraseBtn);
    const head = el("div", "power-head");
    head.append(el("h3", "", "Power and reset"), this.swSub);
    host.replaceChildren(head, row, this.progress, this.planEl, this.startEl, note);
  }

  // A new image: on a development board the supply is the ESP32-C3's GPIO0.
  reset(devboard: boolean): void {
    this.swLabel.textContent = devboard ? "TLSR8258 supply" : "Mains";
    this.swSub.textContent = devboard ? "The ESP32-C3 is not emulated: this switch is its GPIO0, the enable of the LDO U4 that feeds the TLSR8258" : "The bulb's power, as the wall switch gives it";
    this.running = false;
    this.stopped = false;
    this.after = null;
    this.last = "";
    this.set(true);
  }

  power(on: boolean): void {
    this.send({ type: "power", on });
  }

  private set(on: boolean): void {
    this.on = on;
    this.sw.setAttribute("aria-checked", String(on));
    this.sw.classList.toggle("on", on);
    this.resetBtn.disabled = !on;
  }

  update(o: Float64Array): void {
    this.set((o[O.power] ?? 0) === 1);
    const plan = planText(o);
    const was = this.running;
    this.running = plan !== null;
    const now = o[O.now] ?? 0;
    const joined = (o[O.joined] ?? 0) === 1;
    if (was && !this.running && !this.stopped) this.after = { phase: "leave", until: now + 60_000 };
    if (this.after?.phase === "leave" && !joined) this.after.phase = "join";
    if ((this.after?.phase === "join" && joined) || (this.after && now > this.after.until)) this.after = null;
    this.factoryBtn.textContent = this.running ? "Stop the sequence" : "Factory reset";
    this.progress.hidden = !this.running;
    if (this.running) this.progress.value = (o[O.planDoneMs] ?? 0) / (o[O.planMs] || 1);
    const after = this.after?.phase === "leave" ? "Factory reset: the device starts from its factory settings…" : "Factory reset: the device left its network and looks for one to join…";
    const text = plan ?? (this.after ? after : "");
    if (text !== this.last) {
      this.last = text;
      this.planEl.textContent = text;
    }
    this.startEl.textContent = startLine(o);
  }
}
