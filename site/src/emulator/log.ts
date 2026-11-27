// The log panel: lines appended as they come, the oldest dropped past a
// limit, radio frames hidden or shown by a class, and the view following the
// end unless the reader scrolled up.
import { KIND, type LogLine } from "./protocol.ts";

export const MAX_LINES = 2000;

const KIND_CLASS: Record<number, string> = {
  [KIND.layers]: "k-frame",
  [KIND.joined]: "k-joined",
  [KIND.reset]: "k-reset",
  [KIND.stopped]: "k-stopped",
  [KIND.world]: "k-world",
  [KIND.firmware]: "k-firmware",
  0: "k-page",
};

export class LogPanel {
  private count = 0;

  constructor(
    private readonly el: HTMLElement,
    private readonly follow: HTMLInputElement,
    frames: HTMLInputElement,
    clear: HTMLButtonElement,
  ) {
    const showFrames = (): void => {
      el.classList.toggle("no-frames", !frames.checked);
    };
    frames.addEventListener("change", showFrames);
    showFrames();
    clear.addEventListener("click", () => this.clear());
    el.addEventListener("scroll", () => {
      const atEnd = el.scrollTop + el.clientHeight >= el.scrollHeight - 8;
      if (follow.checked !== atEnd && document.activeElement === el) follow.checked = atEnd;
    });
  }

  clear(): void {
    this.el.replaceChildren();
    this.count = 0;
  }

  add(lines: readonly LogLine[]): void {
    if (!lines.length) return;
    const frag = document.createDocumentFragment();
    for (const l of lines.slice(-MAX_LINES)) {
      const div = document.createElement("div");
      div.className = KIND_CLASS[l.kind] ?? "k-world";
      div.textContent = l.text;
      frag.append(div);
    }
    this.el.append(frag);
    this.count += Math.min(lines.length, MAX_LINES);
    while (this.count > MAX_LINES && this.el.firstChild) {
      this.el.firstChild.remove();
      this.count--;
    }
    if (this.follow.checked) this.el.scrollTop = this.el.scrollHeight;
  }

  note(text: string): void {
    this.add([{ t: 0, kind: 0, text }]);
  }
}
