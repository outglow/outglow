// The Bluetooth card: a phone with the AwoX app, emulated. What every chip
// advertises (its name, BLE product and address, the RSSI the phone hears it
// at by the model of the places, the phone standing at the coordinator), a
// connection to one of them with the app's mesh login, the app's commands
// (docs/stock-colour.md: the ZCL tunnel on 1912) and the status 0x80 it reads
// back, and the characteristics found, each to read. The PDUs go to the
// frame log as its BLE channel. BLE connection events need cpi 3: at a
// higher cpi the card offers a restart at 3 instead of connecting, and while
// a connection holds the page keeps its cpi.
import { BLE_OP, BLE_STATE, BLE_WHAT, KIND, type ToWorker } from "../protocol.ts";
import type { Rec } from "../records.ts";
import {
  active,
  addrText,
  advertsOf,
  appOf,
  bleOf,
  connectable,
  connectedTo,
  gattOf,
  hueOf,
  levelOf,
  miredsOf,
  propsText,
  ROLE_NAMES,
  satOf,
  STATE_TEXT,
  statusOf,
  statusText,
  type Advert,
  type Ble,
  type Chr,
} from "./model.ts";

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

const button = (text: string, id: string, onClick: () => void, title = ""): HTMLButtonElement => {
  const b = el("button", "small", text);
  b.type = "button";
  b.id = id;
  if (title) b.title = title;
  b.addEventListener("click", onClick);
  return b;
};

const h4 = (n: number): string => `0x${n.toString(16).padStart(4, "0")}`;
const hex = (b: Uint8Array): string => [...b].map((x) => x.toString(16).padStart(2, "0")).join(" ");
const ago = (now: number, t: number): string => `${Math.max(0, (now - t) / 1000).toFixed(1)} s ago`;

export interface BleNames {
  name(node: number): string;
}

/** What the card says of the cpi: null when BLE can connect at it. */
export function cpiText(b: Ble): string | null {
  if (b.cpi <= b.cpiMax) return null;
  return `BLE needs cpi ${b.cpiMax}: at cpi ${b.cpi} the chip's connection events miss their windows. The Zigbee logic stands cpi ${b.cpi}, BLE does not.`;
}

export class BlePanel {
  private readonly scanBody: HTMLElement;
  private readonly scanEmpty: HTMLElement;
  private readonly stateEl: HTMLElement;
  private readonly cpiEl: HTMLElement;
  private readonly cpiText: HTMLElement;
  private readonly cpiBtn: HTMLButtonElement;
  private readonly disconnectBtn: HTMLButtonElement;
  private readonly app: HTMLFieldSetElement;
  private readonly statusEl: HTMLElement;
  private readonly gattBody: HTMLElement;
  private readonly gattWrap: HTMLElement;
  private readonly hue: HTMLInputElement;
  private readonly sat: HTMLInputElement;
  private last: Ble | null = null;
  private now = 0;
  private gattKey = "";
  private scanKey = "";
  private readonly values = new Map<number, string>();
  private readonly valueCells = new Map<number, HTMLElement>();

