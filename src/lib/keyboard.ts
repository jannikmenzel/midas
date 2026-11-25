import { isTouch } from "./platform";

export function trackKeyboard() {
  if (!isTouch()) return;
  const keyboard = (navigator as Navigator & { virtualKeyboard?: { overlaysContent: boolean } }).virtualKeyboard;
  if (keyboard) keyboard.overlaysContent = true;
  const viewport = window.visualViewport;
  if (!viewport) return;
  const root = document.documentElement;
  let open = false;
  const update = () => {
    const height = Math.max(0, Math.round(window.innerHeight - viewport.height - viewport.offsetTop));
    root.style.setProperty("--kb", `${height}px`);
    const next = height > 80;
    root.toggleAttribute("data-keyboard", next);
    if (next && !open) requestAnimationFrame(() => (document.activeElement as HTMLElement | null)?.scrollIntoView?.({ block: "nearest" }));
    open = next;
  };
  viewport.addEventListener("resize", update);
  viewport.addEventListener("scroll", update);
  update();
}
