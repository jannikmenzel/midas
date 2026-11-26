import { DatabaseSync } from "node:sqlite";
import { existsSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const out = process.argv[2];
if (!out) {
  console.error("usage: node scripts/demo-data.mjs <path/to/midas.db>");
  process.exit(1);
}

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const TODAY = "2026-11-25";
const NOW = "2026-11-25T09:00:00Z";

let seed = 20261125;
const rand = () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const between = (lo, hi) => lo + rand() * (hi - lo);
const pick = (list) => list[Math.floor(rand() * list.length)];
const cents = (euros) => Math.round(euros * 100);

const iso = (d) => d.toISOString().slice(0, 10);
const day = (y, m, d) => {
  const last = new Date(Date.UTC(y, m, 0)).getUTCDate();
  return iso(new Date(Date.UTC(y, m - 1, Math.min(d, last))));
};
const addDays = (date, n) => iso(new Date(Date.parse(date) + n * 86400000));
const months = (from, to) => {
  const list = [];
  let [y, m] = from.split("-").map(Number);
  const [ty, tm] = to.split("-").map(Number);
  while (y < ty || (y === ty && m <= tm)) {
    list.push([y, m]);
    m++;
    if (m > 12) {
      m = 1;
      y++;
    }
  }
  return list;
};

for (const suffix of ["", "-wal", "-shm"]) if (existsSync(out + suffix)) rmSync(out + suffix);
mkdirSync(dirname(out), { recursive: true });
const db = new DatabaseSync(out);
db.exec(readFileSync(join(root, "src-tauri/migrations/0.1.0.sql"), "utf8"));
db.exec("PRAGMA user_version = 1");

const setting = db.prepare("INSERT INTO settings (key, value) VALUES (?, ?)");
setting.run("language", "en");
setting.run("quotes_enabled", "0");
setting.run("check_updates", "0");

const account = db.prepare(
  "INSERT INTO accounts (id, name, kind, institution, iban, opening_balance_cents, color, sort, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
);
account.run("giro", "Girokonto", "checking", "DKB", "DE89370400440532013000", cents(2140), "#4f7a8a", 1, NOW);
account.run("savings", "Tagesgeld", "savings", "ING", "DE02120300000000202051", cents(8500), "#2b7c64", 2, NOW);
account.run("card", "Credit card", "credit_card", "DKB", null, 0, "#8c5a8f", 3, NOW);
account.run("depot", "Depot", "depot", "Scalable Capital", null, 0, "#a3842c", 4, NOW);
account.run("car", "VW Golf", "vehicle", null, null, 0, "#7d879c", 5, NOW);
account.run("loan", "Car loan", "loan", "Santander", null, 0, "#c25b4a", 6, NOW);

let txSeq = 0;
const nextTx = () => `t${String(++txSeq).padStart(5, "0")}`;
const tx = db.prepare(
  `INSERT INTO transactions (id, account_id, date, amount_cents, counterparty, purpose, category_id, contract_id, status, created_at, updated_at)
   VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
);
let cardMonth = 0;
const book = (accountId, date, amount, counterparty, category, { purpose = null, contract = null, status = "booked" } = {}) => {
  if (date > TODAY) return;
  if (accountId === "card") cardMonth += amount;
  tx.run(nextTx(), accountId, date, amount, counterparty, purpose, category, contract, status, NOW, NOW);
};
const peer = db.prepare("UPDATE transactions SET transfer_peer_id = ? WHERE id = ?");
const transfer = (from, to, date, amount, purpose) => {
  if (date > TODAY) return;
  const a = nextTx();
  const b = nextTx();
  tx.run(a, from, date, -amount, null, purpose, "transfer", null, "booked", NOW, NOW);
  tx.run(b, to, date, amount, null, purpose, "transfer", null, "booked", NOW, NOW);
  peer.run(b, a);
  peer.run(a, b);
};

const contract = db.prepare(
  `INSERT INTO contracts (id, name, category_id, account_id, amount_cents, frequency, first_due, start_date, min_term_months, renewal_months, notice_value, notice_unit, status, match_counterparty, created_at, updated_at)
   VALUES (?, ?, ?, 'giro', ?, ?, ?, ?, ?, ?, ?, ?, 'active', ?, ?, ?)`,
);
const contracts = [
  ["rent", "Rent", "rent", -1150, "monthly", "2025-06-01", "Hausverwaltung", { start: "2023-04-01", notice: [3, "months"] }],
  ["salary", "Salary", "salary", 3850, "monthly", "2025-06-25", "Nordlicht", {}],
  ["power", "Ostrom", "utilities", -62, "monthly", "2025-06-15", "Ostrom", { start: "2025-01-15", min: 1, renewal: 1, notice: [30, "days"] }],
  ["water", "Stadtwerke", "utilities", -84, "monthly", "2025-06-05", "Stadtwerke", {}],
  ["internet", "Telekom MagentaZuhause", "internet-phone", -39.95, "monthly", "2025-06-10", "Telekom", { start: "2024-08-10", min: 24, renewal: 1, notice: [1, "months"] }],
  ["mobile", "Congstar", "internet-phone", -15, "monthly", "2025-06-20", "congstar", { start: "2024-02-20", min: 1, renewal: 1, notice: [30, "days"] }],
  ["netflix", "Netflix", "streaming", -13.99, "monthly", "2025-06-12", "NETFLIX", {}],
  ["spotify", "Spotify", "streaming", -10.99, "monthly", "2025-06-03", "Spotify", {}],
  ["icloud", "iCloud+", "software", -2.99, "monthly", "2025-06-08", "Apple.com", {}],
  ["ticket", "Deutschlandticket", "public-transport", -58, "monthly", "2025-06-01", "DB Vertrieb", { notice: [10, "days"] }],
  ["car-insurance", "Car insurance", "insurance", -98.4, "quarterly", "2025-07-01", "HUK-Coburg", { start: "2024-01-01", min: 12, renewal: 12, notice: [1, "months"] }],
  ["liability", "Liability insurance", "insurance", -64.2, "yearly", "2026-03-15", "Getsafe", {}],
  ["loan-rate", "Car loan", "fees", -310, "monthly", "2025-06-15", "Santander", { start: "2024-03-15", min: 48 }],
];
for (const [id, name, category, amount, frequency, first, matcher, o] of contracts) {
  contract.run(id, name, category, cents(amount), frequency, first, o.start ?? null, o.min ?? null, o.renewal ?? null, o.notice?.[0] ?? null, o.notice?.[1] ?? null, matcher, NOW, NOW);
}

const groceries = ["REWE Markt", "EDEKA Center", "Lidl", "Aldi Nord", "Kaufland", "Alnatura"];
const dining = ["Café Kranich", "Pizzeria Da Mario", "Bäckerei Wendl", "Vapiano", "Ramen Kazu", "Burger Werk"];
const fuel = ["Aral", "Shell", "Jet Tankstelle"];
const shopping = [
  ["Amazon EU S.a r.l.", "online-shopping", 12, 85],
  ["Zalando SE", "clothing", 35, 120],
  ["dm-drogerie markt", "personal-care", 8, 34],
  ["MediaMarkt", "electronics", 25, 190],
  ["IKEA Deutschland", "household", 30, 160],
  ["Thalia", "hobbies", 12, 40],
  ["Decathlon", "sports", 20, 90],
  ["Shop Apotheke", "pharmacy", 9, 30],
];

for (const [y, m] of months("2025-06", "2026-11")) {
  book("giro", day(y, m, 1), cents(-1150), "Hausverwaltung Berger", "rent", { purpose: "Miete Wohnung 3.OG links", contract: "rent" });
  book("giro", day(y, m, 25), cents(3850 + (m === 11 ? 2400 : 0)), "Nordlicht Software GmbH", "salary", {
    purpose: m === 11 ? "Gehalt und Weihnachtsgeld" : "Gehalt",
    contract: "salary",
  });
  book("giro", day(y, m, 15), cents(y === 2026 && m >= 3 ? -66 : -62), "Ostrom GmbH", "utilities", { contract: "power" });
  book("giro", day(y, m, 5), cents(-84), "Stadtwerke Leipzig", "utilities", { purpose: "Abschlag Wasser und Wärme", contract: "water" });
  book("giro", day(y, m, 10), cents(-39.95), "Telekom Deutschland GmbH", "internet-phone", { contract: "internet" });
  book("giro", day(y, m, 20), cents(-15), "congstar GmbH", "internet-phone", { contract: "mobile" });
  book("giro", day(y, m, 12), cents(y === 2026 && m >= 10 ? -15.99 : -13.99), "NETFLIX.COM", "streaming", { contract: "netflix" });
  book("giro", day(y, m, 3), cents(-10.99), "Spotify AB", "streaming", { contract: "spotify" });
  book("giro", day(y, m, 8), cents(-2.99), "Apple.com/bill", "software", { contract: "icloud" });
  book("giro", day(y, m, 1), cents(-58), "DB Vertrieb GmbH", "public-transport", { purpose: "Deutschlandticket", contract: "ticket" });
  book("giro", day(y, m, 15), cents(-310), "Santander Consumer Bank", "fees", { purpose: "Rate Autokredit", contract: "loan-rate" });
  book("giro", day(y, m, 4), cents(-29.9), "Urban Sports Club", "memberships");
  if ([1, 4, 7, 10].includes(m)) book("giro", day(y, m, 1), cents(-98.4), "HUK-Coburg", "insurance", { purpose: "Kfz-Versicherung", contract: "car-insurance" });
  if (m === 3) book("giro", day(y, m, 15), cents(-64.2), "Getsafe Insurance", "insurance", { contract: "liability" });
  transfer("giro", "savings", day(y, m, 2), cents(300), "Sparen");
  book("giro", day(y, m, 2), cents(-500), "Scalable Capital", "savings", { purpose: "Sparplan" });
  book("savings", day(y, m, 28), cents(between(18, 26)), "ING", "investment-income", { purpose: "Zinsgutschrift" });

  for (let i = 0, n = 7 + Math.floor(rand() * 4); i < n; i++) {
    book("giro", day(y, m, 1 + Math.floor(rand() * 28)), cents(-between(9, 96)), pick(groceries), "groceries");
  }
  for (let i = 0, n = 3 + Math.floor(rand() * 4); i < n; i++) {
    book("card", day(y, m, 1 + Math.floor(rand() * 28)), cents(-between(6, 58)), pick(dining), "dining");
  }
  for (let i = 0; i < 2; i++) book("giro", day(y, m, 6 + i * 13), cents(-between(52, 78)), pick(fuel), "fuel");
  for (let i = 0, n = 2 + Math.floor(rand() * 3); i < n; i++) {
    const [name, category, lo, hi] = pick(shopping);
    book("card", day(y, m, 1 + Math.floor(rand() * 28)), cents(-between(lo, hi)), name, category);
  }
  if (rand() < 0.5) book("giro", day(y, m, 1 + Math.floor(rand() * 28)), cents(-between(40, 120)), "Lieferando", "delivery");
  if (m === 8 || m === 4) {
    book("card", day(y, m, 9), cents(-between(240, 420)), "Lufthansa", "travel", { purpose: "Flug" });
    book("card", day(y, m, 11), cents(-between(380, 640)), "Airbnb", "travel");
  }
  if (m === 12) book("giro", day(y, m, 16), cents(-150), "Ärzte ohne Grenzen", "gifts-donations", { purpose: "Spende" });
  if (cardMonth < 0 && day(y, m, 27) <= TODAY) {
    transfer("giro", "card", day(y, m, 27), -cardMonth, "Kreditkartenabrechnung");
    cardMonth = 0;
  }
}
book("giro", "2026-11-25", cents(-47.3), "REWE Markt", "groceries", { status: "pending" });
book("giro", "2026-11-24", cents(-12.5), "Café Kranich", "dining");

const security = db.prepare("INSERT INTO securities (id, name, isin, symbol, kind, currency, created_at) VALUES (?, ?, ?, ?, ?, 'EUR', ?)");
const papers = [
  ["vwce", "Vanguard FTSE All-World", "IE00BK5BQT80", "VWCE.DE", "etf", 98, 0.0045, 0.018],
  ["em", "iShares Core MSCI EM IMI", "IE00BKM4GZ66", "IS3N.DE", "etf", 29, 0.002, 0.022],
  ["aapl", "Apple", "US0378331005", "APC.DE", "stock", 190, 0.003, 0.035],
  ["msft", "Microsoft", "US5949181045", "MSF.DE", "stock", 395, 0.0035, 0.03],
  ["bund", "Bund 2,2 % 2034", "DE000BU2Z023", null, "bond", 97.5, 0.0002, 0.003],
  ["dws", "DWS Top Dividende", "DE0009848119", null, "fund", 128, 0.0015, 0.015],
  ["gold", "Xetra-Gold", "DE000A0S9GB0", "4GLD.DE", "commodity", 68, 0.004, 0.018],
  ["btc", "Bitcoin", null, "BTC-EUR", "crypto", 58000, 0.005, 0.07],
];
const price = db.prepare("INSERT INTO prices (security_id, date, price_micros, source) VALUES (?, ?, ?, 'manual')");
const prices = {};
for (const [id, name, isin, symbol, kind, start, drift, vol] of papers) {
  security.run(id, name, isin, symbol, kind, NOW);
  let p = start;
  const series = {};
  for (let d = "2024-06-03"; d <= TODAY; d = addDays(d, 7)) {
    p *= 1 + drift + (rand() - 0.5) * 2 * vol;
    series[d] = p;
    price.run(id, d, Math.round(p * 1e6));
  }
  if (!(TODAY in series)) {
    p *= 1 + (rand() - 0.4) * 0.02;
    series[TODAY] = p;
    price.run(id, TODAY, Math.round(p * 1e6));
  }
  prices[id] = series;
}
const priceOn = (id, date) => {
  const dates = Object.keys(prices[id]).filter((d) => d <= date);
  return prices[id][dates.at(-1) ?? Object.keys(prices[id])[0]];
};

let tradeSeq = 0;
const trade = db.prepare(
  "INSERT INTO trades (id, account_id, security_id, date, kind, quantity, price_micros, amount_cents, fees_cents, taxes_cents, created_at) VALUES (?, 'depot', ?, ?, ?, ?, ?, ?, ?, ?, ?)",
);
const record = (id, date, kind, quantity, priceMicros, amount, fees, taxes) =>
  trade.run(`o${String(++tradeSeq).padStart(4, "0")}`, id, date, kind, quantity, priceMicros, amount, fees, taxes, NOW);
const buy = (id, date, { euros, units, fees = 0 }) => {
  const p = priceOn(id, date);
  record(id, date, "buy", Math.round((units ?? euros / p) * 1e8), Math.round(p * 1e6), 0, cents(fees), 0);
};
for (const [y, m] of months("2024-06", "2026-11")) {
  const date = day(y, m, 2);
  if (date > TODAY) continue;
  buy("vwce", date, { euros: 400 });
  buy("em", date, { euros: 100 });
}
buy("aapl", "2024-09-10", { units: 10, fees: 0.99 });
buy("aapl", "2025-04-08", { units: 5, fees: 0.99 });
buy("msft", "2025-01-15", { units: 6, fees: 0.99 });
buy("bund", "2024-07-03", { units: 50, fees: 4.9 });
buy("dws", "2024-10-01", { euros: 3000, fees: 0 });
buy("gold", "2025-03-12", { units: 40, fees: 0.99 });
buy("btc", "2025-06-20", { units: 0.025, fees: 1.5 });
buy("btc", "2026-01-14", { units: 0.015, fees: 1.5 });
record("aapl", "2026-02-12", "sell", 4e8, Math.round(priceOn("aapl", "2026-02-12") * 1e6), 0, cents(0.99), cents(38.4));
for (const [y, m] of months("2024-11", "2026-11")) {
  if (![2, 5, 8, 11].includes(m)) continue;
  const date = day(y, m, 15);
  if (date > TODAY) continue;
  record("aapl", date, "dividend", 0, 0, cents(date < "2025-04-08" ? 2.3 : date < "2026-02-12" ? 3.45 : 2.53), 0, cents(0.6));
  if (date >= "2025-02-15") record("msft", date, "dividend", 0, 0, cents(4.62), 0, cents(1.2));
}
for (const date of ["2025-02-15", "2026-02-15"]) record("bund", date, "dividend", 0, 0, cents(110), 0, cents(29.01));
for (const date of ["2025-03-20", "2026-03-20"]) record("dws", date, "dividend", 0, 0, cents(date < "2026" ? 72.4 : 78.9), 0, cents(date < "2026" ? 13.36 : 14.56));

const valuation = db.prepare("INSERT INTO valuations (id, account_id, date, value_cents) VALUES (?, ?, ?, ?)");
let valSeq = 0;
for (const [y, m] of months("2024-06", "2026-11")) {
  const date = day(y, m, 1);
  const age = (y - 2024) * 12 + m - 6;
  valuation.run(`v${++valSeq}`, "loan", date, cents(Math.max(0, 14200 - age * 285)));
  if (m % 3 === 0) valuation.run(`v${++valSeq}`, "car", date, cents(21500 - age * 190));
}

db.close();
console.log(`demo database written to ${out}`);
