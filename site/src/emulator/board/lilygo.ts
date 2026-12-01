import { registerDrawing } from "../view.ts";
import data from "./lilygo-t-zigbee.json";
import { drawBoard, type BoardData } from "./drawing.ts";

export const LILYGO = data as unknown as BoardData;

registerDrawing(LILYGO.id, (host, info) => drawBoard(host, LILYGO, info));
