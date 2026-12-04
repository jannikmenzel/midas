import { invoke } from "@tauri-apps/api/core";

export function errorMessage(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return JSON.stringify(e);
}

export interface Settings {
  language: string;
  quotes_enabled: boolean;
  quotes_refreshed_at: string | null;
  check_updates: boolean;
  onboarded: boolean;
}

export interface McpAccess {
  read_only: boolean;
}

export interface McpSetup {
  server_path: string;
  server_exists: boolean;
  claude_code_command: string;
  desktop_config_path: string | null;
  desktop_configured: boolean;
  desktop_snippet: string;
}

export type SyncMode = "auto" | "keep_local" | "keep_remote";
export type SyncOutcome = "up_to_date" | "uploaded" | "downloaded" | "conflict";

export interface Biometrics {
  available: boolean;
  enabled: boolean;
}

export interface SyncInfo {
  url: string;
  user: string;
  has_password: boolean;
  configured: boolean;
  synced_at: string | null;
}

export interface SyncInput {
  url: string;
  user: string;
  password: string | null;
}

export interface SyncReport {
  outcome: SyncOutcome;
  info: SyncInfo;
}

export interface Release {
  version: string;
  notes: { title: string; items: string[] }[];
}

export interface UpdateStatus {
  current: string;
  available: Release | null;
  download: boolean;
}

export type AccountKind = "checking" | "savings" | "credit_card" | "cash" | "depot" | "crypto" | "loan" | "property" | "vehicle" | "other";

export interface Account {
  id: string;
  name: string;
  kind: AccountKind;
  institution: string | null;
  iban: string | null;
  currency: string;
  opening_balance_cents: number;
  color: string;
  in_net_worth: boolean;
  archived: boolean;
  balance_cents: number;
  transaction_count: number;
}

export interface AccountInput {
  id?: string | null;
  name: string;
  kind: AccountKind;
  institution: string | null;
  iban: string | null;
  currency: string;
  opening_balance_cents: number;
  color: string;
  in_net_worth: boolean;
  archived: boolean;
}

export type CategoryKind = "expense" | "income" | "transfer";

export interface Category {
  id: string;
  parent_id: string | null;
  name: string;
  kind: CategoryKind;
  color: string;
  builtin: boolean;
  transaction_count: number;
}

export interface CategoryInput {
  id?: string | null;
  parent_id: string | null;
  name: string;
  kind: CategoryKind;
  color: string;
}

export type CategorySource = "manual" | "transfer" | "rule" | "contract" | "merchant" | "keyword";

export type RuleOrigin = "manual" | "review" | "rename" | "learned";

export interface Transaction {
  id: string;
  account_id: string;
  account_name: string;
  account_color: string;
  date: string;
  value_date: string | null;
  amount_cents: number;
  currency: string;
  counterparty: string | null;
  counterparty_iban: string | null;
  purpose: string | null;
  note: string | null;
  category_id: string | null;
  category_name: string | null;
  category_color: string | null;
  category_builtin: boolean;
  category_kind: CategoryKind | null;
  category_source: CategorySource | null;
  category_locked: boolean;
  rule_id: string | null;
  rule_name: string | null;
  name: string | null;
  contract_id: string | null;
  contract_name: string | null;
  contract_locked: boolean;
  transfer_peer_id: string | null;
  refund_peer_id: string | null;
  transfer_account_id: string | null;
  transfer_account_name: string | null;
  status: "booked" | "pending";
  source: string;
  imported: boolean;
  mirror: boolean;
  learned: number;
  renamed: number;
}

export function canResetTransaction(tx: Transaction): boolean {
  return tx.category_locked || tx.contract_locked || tx.category_source === "manual";
}

export interface TransactionInput {
  id?: string | null;
  account_id: string;
  date: string;
  value_date: string | null;
  amount_cents: number;
  counterparty: string | null;
  counterparty_iban: string | null;
  purpose: string | null;
  note: string | null;
  category_id: string | null;
  contract_id: string | null;
  status: "booked" | "pending";
  transfer_account_id: string | null;
  name: string | null;
}

export type TransactionKind = "in" | "out" | "transfer";

export interface TransactionFilter {
  search?: string;
  account_ids?: string[];
  category_ids?: string[];
  from?: string;
  to?: string;
  uncategorized?: boolean;
  kinds?: TransactionKind[];
  contract_id?: string;
  limit?: number;
  offset?: number;
}

