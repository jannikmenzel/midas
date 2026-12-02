import { api, type Range } from "./api";
import { periodRange } from "./format";

export interface Query<T> {
  key: string;
  fn: () => Promise<T>;
}

const monthKey = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;

export const IMPORTS_PAGE_SIZE = 5;

export async function syncableBanks() {
  const [available, list] = await Promise.all([api.fintsAvailable(), api.bankConnections()]);
  return available ? list.filter((c) => c.kind === "fints" && c.accounts.length > 0) : [];
}

export function cashflowStart(): Date {
  const now = new Date();
  return new Date(now.getFullYear(), now.getMonth() - 11, 1);
}

export const queries = {
  accounts: () => ({ key: "accounts", fn: () => api.listAccounts() }),
  categories: () => ({ key: "categories", fn: () => api.listCategories() }),
  rules: () => ({ key: "rules", fn: () => api.listRules() }),
  imports: () => ({ key: "imports", fn: () => api.listImportsPage(IMPORTS_PAGE_SIZE, 0) }),
  syncableBanks: () => ({ key: "syncable_banks", fn: syncableBanks }),
  wealthfolio: () => ({ key: "wealthfolio_info", fn: () => api.wealthfolioInfo() }),
  netWorth: () => ({ key: "net_worth", fn: () => api.netWorth() }),
  reserve: () => ({ key: "emergency_fund", fn: () => api.emergencyFund() }),
  history: (range: Range) => ({ key: `net_worth_history:${range}`, fn: () => api.netWorthHistory(range) }),
  performance: (range: Range) => ({ key: `brokerage_performance:${range}`, fn: () => api.brokeragePerformance(range) }),
  portfolio: () => ({ key: "portfolio", fn: () => api.portfolio() }),
  securities: () => ({ key: "securities", fn: () => api.listSecurities() }),
  trades: () => ({ key: "trades", fn: () => api.listTrades(null) }),
  contracts: () => ({ key: "contracts", fn: () => api.listContracts() }),
  contractOverview: () => ({ key: "contract_overview", fn: () => api.contractOverview() }),
  suggestions: () => ({ key: "contract_suggestions", fn: () => api.contractSuggestions() }),
  monthTotals: (period: "this_month" | "last_month") => {
    const { from, to } = periodRange(period);
    return { key: `month_totals:${from}`, fn: () => api.listTransactions({ from, to, limit: 1 }) };
  },
  spending: () => {
    const { from, to } = periodRange("this_month");
    return { key: `spending:${from}`, fn: () => api.spendingByCategory(from, to) };
  },
  cashflow: () => {
    const from = `${monthKey(cashflowStart())}-01`;
    return { key: `cashflow:${from}`, fn: () => api.cashflow(from, periodRange("this_month").to) };
  },
  cashflowAll: () => ({ key: "cashflow_all", fn: () => api.cashflow("2000-01-01", periodRange("this_month").to) }),
  categoryFlow: (from: string, to: string) => ({ key: `category_flow:${from}:${to}`, fn: () => api.categoryFlow(from, to) }),
  topCounterparties: (from: string, to: string) => ({ key: `top_counterparties:${from}:${to}`, fn: () => api.topCounterparties(from, to) }),
} satisfies Record<string, (...args: never[]) => Query<unknown>>;

export const startQueries = () => [
  queries.accounts(),
  queries.netWorth(),
  queries.monthTotals("this_month"),
  queries.monthTotals("last_month"),
  queries.spending(),
  queries.cashflow(),
  queries.contractOverview(),
];

export const laterQueries = () => [
  queries.categories(),
  queries.contracts(),
  queries.suggestions(),
  queries.portfolio(),
  queries.securities(),
  queries.trades(),
  queries.history("1y"),
  queries.reserve(),
  queries.rules(),
  queries.imports(),
];
