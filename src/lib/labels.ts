import { t, type PickOption } from "@mid/ui";
import { type AccountKind, type Category, type Frequency, type GroupKey, type SecurityKind, type TradeKind } from "./api";
import { de } from "./i18n.de";
import { type MessageKey } from "./i18n";

export function translated(name: string, builtin: boolean): string {
  return builtin && name in de ? t(name as MessageKey) : name;
}

export function categoryName(c: Pick<Category, "name" | "builtin"> | null | undefined): string {
  return c ? translated(c.name, c.builtin) : t("Uncategorized");
}

export const ACCOUNT_KINDS: Record<AccountKind, string> = {
  checking: t("Checking account"),
  savings: t("Savings account"),
  credit_card: t("Credit card"),
  cash: t("Cash"),
  depot: t("Brokerage account"),
  crypto: t("Crypto"),
  loan: t("Loan"),
  property: t("Real estate"),
  vehicle: t("Vehicle"),
  other: t("Other asset"),
};

export const SECURITY_KINDS: Record<SecurityKind, string> = {
  stock: t("Stock"),
  etf: t("ETF"),
  fund: t("Fund"),
  bond: t("Bond"),
  crypto: t("Crypto"),
  commodity: t("Commodity"),
  other: t("Other"),
};

export const TRADE_KINDS: Record<TradeKind, string> = {
  buy: t("Buy"),
  sell: t("Sell"),
  dividend: t("Dividend"),
  split: t("Split"),
};

export const GROUPS: Record<GroupKey, string> = {
  cash: t("Cash & accounts"),
  investments: t("Investments"),
  tangible: t("Tangible assets"),
  liabilities: t("Liabilities"),
};

export const FREQUENCIES: Record<Frequency, string> = {
  weekly: t("Weekly"),
  biweekly: t("Every 2 weeks"),
  monthly: t("Monthly"),
  quarterly: t("Quarterly"),
  half_yearly: t("Every 6 months"),
  yearly: t("Yearly"),
  custom: t("Every X days"),
};

export function categoryOptions(categories: Category[], kinds?: Category["kind"][], none?: string): PickOption[] {
  const byId = new Map(categories.map((c) => [c.id, c]));
  const options: PickOption[] = categories
    .filter((c) => !kinds || kinds.includes(c.kind))
    .map((c) => {
      const parent = c.parent_id ? byId.get(c.parent_id) : undefined;
      return { value: c.id, label: parent ? `${categoryName(parent)} › ${categoryName(c)}` : categoryName(c), color: c.color };
    });
  return none ? [{ value: "", label: none }, ...options] : options;
}

export const COLORS = [
  "#b24d44",
  "#c27c3a",
  "#a3842c",
  "#6b7f3a",
  "#4f8a45",
  "#3f8a6e",
  "#3a8a8a",
  "#4f7a8a",
  "#4a77b0",
  "#5d6b99",
  "#6e5fa6",
  "#8c5a8f",
  "#b0608f",
  "#b5566a",
  "#8a6a4f",
  "#7d879c",
];
export const DEFAULT_COLOR = "#a3842c";

export function valuedByHand(kind: AccountKind): boolean {
  return kind === "loan" || kind === "property" || kind === "vehicle" || kind === "other";
}
