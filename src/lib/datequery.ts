import { date } from "./format";
import { locale } from "./i18n";

export interface DateQuery {
  from: string;
  to: string;
  label: string;
  rest: string;
}

const MONTHS: [string[], string[]][] = [
  [["januar", "january"], ["jan"]],
  [["februar", "february"], ["feb"]],
  [["märz", "maerz", "march"], ["mär", "mrz", "mar"]],
  [["april"], ["apr"]],
  [["mai", "may"], []],
  [["juni", "june"], ["jun"]],
  [["juli", "july"], ["jul"]],
  [["august"], ["aug"]],
  [["september"], ["sept", "sep"]],
  [["oktober", "october"], ["okt", "oct"]],
  [["november"], ["nov"]],
  [["dezember", "december"], ["dez", "dec"]],
];

const MONTH_WORD = MONTHS.flatMap(([full, short]) => [...full, ...short])
  .sort((a, b) => b.length - a.length)
  .join("|");
const re = (body: string) => new RegExp(`(?<![\\p{L}\\d])${body}(?![\\p{L}\\d])`, "iu");

const pad = (n: number) => String(n).padStart(2, "0");
const fullYear = (y: string) => (y.length === 2 ? 2000 + Number(y) : Number(y));
const lastDay = (y: number, m: number) => new Date(y, m, 0).getDate();
const validMonth = (m: number) => m >= 1 && m <= 12;
const validDay = (y: number, m: number, d: number) => validMonth(m) && d >= 1 && d <= lastDay(y, m);

function day(y: number, m: number, d: number) {
  const iso = `${y}-${pad(m)}-${pad(d)}`;
  return { from: iso, to: iso, label: date(iso) };
}

function month(y: number, m: number) {
  return {
    from: `${y}-${pad(m)}-01`,
    to: `${y}-${pad(m)}-${pad(lastDay(y, m))}`,
    label: new Date(y, m - 1, 15).toLocaleDateString(locale(), { month: "long", year: "numeric" }),
  };
}

function named(word: string, year: string | undefined, today: Date) {
  const lower = word.toLowerCase();
  const index = MONTHS.findIndex(([full, short]) => full.includes(lower) || short.includes(lower));
  if (index < 0) return null;
  const m = index + 1;
  if (year) return month(fullYear(year), m);
  if (!MONTHS[index][0].includes(lower)) return null;
  return month(today.getFullYear() - (m > today.getMonth() + 1 ? 1 : 0), m);
}

export function parseDateQuery(input: string, today: Date = new Date()): DateQuery | null {
  const text = input.trim();
  if (!text) return null;
  const rules: [RegExp, (g: string[]) => Omit<DateQuery, "rest"> | null][] = [
    [re("(\\d{4})-(\\d{1,2})-(\\d{1,2})"), ([, y, m, d]) => (validDay(+y, +m, +d) ? day(+y, +m, +d) : null)],
    [re("(\\d{1,2})\\.(\\d{1,2})\\.(\\d{4}|\\d{2})"), ([, d, m, y]) => (validDay(fullYear(y), +m, +d) ? day(fullYear(y), +m, +d) : null)],
    [re("(\\d{4})-(\\d{1,2})"), ([, y, m]) => (validMonth(+m) ? month(+y, +m) : null)],
    [re("(\\d{1,2})[./](\\d{4})"), ([, m, y]) => (validMonth(+m) ? month(+y, +m) : null)],
    [re(`(${MONTH_WORD})\\.?(?:\\s+'?(\\d{4}|\\d{2}))?`), ([, word, y]) => named(word, y, today)],
    [re("(19\\d{2}|20\\d{2})"), ([, y]) => ({ from: `${y}-01-01`, to: `${y}-12-31`, label: y })],
  ];
  for (const [pattern, build] of rules) {
    const hit = pattern.exec(text);
    if (!hit) continue;
    const range = build(hit);
    if (!range) {
      if (/\d/.test(hit[0]) && !/\p{L}/u.test(hit[0])) return null;
      continue;
    }
    const rest = `${text.slice(0, hit.index)} ${text.slice(hit.index + hit[0].length)}`.replace(/\s+/g, " ").trim();
    return { ...range, rest };
  }
  return null;
}
