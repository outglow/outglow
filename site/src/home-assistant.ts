// The Live recording loops; Pause swaps it for a still
// frame (WCAG 2.2.2). With reduced motion the stills are chosen by media
// queries and the button stays hidden.
const liveShot = document.querySelector<HTMLElement>("#live-shot");
const pauseButton = liveShot?.querySelector<HTMLButtonElement>("button.pause");
if (liveShot && pauseButton && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
  const animated = [...liveShot.querySelectorAll<HTMLSourceElement | HTMLImageElement>("[data-anim]")].map((el) => {
    const url = el instanceof HTMLImageElement ? el.getAttribute("src")! : el.srcset;
    return { el, url, still: url.replace("/ha-live-", "/ha-live-still-") };
  });
  const set = (paused: boolean) => {
    for (const { el, url, still } of animated) {
      if (el instanceof HTMLImageElement) el.src = paused ? still : url;
      else el.srcset = paused ? still : url;
    }
    pauseButton.setAttribute("aria-pressed", String(paused));
    pauseButton.textContent = paused ? "Play" : "Pause";
  };
  pauseButton.hidden = false;
  pauseButton.addEventListener("click", () => set(pauseButton.getAttribute("aria-pressed") !== "true"));
}