  constructor(
    host: HTMLElement,
    private readonly send: (m: ToWorker) => void,
    private readonly names: BleNames,
    private readonly restartAt: (cpi: number) => void,
  ) {
    const scan = el("table", "ble-scan");
    scan.id = "ble-scan";
    const head = el("thead");
    const hr = el("tr");
    for (const c of ["Advertiser", "Name", "Product", "Address", "RSSI", "Heard", ""]) hr.append(el("th", "", c));
    head.append(hr);
    this.scanBody = el("tbody");
    scan.append(head, this.scanBody);
    const scanWrap = el("div", "table-wrap");
    scanWrap.append(scan);
    this.scanEmpty = el("p", "muted small", "No chip advertises yet.");

    this.cpiEl = el("div", "ble-cpi");
    this.cpiEl.id = "ble-cpi";
    this.cpiEl.setAttribute("role", "status");
    this.cpiText = el("span", "");
    this.cpiBtn = button("", "ble-cpi-restart", () => {
      if (this.last) this.restartAt(this.last.cpiMax);
    });
    this.cpiEl.append(this.cpiText, this.cpiBtn);
    this.cpiEl.hidden = true;

    this.stateEl = el("p", "ble-state small");
    this.stateEl.id = "ble-state";
    this.stateEl.setAttribute("role", "status");
    this.disconnectBtn = button("Disconnect", "ble-disconnect", () => this.send({ type: "bleDisconnect" }));
    this.disconnectBtn.hidden = true;
    const stateRow = el("div", "ble-state-row");
    stateRow.append(this.stateEl, this.disconnectBtn);

    this.app = el("fieldset", "ble-app");
    this.app.id = "ble-app";
    this.app.disabled = true;
    const legend = el("legend", "", "The AwoX app's commands");
    const cmd = (op: number, a = 0, b = 0) => this.send({ type: "bleCommand", op, a, b });
    const row1 = el("div", "ble-row");
    row1.append(
      button("On", "ble-on", () => cmd(BLE_OP.on)),
      button("Off", "ble-off", () => cmd(BLE_OP.off)),
      button("Toggle", "ble-toggle", () => cmd(BLE_OP.toggle)),
      button("Status", "ble-status-req", () => cmd(BLE_OP.status), "The app's status request (value[0] 2, 0x0a): the bulb answers with its status 0x80"),
    );
    const slider = (label: string, id: string, min: number, max: number, value: number, unit: string, go: (v: number) => void): [HTMLElement, HTMLInputElement] => {
      const wrap = el("label", "ble-slider");
      wrap.htmlFor = id;
      const input = el("input");
      input.type = "range";
      input.id = id;
      input.min = String(min);
      input.max = String(max);
      input.value = String(value);
      const out = el("output", "", `${value}${unit}`);
      input.addEventListener("input", () => (out.textContent = `${input.value}${unit}`));
      input.addEventListener("change", () => go(Number(input.value)));
      wrap.append(el("span", "", label), input, out);
      return [wrap, input];
    };
    const [lw] = slider("Brightness", "ble-level", 0, 100, 100, " %", (p) => cmd(BLE_OP.level, levelOf(p)));
    const [tw] = slider("White temperature", "ble-temp", 0, 100, 50, " %", (p) => cmd(BLE_OP.mireds, miredsOf(p)));
    const [hw, hue] = slider("Hue", "ble-hue", 0, 359, 0, "°", () => this.colour());
    const [sw, sat] = slider("Saturation", "ble-sat", 0, 100, 100, " %", () => this.colour());
    this.hue = hue;
    this.sat = sat;
    const row2 = el("div", "ble-row");
    row2.append(
      button("Animation", "ble-animate", () => cmd(BLE_OP.animate), "Enhanced Move Hue up 0x0C00, as the app's colour sequence"),
      button("Stop", "ble-still", () => cmd(BLE_OP.still)),
      button("Candle on", "ble-candle", () => cmd(BLE_OP.candle)),
      button("Candle off", "ble-steady", () => cmd(BLE_OP.steady)),
    );
    const note = el(
      "p",
      "muted small",
      "As the app sends them: through the ZCL tunnel on 1912, encrypted with the session key of the login. Brightness 0–100 % is level 2–254, white temperature 0–100 % is 153–454 mired, hue and saturation are scaled to 0–254.",
    );
    this.app.append(legend, row1, lw, tw, hw, sw, row2, note);

    this.statusEl = el("p", "ble-last small");
    this.statusEl.id = "ble-last";
    this.statusEl.setAttribute("aria-live", "polite");

    this.gattWrap = el("div", "table-wrap");
    const gatt = el("table", "ble-gatt");
    gatt.id = "ble-gatt";
    const gh = el("thead");
    const ghr = el("tr");
    for (const c of ["Handle", "UUID", "", "Properties", "Value"]) ghr.append(el("th", "", c));
    gh.append(ghr);
    this.gattBody = el("tbody");
    gatt.append(gh, this.gattBody);
    this.gattWrap.append(gatt);
    this.gattWrap.hidden = true;

    const about = el(
      "p",
      "muted small",
      "A phone with the AwoX app, emulated: it scans actively for 0.4 s, connects at an interval of 30 ms, logs in to the bulb's mesh as an unpaired bulb's app does, and turns its notifications on. The RSSI is the model of the network's map with the phone at the coordinator. Every PDU but the empty ones is in the log, layer BLE.",
    );
    host.replaceChildren(el("h3", "", "Advertising"), scanWrap, this.scanEmpty, this.cpiEl, stateRow, this.app, this.statusEl, el("h3", "", "Characteristics"), this.gattWrap, about);
  }

  private colour(): void {
    this.send({ type: "bleCommand", op: BLE_OP.colour, a: hueOf(Number(this.hue.value)), b: satOf(Number(this.sat.value)) });
  }

  reset(): void {
    this.last = null;
    this.gattKey = "";
    this.scanKey = "";
    this.values.clear();
    this.valueCells.clear();
    this.scanBody.replaceChildren();
    this.gattBody.replaceChildren();
    this.gattWrap.hidden = true;
    this.scanEmpty.hidden = false;
    this.statusEl.textContent = "";
    this.stateEl.textContent = STATE_TEXT[BLE_STATE.none]!;
    this.app.disabled = true;
    this.disconnectBtn.hidden = true;
    this.cpiEl.hidden = true;
  }

  /** Whether a connection holds now: the page then keeps its cpi. */
  get holding(): boolean {
    return this.last !== null && active(this.last.state);
  }

  private connect(node: number): void {
    this.send({ type: "bleConnect", node });
  }

