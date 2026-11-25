import { useSyncExternalStore } from "react";

export const MASK = "••••";
const KEY = "privacy-mask";

function read(): boolean {
  try {
    return localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
}

let masked = read();
const listeners = new Set<() => void>();
const notify = () => listeners.forEach((l) => l());

if (typeof window !== "undefined") {
  window.addEventListener("storage", (e) => {
    if (e.key !== KEY) return;
    masked = read();
    notify();
  });
}

export const isMasked = () => masked;

export function setMasked(next: boolean) {
  masked = next;
  try {
    localStorage.setItem(KEY, next ? "1" : "0");
  } catch {
  }
  notify();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function usePrivacy(): [boolean, (next: boolean) => void] {
  return [useSyncExternalStore(subscribe, isMasked), setMasked];
}

export function maskMoney(parts: Intl.NumberFormatPart[]): string {
  let out = "";
  let inNumber = false;
  for (const p of parts) {
    if (p.type === "minusSign" || p.type === "plusSign") continue;
    const numeric = p.type === "integer" || p.type === "group" || p.type === "decimal" || p.type === "fraction";
    if (numeric && !inNumber) out += MASK;
    if (!numeric) out += p.value;
    inNumber = numeric;
  }
  return out;
}
