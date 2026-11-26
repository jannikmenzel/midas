import type { Route, RouteParams } from "./nav";

interface Entry {
  route?: Route;
  params?: RouteParams;
  depth?: number;
  overlay?: number;
}

const overlays: { token: number; close: () => void }[] = [];
let seq = 0;
let skip = 0;
const waiting: (() => void)[] = [];

const current = (): Entry => (window.history.state as Entry | null) ?? {};
const isDead = (entry: Entry) => entry.overlay !== undefined && !overlays.some((o) => o.token === entry.overlay);

function back() {
  skip++;
  window.history.back();
}

export function startHistory(onRoute: (route: Route, params: RouteParams) => void) {
  if (!current().route) window.history.replaceState({ route: "overview", params: {}, depth: 0 }, "");
  const onPop = (e: PopStateEvent) => {
    if (skip > 0) {
      skip--;
      if (skip === 0) waiting.splice(0).forEach((run) => run());
      return;
    }
    const entry: Entry = e.state ?? {};
    const top = overlays.pop();
    if (top) top.close();
    else onRoute(entry.route ?? "overview", entry.params ?? {});
    if (isDead(entry)) back();
  };
  window.addEventListener("popstate", onPop);
  return () => window.removeEventListener("popstate", onPop);
}

export function navigateTo(route: Route, params: RouteParams) {
  const entry = current();
  const depth = entry.depth ?? 0;
  if (route === "overview" && depth > 0 && entry.overlay === undefined) return back();
  const next: Entry = { route, params, depth: route === "overview" ? depth : 1 };
  if (depth === 0 && route !== "overview") window.history.pushState(next, "");
  else window.history.replaceState(next, "");
}

export function afterBack(run: () => void) {
  setTimeout(() => (skip > 0 ? waiting.push(run) : run()));
}

export function openOverlay(close: () => void): number {
  const token = ++seq;
  overlays.push({ token, close });
  const push = () => {
    if (overlays.some((o) => o.token === token)) window.history.pushState({ ...current(), overlay: token }, "");
  };
  if (skip > 0) waiting.push(push);
  else push();
  return token;
}

export function closeOverlay(token: number) {
  const i = overlays.findIndex((o) => o.token === token);
  if (i < 0) return;
  overlays.splice(i, 1);
  if (isDead(current())) back();
}