export interface TransactionPage {
  items: Transaction[];
  total_count: number;
  excluded_count: number;
  income_cents: number;
  expense_cents: number;
}

export interface BulkEdit {
  ids: string[];
  set_category?: boolean;
  category_id?: string | null;
  set_contract?: boolean;
  contract_id?: string | null;
}

export interface CategorySpend {
  id: string | null;
  name: string | null;
  color: string | null;
  builtin: boolean;
  cents: number;
}

export interface MonthFlow {
  month: string;
  income_cents: number;
  expense_cents: number;
}

export interface CategoryFlow {
  month: string;
  id: string | null;
  name: string | null;
  color: string | null;
  builtin: boolean;
  income_cents: number;
  expense_cents: number;
}

export interface CounterpartyFlow {
  name: string;
  income_cents: number;
  expense_cents: number;
  count: number;
}

export interface Rule {
  id: string;
  name: string;
  enabled: boolean;
  match_counterparty: string | null;
  match_purpose: string | null;
  match_iban: string | null;
  match_account_id: string | null;
  direction: "any" | "in" | "out";
  min_cents: number | null;
  max_cents: number | null;
  set_name: string | null;
  set_category_id: string | null;
  origin: RuleOrigin;
  matches: number;
}

export interface RuleInput {
  id?: string | null;
  name: string;
  enabled: boolean;
  match_counterparty: string | null;
  match_purpose: string | null;
  match_iban: string | null;
  match_account_id: string | null;
  direction: "any" | "in" | "out";
  min_cents: number | null;
  max_cents: number | null;
  set_name: string | null;
  set_category_id: string | null;
}

export type Deleted = { deleted: string[]; peers_deleted: string[]; peers_unlinked: string[] };

export type CsvMapping = {
  delimiter: string;
  header_row: number | null;
  date_col: number | null;
  value_date_col: number | null;
  amount_col: number | null;
  debit_col: number | null;
  credit_col: number | null;
  counterparty_col: number | null;
  recipient_col: number | null;
  sender_col: number | null;
  iban_col: number | null;
  purpose_col: number | null;
  currency_col: number | null;
  balance_col: number | null;
  status_col: number | null;
  code_col: number | null;
  related_col: number | null;
  creditor_col: number | null;
  mandate_col: number | null;
  format: string | null;
};

export type TradeMapping = {
  delimiter: string;
  decimal: string;
  header_row: number | null;
  date_col: number | null;
  kind_col: number | null;
  isin_col: number | null;
  name_col: number | null;
  quantity_col: number | null;
  price_col: number | null;
  amount_col: number | null;
  fees_col: number | null;
  taxes_col: number | null;
  format: string | null;
};

export interface ImportPreview {
  rows: string[][];
  format: string | null;
  bookings: CsvMapping | null;
  orders: TradeMapping | null;
}

export interface DraftRow {
  date: string;
  amount_cents: number;
  counterparty: string | null;
  purpose: string | null;
  display_name: string | null;
  category_id: string | null;
  category_source: string | null;
  duplicate: boolean;
}

export interface BalanceCheck {
  date: string;
  file_cents: number;
  midas_cents: number;
}

export interface SkippedRow {
  row: number;
  reason: string;
  text: string;
}

export interface ImportDraft {
  rows: DraftRow[];
  skipped: number;
  skipped_rows: SkippedRow[];
  other_currency: number;
  balance: BalanceCheck | null;
}

export interface TradeDraftRow {
  date: string;
  kind: TradeKind;
  name: string;
  new_security: boolean;
  quantity: number;
  price_micros: number;
  amount_cents: number;
  duplicate: boolean;
}

export interface TradeDraft {
  rows: TradeDraftRow[];
  skipped: number;
  skipped_rows: SkippedRow[];
}

export interface BankConnection {
  id: string;
  kind: "fints";
  name: string;
  blz: string | null;
  user_id: string | null;
  last_sync_at: string | null;
  last_error: string | null;
  accounts: { id: string; name: string }[];
}

export interface WealthfolioInfo {
  url: string;
  has_key: boolean;
  synced_at: string | null;
  error: string | null;
  links: Record<string, string>;
  names: Record<string, string>;
  blocked: string[];
  history_missing: boolean;
}

export interface WealthfolioAccount {
  id: string;
  name: string;
  kind: string;
  currency: string;
  group: string | null;
}

