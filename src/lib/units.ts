import { lang, locale } from "./i18n";
import { isMasked, MASK } from "./privacy";

export const QTY = 100_000_000;
export const MICROS = 1_000_000;

export function parseDecimal(input: string, decimals: number): number | null {
  const s = input.replace(/[^\d.,-]/g, "");
  if (!/\d/.test(s)) return null;
  const negative = s.startsWith("-");
  const body = s.replace(/-/g, "");
  const lastComma = body.lastIndexOf(",");
  const lastDot = body.lastIndexOf(".");
  let normalized = body;
  if (lastComma >= 0 && lastDot >= 0) {
    normalized = lastComma > lastDot ? body.replace(/\./g, "").replace(",", ".") : body.replace(/,/g, "");
  } else if (lastComma >= 0 || lastDot >= 0) {
    const sep = lastComma >= 0 ? "," : ".";
    const parts = body.split(sep);
    const group = lang() === "de" ? "." : ",";
    const thousands = parts.length > 2 || (sep === group && parts[1].length === 3 && decimals <= 2);
    normalized = parts.join(thousands ? "" : ".");
  }
  const [int, frac = ""] = normalized.split(".");
  if (frac.length > decimals) return null;
  const scaled = Number(`${int || "0"}${frac.padEnd(decimals, "0")}`);
  if (!Number.isFinite(scaled)) return null;
  return negative ? -scaled : scaled;
}

export function toInput(value: number | null | undefined, scale: number, maxDecimals: number): string {
  if (value === null || value === undefined) return "";
  const text = (value / scale).toFixed(maxDecimals).replace(/\.?0+$/, "");
  return lang() === "de" ? text.replace(".", ",") : text;
}

export function quantity(q: number): string {
  if (isMasked()) return MASK;
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: 6 }).format(q / QTY);
}

export function price(micros: number, currency = "EUR"): string {
  if (isMasked()) return MASK;
  const units = micros / MICROS;
  const digits = Math.abs(units) < 1 ? 4 : 2;
  return new Intl.NumberFormat(locale(), { style: "currency", currency, minimumFractionDigits: 2, maximumFractionDigits: digits }).format(units);
}

export function percent(value: number | null | undefined, sign = true): string {
  if (value === null || value === undefined || !Number.isFinite(value)) return "–";
  const text = new Intl.NumberFormat(locale(), { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(value);
  return `${sign && value > 0 ? "+" : ""}${text} %`;
}