  private scanRows(list: Advert[], b: Ble): void {
    const busy = active(b.state);
    const blocked = b.cpi > b.cpiMax;
    const key = list.map((a) => `${a.node}/${a.flags}/${a.name}/${a.product}/${a.addr}/${a.rssi}`).join(",") + `|${busy}|${blocked}`;
    if (key !== this.scanKey) {
      this.scanKey = key;
      this.scanBody.replaceChildren(
        ...list.map((a) => {
          const tr = el("tr");
          tr.dataset.node = String(a.node);
          const go = button(connectedTo(a) ? "Connected" : "Connect", `ble-connect-${a.node}`, () => this.connect(a.node));
          go.disabled = busy || blocked || !connectable(a);
          if (blocked) go.title = cpiText(b) ?? "";
          const cells = [
            this.names.name(a.node),
            a.name || "–",
            h4(a.product),
            `${addrText(a.addr)}${a.mesh === null ? "" : ` · mesh ${h4(a.mesh)}`}`,
            `${a.rssi} dBm`,
            "",
          ];
          for (const c of cells) tr.append(el("td", "", c));
          const td = el("td");
          td.append(go);
          tr.append(td);
          return tr;
        }),
      );
    }
    const rows = [...this.scanBody.children];
    for (const [k, a] of list.entries()) {
      const cell = rows[k]?.children[5];
      if (cell) cell.textContent = `${a.count} × · ${ago(this.now, a.t)}`;
    }
    this.scanEmpty.hidden = list.length > 0;
  }

  private gattRows(list: Chr[], ready: boolean): void {
    const key = list.map((c) => `${c.handle}/${c.props}/${c.uuid}`).join(",") + `|${ready}`;
    this.gattWrap.hidden = list.length === 0;
    if (key === this.gattKey) return;
    this.gattKey = key;
    this.valueCells.clear();
    this.gattBody.replaceChildren(
      ...list.map((c) => {
        const tr = el("tr");
        const value = el("span", "ble-value", this.values.get(c.handle) ?? "");
        this.valueCells.set(c.handle, value);
        const read = button("Read", `ble-read-${c.handle}`, () => this.send({ type: "bleRead", handle: c.handle }));
        read.disabled = !ready || !(c.props & 0x02);
        tr.append(el("td", "", h4(c.handle)), el("td", "ble-uuid", c.uuid), el("td", "small", c.role === null ? "" : (ROLE_NAMES[c.role] ?? "")), el("td", "small", propsText(c.props)));
        const td = el("td");
        td.append(read, value);
        tr.append(td);
        return tr;
      }),
    );
  }

  /** The records of the BLE central: a read's response goes into its row of the table. */
  records(recs: Rec[]): void {
    for (const r of recs) {
      if (r.kind !== KIND.bleApp) continue;
      const a = appOf(r);
      if (a.what === BLE_WHAT.att) {
        const text = a.data[0] === 0x0b ? hex(a.data.subarray(1)) || "(empty)" : `error ${hex(a.data)}`;
        this.values.set(a.handle, text);
        const cell = this.valueCells.get(a.handle);
        if (cell) cell.textContent = text;
      } else if (a.what === BLE_WHAT.status && this.last) {
        this.last.status = statusOf(r.t, a.data);
      }
    }
  }

  update(t: Float64Array, adverts: Uint8Array, gatt: Uint8Array, now: number): void {
    const b = bleOf(t);
    this.last = b;
    this.now = now;
    this.scanRows(advertsOf(adverts), b);
    const ready = b.state === BLE_STATE.ready;
    this.gattRows(gattOf(gatt), ready);
    const cpi = cpiText(b);
    this.cpiEl.hidden = cpi === null;
    if (cpi !== null) {
      this.cpiText.textContent = cpi;
      this.cpiBtn.textContent = `Restart at cpi ${b.cpiMax}`;
    }
    const who = b.node >= 0 ? this.names.name(b.node) : "";
    let text = STATE_TEXT[b.state] ?? `state ${b.state}`;
    if (b.state !== BLE_STATE.none && who) text = `${who}${b.addr === null ? "" : ` (${addrText(b.addr)})`}: ${text}`;
    if (active(b.state) && b.state !== BLE_STATE.connecting) {
      text += ` · ${b.events.toLocaleString("en-US")} connection events at ${b.intervalMs} ms · ${b.rssi} dBm`;
      text += ` · the cpi stays ${b.cpi} while connected`;
    }
    this.stateEl.textContent = text;
    this.disconnectBtn.hidden = !active(b.state);
    this.app.disabled = !ready;
    this.statusEl.textContent = b.status
      ? `Status 0x80, ${ago(now, b.status.t)}: ${statusText(b.status)} (${b.statuses} received, ${b.commands} commands sent)`
      : ready
        ? "No status from the bulb yet: a command or Status asks for one."
        : "";
  }
}