export interface WealthfolioSync {
  accounts: { account_id: string; account_name: string; added: number; updated: number; removed: number; skipped: number; history: number; balance: BalanceCheck | null }[];
}

export interface BankHit {
  blz: string;
  name: string;
}

export interface TanPrompt {
  challenge: string;
  decoupled: boolean;
  wait_ms: number;
  ask_before_poll: boolean;
  rejected: string | null;
}

export interface AccountSync {
  account_id: string;
  account_name: string;
  imported: number;
  duplicates: number;
  other_currency: number;
  balance: BalanceCheck | null;
  new_ids: string[];
}

export interface SyncStep {
  run: string | null;
  need_pin: boolean;
  tan: TanPrompt | null;
  accounts: AccountSync[];
  unlinked: string[];
}

export interface ImportResult {
  imported: number;
  duplicates: number;
  skipped: number;
  contracts: number;
  transfers: number;
  other_currency: number;
  balance: BalanceCheck | null;
  to_review: number;
}

export interface ImportLogEntry {
  id: string;
  account_id: string;
  account_name: string;
  source: string;
  file_name: string | null;
  created_at: string;
  imported: number;
  duplicates: number;
}

export interface ImportLogPage {
  items: ImportLogEntry[];
  total_count: number;
}

export interface ReviewSample {
  date: string;
  amount_cents: number;
  counterparty: string | null;
  purpose: string | null;
}

export interface ReviewCard {
  key: string;
  name: string;
  pattern: string;
  direction: "in" | "out";
  count: number;
  total_cents: number;
  avg_cents: number;
  category_id: string | null;
  suggestions: string[];
  samples: ReviewSample[];
  purpose?: string | null;
  ids: string[];
}

export interface ReviewDecision {
  name: string;
  direction: "in" | "out";
  new_name: string | null;
  category_id: string | null;
  purpose?: string | null;
  ids: string[];
}

export type Frequency = "weekly" | "biweekly" | "monthly" | "quarterly" | "half_yearly" | "yearly" | "custom";
export type ContractStatus = "active" | "paused" | "cancelled";
export type NoticeUnit = "days" | "weeks" | "months";

export interface Contract {
  id: string;
  name: string;
  category_id: string | null;
  category_name: string | null;
  category_color: string | null;
  category_builtin: boolean;
  account_id: string | null;
  account_name: string | null;
  amount_cents: number;
  variable: boolean;
  currency: string;
  frequency: Frequency;
  interval_days: number | null;
  first_due: string;
  start_date: string | null;
  min_term_months: number | null;
  renewal_months: number | null;
  notice_value: number | null;
  notice_unit: NoticeUnit | null;
  status: ContractStatus;
  end_date: string | null;
  contract_number: string | null;
  customer_number: string | null;
  match_counterparty: string | null;
  note: string | null;
  next_due: string | null;
  monthly_cents: number;
  ends_on: string | null;
  cancel_by: string | null;
  payment_count: number;
  last_payment: string | null;
  price_change_cents: number | null;
}

export interface ContractInput {
  id?: string | null;
  name: string;
  category_id: string | null;
  account_id: string | null;
  amount_cents: number;
  frequency: Frequency;
  interval_days: number | null;
  first_due: string;
  start_date: string | null;
  min_term_months: number | null;
  renewal_months: number | null;
  notice_value: number | null;
  notice_unit: NoticeUnit | null;
  status: ContractStatus;
  end_date: string | null;
  contract_number: string | null;
  customer_number: string | null;
  match_counterparty: string | null;
  note: string | null;
}

export interface ContractOverview {
  monthly_cost_cents: number;
  monthly_income_cents: number;
  active_count: number;
  upcoming: {
    contract_id: string;
    name: string;
    date: string;
    amount_cents: number;
    currency: string;
    color: string | null;
    category_name: string | null;
    category_builtin: boolean;
    account_name: string | null;
  }[];
}

export interface Suggestion {
  key: string;
  name: string;
  counterparty: string;
  amount_cents: number;
  frequency: Frequency;
  monthly_cents: number;
  last_date: string;
  next_due: string;
  category_id: string | null;
  account_id: string;
  count: number;
  confident: boolean;
}

export type SecurityKind = "stock" | "etf" | "fund" | "bond" | "crypto" | "commodity" | "other";

export interface Security {
  id: string;
  name: string;
  isin: string | null;
  symbol: string | null;
  kind: SecurityKind;
  currency: string;
  price_micros: number | null;
  price_date: string | null;
}

