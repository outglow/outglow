// What the page draws for the running image: the drawing of a development
// board when the image names one, a bulb lit by its PWM channels when it names
// a bulb board, the bare PWM channels otherwise.
import { drawBars, drawBulb } from "./bulb/view.ts";
import { boardOf } from "./image.ts";
import type { Frame } from "./status.ts";

export interface ImageInfo {
  board: string | null;
  kind: string;
  devboard: string | null;
  ours: boolean;
  /** Header pins the image reads as push buttons to GND (a sensor's), drawn off the board. */
  buttons?: string[];
}

// What a drawing lets one do to the chip, as on the real board.
export type BoardAction = { type: "power"; on: boolean } | { type: "reset" } | { type: "hold"; pin: number; level: -1 | 0 | 1 };

export interface View {
  update(f: Frame): void;
  destroy(): void;
  highlight?(pin: string | null): void;
  onPin?(cb: (pin: string | null) => void): void;
  onAction?(cb: (a: BoardAction) => void): void;
  showHold?(pin: number, level: -1 | 0 | 1): void;
}

export type ViewMaker = (host: HTMLElement, info: ImageInfo) => View;

const DRAWINGS: Record<string, ViewMaker> = {};

export function registerDrawing(name: string, make: ViewMaker): void {
  DRAWINGS[name] = make;
}

export type ViewKind = "drawing" | "bulb" | "bars";

// Which view a board gets: every board of the table has one of the first two,
// a board the page does not know the bars.
export function viewKind(info: Pick<ImageInfo, "board" | "devboard">): ViewKind {
  if (info.devboard) return DRAWINGS[info.devboard] ? "drawing" : "bars";
  return boardOf(info.board)?.channels.length ? "bulb" : "bars";
}

export function makeView(host: HTMLElement, info: ImageInfo): View {
  switch (viewKind(info)) {
    case "drawing":
      return DRAWINGS[info.devboard!]!(host, info);
    case "bulb":
      return drawBulb(host, boardOf(info.board)!, () => {});
    case "bars":
      return drawBars(host);
  }
}
