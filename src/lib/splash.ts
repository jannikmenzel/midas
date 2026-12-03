const OUT_MS = 520;
const REVEAL_AFTER_MS = 120;

let shown = !document.getElementById("splash");
let markShown: () => void = () => {};
const revealed: Promise<void> = shown ? Promise.resolve() : new Promise((resolve) => (markShown = resolve));

export const isRevealed = () => shown;
export const whenRevealed = () => revealed;

function reveal() {
  if (shown) return;
  shown = true;
  document.documentElement.classList.remove("booting");
  markShown();
}

function intro(el: HTMLElement): Promise<unknown> {
  const parts = Array.from(el.querySelectorAll(".coin, .wordmark"));
  if (parts.length === 0 || typeof parts[0].getAnimations !== "function") return Promise.resolve();
  return Promise.all(parts.flatMap((part) => part.getAnimations()).map((a) => a.finished.catch(() => undefined)));
}

const painted = () => new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));

let gone: Promise<void> | null = null;

export function keepSplashMark() {
  document.getElementById("splash")?.classList.add("handoff");
}

export function dismissSplash(): Promise<void> {
  if (gone) return gone;
  const el = document.getElementById("splash");
  if (!el) {
    reveal();
    return (gone = Promise.resolve());
  }
  gone = intro(el)
    .then(painted)
    .then(
      () =>
        new Promise<void>((resolve) => {
          const remove = () => {
            el.remove();
            reveal();
            resolve();
          };
          el.classList.add("out");
          const out = typeof el.getAnimations === "function" ? el.getAnimations() : null;
          if (!out) {
            setTimeout(reveal, REVEAL_AFTER_MS);
            setTimeout(remove, OUT_MS);
            return;
          }
          Promise.all(out.map((a) => a.ready)).then(() => setTimeout(reveal, REVEAL_AFTER_MS));
          Promise.all(out.map((a) => a.finished.catch(() => undefined))).then(remove);
        }),
    );
  return gone;
}