export interface SecurityInput {
  id?: string | null;
  name: string;
  isin: string | null;
  symbol: string | null;
  kind: SecurityKind;
  currency: string;
}

export type TradeKind = "buy" | "sell" | "dividend" | "split";

export interface Trade {
  id: string;
  account_id: string;
  account_name: string;
  security_id: string;
  security_name: string;
  date: string;
  kind: TradeKind;
  quantity: number;
  price_micros: number;
  amount_cents: number;
  fees_cents: number;
  taxes_cents: number;
  note: string | null;
}

export interface TradeInput {
  id?: string | null;
  account_id: string;
  security_id: string;
  date: string;
  kind: TradeKind;
  quantity: number;
  price_micros: number;
  amount_cents: number;
  fees_cents: number;
  taxes_cents: number;
  note: string | null;
}

export interface Price {
  date: string;
  price_micros: number;
  source: string;
}

export interface Holding {
  account_id: string;
  account_name: string;
  security_id: string;
  name: string;
  isin: string | null;
  kind: SecurityKind;
  currency: string;
  quantity: number;
  cost_cents: number;
  avg_price_micros: number;
  price_micros: number;
  price_date: string | null;
  value_cents: number;
  unrealized_cents: number;
  unrealized_pct: number | null;
  realized_cents: number;
  dividends_cents: number;
  day_change_cents: number | null;
  weight_pct: number;
}

export interface Portfolio {
  open: Holding[];
  closed: Holding[];
  value_cents: number;
  cost_cents: number;
  unrealized_cents: number;
  realized_cents: number;
  dividends_cents: number;
  by_kind: { key: SecurityKind; value_cents: number }[];
}

export interface Valuation {
  id: string;
  account_id: string;
  date: string;
  value_cents: number;
  note: string | null;
}

export interface ValuationInput {
  id?: string | null;
  account_id: string;
  date: string;
  value_cents: number;
  note: string | null;
}

export interface AccountValue {
  id: string;
  name: string;
  kind: AccountKind;
  color: string;
  in_net_worth: boolean;
  value_cents: number;
  cash_cents: number;
  securities_cents: number;
  invested_cents: number;
}

export type GroupKey = "cash" | "investments" | "tangible" | "liabilities";

export interface NetWorth {
  total_cents: number;
  assets_cents: number;
  liabilities_cents: number;
  securities_cents: number;
  invested_cents: number;
  groups: { key: GroupKey; value_cents: number }[];
  accounts: AccountValue[];
}

export interface Reserve {
  liquid_cents: number;
  accounts: { id: string; name: string; kind: AccountKind; value_cents: number }[];
  months_of_data: number;
  monthly_expense_cents: number;
  monthly_income_cents: number;
  fixed_cents: number;
  income_swing: number;
  swing_months: number;
  fixed_months: number;
  target_months: number | null;
  target_cents: number | null;
  covered_months: number | null;
}

export interface Point {
  date: string;
  total_cents: number;
  securities_cents: number;
  invested_cents: number;
}

export type Range = "1m" | "3m" | "6m" | "ytd" | "1y" | "5y" | "max";

export interface ReturnPoint {
  date: string;
  value_cents: number;
  return_pct: number;
  benchmark_pct: number | null;
}

export interface Performance {
  value_cents: number;
  gain_cents: number;
  flows_cents: number;
  return_pct: number;
  benchmark: { key: string; name: string; return_pct: number | null } | null;
  points: ReturnPoint[];
}

export interface QuoteRefresh {
  updated: number;
  prices: number;
  failed: string[];
}

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),

  listAccounts: () => invoke<Account[]>("list_accounts"),
  saveAccount: (input: AccountInput) => invoke<string>("save_account", { input }),
  deleteAccount: (id: string) => invoke<void>("delete_account", { id }),

  listCategories: () => invoke<Category[]>("list_categories"),
  saveCategory: (input: CategoryInput) => invoke<string>("save_category", { input }),
  deleteCategory: (id: string) => invoke<void>("delete_category", { id }),


  listTransactions: (filter: TransactionFilter) => invoke<TransactionPage>("list_transactions", { filter }),
  getTransaction: (id: string) => invoke<Transaction>("get_transaction", { id }),
  saveTransaction: (input: TransactionInput) => invoke<Transaction>("save_transaction", { input }),
  resetTransaction: (id: string) => invoke<void>("reset_transaction", { id }),
  resetTransactions: (ids: string[]) => invoke<number>("reset_transactions", { ids }),
  deleteTransactions: (ids: string[]) => invoke<Deleted>("delete_transactions", { ids }),
  bulkEdit: (edit: BulkEdit) => invoke<number>("bulk_edit", { edit }),
  spendingByCategory: (from: string, to: string) => invoke<CategorySpend[]>("spending_by_category", { from, to }),
  cashflow: (from: string, to: string) => invoke<MonthFlow[]>("cashflow", { from, to }),
  categoryFlow: (from: string, to: string) => invoke<CategoryFlow[]>("category_flow", { from, to }),
  topCounterparties: (from: string, to: string) => invoke<CounterpartyFlow[]>("top_counterparties", { from, to }),
  counterparties: () => invoke<string[]>("counterparties"),

  listRules: () => invoke<Rule[]>("list_rules"),
  saveRule: (input: RuleInput) => invoke<string>("save_rule", { input }),
  deleteRule: (id: string) => invoke<void>("delete_rule", { id }),
  applyRules: () => invoke<number>("apply_rules"),
  previewRule: (input: RuleInput) => invoke<number>("preview_rule", { input }),

  importPreview: (bytes: number[]) => invoke<ImportPreview>("import_preview", { bytes }),
  csvImport: (accountId: string, fileName: string | null, bytes: number[], mapping: CsvMapping) =>
    invoke<ImportResult>("csv_import", { accountId, fileName, bytes, mapping }),
  csvDraft: (accountId: string, bytes: number[], mapping: CsvMapping) => invoke<ImportDraft>("csv_draft", { accountId, bytes, mapping }),
  tradeCsvDraft: (accountId: string, bytes: number[], mapping: TradeMapping) => invoke<TradeDraft>("trade_csv_draft", { accountId, bytes, mapping }),
  tradeCsvImport: (accountId: string, bytes: number[], mapping: TradeMapping) => invoke<ImportResult>("trade_csv_import", { accountId, bytes, mapping }),
  listImports: () => invoke<ImportLogEntry[]>("list_imports"),
  listImportsPage: (limit: number, offset: number) => invoke<ImportLogPage>("list_imports_page", { limit, offset }),
  clearImportLog: () => invoke<void>("clear_import_log"),
  rollbackImport: (id: string) => invoke<number>("rollback_import", { id }),

  reviewQueue: () => invoke<ReviewCard[]>("review_queue"),
  reviewCount: () => invoke<number>("review_count"),
  reviewDecide: (decision: ReviewDecision) => invoke<number>("review_decide", { decision }),
  linkRefunds: (first: string, second: string) => invoke<void>("link_refunds", { first, second }),
  unlinkRefund: (id: string) => invoke<void>("unlink_refund", { id }),
  transferCandidates: (id: string) => invoke<Transaction[]>("transfer_candidates", { id }),
  linkTransfers: (first: string, second: string) => invoke<void>("link_transfers", { first, second }),
  unlinkTransfer: (id: string) => invoke<void>("unlink_transfer", { id }),

  listContracts: () => invoke<Contract[]>("list_contracts"),
  saveContract: (input: ContractInput) => invoke<string>("save_contract", { input }),
  deleteContract: (id: string) => invoke<void>("delete_contract", { id }),
  contractOverview: () => invoke<ContractOverview>("contract_overview"),
  linkContractTransactions: (id: string) => invoke<number>("link_contract_transactions", { id }),
  dismissPriceChange: (id: string) => invoke<void>("dismiss_price_change", { id }),
  contractSuggestions: () => invoke<Suggestion[]>("contract_suggestions"),
  dismissSuggestion: (key: string) => invoke<void>("dismiss_suggestion", { key }),
  clearDismissedSuggestions: () => invoke<void>("clear_dismissed_suggestions"),

  listSecurities: () => invoke<Security[]>("list_securities"),
  saveSecurity: (input: SecurityInput) => invoke<string>("save_security", { input }),
  deleteSecurity: (id: string) => invoke<void>("delete_security", { id }),
  listTrades: (securityId: string | null) => invoke<Trade[]>("list_trades", { securityId }),
  saveTrade: (input: TradeInput) => invoke<string>("save_trade", { input }),
  deleteTrade: (id: string) => invoke<void>("delete_trade", { id }),
  listPrices: (securityId: string) => invoke<Price[]>("list_prices", { securityId }),
  savePrice: (securityId: string, date: string, priceMicros: number) => invoke<void>("save_price", { securityId, date, priceMicros }),
  deletePrice: (securityId: string, date: string) => invoke<void>("delete_price", { securityId, date }),
  portfolio: () => invoke<Portfolio>("portfolio"),
  listValuations: (accountId: string) => invoke<Valuation[]>("list_valuations", { accountId }),
  saveValuation: (input: ValuationInput) => invoke<string>("save_valuation", { input }),
  deleteValuation: (id: string) => invoke<void>("delete_valuation", { id }),
  refreshQuotes: () => invoke<QuoteRefresh>("refresh_quotes"),
  fintsAvailable: () => invoke<boolean>("fints_available"),
  fintsBanks: (query: string) => invoke<BankHit[]>("fints_banks", { query }),
  bankConnections: () => invoke<BankConnection[]>("bank_connections"),
  saveBankConnection: (input: { id: string | null; name: string; blz: string; user_id: string }) => invoke<BankConnection>("save_bank_connection", { input }),
  deleteBankConnection: (id: string) => invoke<void>("delete_bank_connection", { id }),
  bankSync: (id: string, pin: string | null, remember: boolean) => invoke<SyncStep>("bank_sync", { id, pin, remember }),
  bankSyncTan: (run: string, tan: string) => invoke<SyncStep>("bank_sync_tan", { run, tan }),
  bankSyncPoll: (run: string) => invoke<SyncStep>("bank_sync_poll", { run }),
  bankSyncCancel: (run: string) => invoke<void>("bank_sync_cancel", { run }),
  wealthfolioInfo: () => invoke<WealthfolioInfo>("wealthfolio_info"),
  saveWealthfolio: (url: string, key: string | null) => invoke<WealthfolioInfo>("save_wealthfolio", { url, key }),
  wealthfolioAccounts: () => invoke<WealthfolioAccount[]>("wealthfolio_accounts"),
  linkWealthfolio: (wealthfolioId: string, name: string, accountId: string | null) => invoke<WealthfolioInfo>("link_wealthfolio", { wealthfolioId, name, accountId }),
  wealthfolioSync: () => invoke<WealthfolioSync>("wealthfolio_sync"),

  syncSettings: () => invoke<SyncInfo>("sync_settings"),
  saveSyncSettings: (input: SyncInput) => invoke<SyncInfo>("save_sync_settings", { input }),
  syncNow: (mode: SyncMode) => invoke<SyncReport>("sync_now", { mode }),

  pinEnabled: () => invoke<boolean>("pin_enabled"),
  setPin: (current: string | null, pin: string | null) => invoke<boolean>("set_pin", { current, pin }),
  unlock: (pin: string) => invoke<boolean>("unlock", { pin }),
  pinCooldown: () => invoke<number | null>("pin_cooldown"),
  biometricsStatus: () => invoke<Biometrics>("biometrics_status"),
  setBiometrics: (enabled: boolean) => invoke<boolean>("set_biometrics", { enabled }),
  unlockBiometrics: () => invoke<boolean>("unlock_biometrics"),

  updateStatus: () => invoke<UpdateStatus>("update_status"),
  checkUpdate: () => invoke<Release | null>("check_update"),
  installUpdate: () => invoke<void>("install_update"),

  getMcpAccess: () => invoke<McpAccess>("get_mcp_access"),
  saveMcpAccess: (access: McpAccess) => invoke<McpAccess>("save_mcp_access", { access }),
  mcpSetup: () => invoke<McpSetup | null>("mcp_setup"),
  mcpInstallClaudeDesktop: () => invoke<void>("mcp_install_claude_desktop"),

  netWorth: () => invoke<NetWorth>("net_worth"),
  emergencyFund: () => invoke<Reserve>("emergency_fund"),
  netWorthHistory: (range: Range) => invoke<Point[]>("net_worth_history", { range }),
  brokeragePerformance: (range: Range) => invoke<Performance>("brokerage_performance", { range }),
  setBenchmark: (key: string | null) => invoke<void>("set_benchmark", { key }),
  refreshBenchmark: (force: boolean) => invoke<boolean>("refresh_benchmark", { force }),
};

let settingsQueue: Promise<unknown> = Promise.resolve();

export function patchSettings(patch: Partial<Settings>): Promise<Settings> {
  const run = settingsQueue.then(async () => api.saveSettings({ ...(await api.getSettings()), ...patch }));
  settingsQueue = run.catch(() => undefined);
  return run;
}
