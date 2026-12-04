use serde_json::{json, Value};

use crate::accounts::{Account, AccountInput};
use crate::assets::{
    Portfolio, Price, Security, SecurityInput, Trade, TradeInput, Valuation, ValuationInput,
};
use crate::categories::{Category, CategoryInput};
use crate::contracts::{Contract, ContractInput, ContractOverview};
use crate::db::AppState;
use crate::depot_import::{TradeDraft, TradeMapping};
use crate::detect::Suggestion;
use crate::error::{AppError, AppResult};
use crate::i18n::tr;
use crate::import::{CsvMapping, ImportDraft, ImportLogPage, ImportPreview, ImportResult};
use crate::networth::{NetWorth, Performance, Point};
use crate::quotes::{QuoteRefresh, Yahoo};
use crate::reserve::Reserve;
use crate::review::{ReviewCard, ReviewDecision};
use crate::rules::{Rule, RuleInput};
use crate::settings::{McpAccess, Settings};
use crate::transactions::{
    BulkEdit, CategoryFlow, CategorySpend, CounterpartyFlow, Deleted, MonthFlow, Transaction,
    TransactionFilter, TransactionInput, TransactionPage,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    Read,
    Write,
    Delete,
    AppOnly,
}

macro_rules! access {
    (read) => {
        Access::Read
    };
    (write) => {
        Access::Write
    };
    (delete) => {
        Access::Delete
    };
    (app) => {
        Access::AppOnly
    };
}

fn inline_schema<T: schemars::JsonSchema>() -> Value {
    let schema = schemars::generate::SchemaSettings::draft2020_12()
        .with(|s| s.inline_subschemas = true)
        .into_generator()
        .into_root_schema_for::<T>();
    serde_json::to_value(schema).unwrap_or_else(|_| json!({ "type": "object" }))
}

pub fn unstring_json_args(input: Value) -> Value {
    match input {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| {
                    let v = match &v {
                        Value::String(s) if s.trim_start().starts_with(['{', '[']) => {
                            serde_json::from_str(s).unwrap_or(v)
                        }
                        _ => v,
                    };
                    (k, v)
                })
                .collect(),
        ),
        other => other,
    }
}

macro_rules! commands {
    ($( $access:ident $module:ident::$name:ident($($arg:ident: $ty:ty),*) -> $ret:ty, $desc:literal; )*) => {
        $(
            #[tauri::command]
            pub async fn $name(state: tauri::State<'_, AppState>, $($arg: $ty),*) -> AppResult<$ret> {
                let conn = state.conn()?;
                crate::$module::$name(&conn, $($arg),*)
            }
        )*

        mod args {
            use super::*;
            $(
                #[allow(non_camel_case_types)]
                #[derive(serde::Deserialize, schemars::JsonSchema)]
                #[serde(deny_unknown_fields)]
                pub struct $name {
                    $(pub $arg: $ty,)*
                }
            )*
        }

        pub struct ToolSpec {
            pub name: &'static str,
            pub description: &'static str,
            pub access: Access,
            pub input_schema: fn() -> Value,
        }

        pub const TOOLS: &[ToolSpec] = &[
            $(ToolSpec {
                name: stringify!($name),
                description: $desc,
                access: access!($access),
                input_schema: || inline_schema::<args::$name>(),
            },)*
        ];

        pub fn dispatch(state: &AppState, name: &str, input: Value) -> Result<Value, String> {
            match name {
                $(stringify!($name) if access!($access) != Access::AppOnly => {
                    let parsed: args::$name = match serde_json::from_value(input.clone()) {
                        Ok(parsed) => parsed,
                        Err(e) => serde_json::from_value(unstring_json_args(input))
                            .map_err(|_| tr!("Invalid arguments: {e}", "Ungültige Argumente: {e}"))?,
                    };
                    let args::$name { $($arg),* } = parsed;
                    let conn = state.conn().map_err(|e| e.to_string())?;
                    let result = crate::$module::$name(&conn, $($arg),*).map_err(|e| e.to_string())?;
                    serde_json::to_value(result).map_err(|e| e.to_string())
                })*
                _ => Err(tr!("Unknown tool: {name}", "Unbekanntes Tool: {name}")),
            }
        }

        pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
            tauri::generate_handler![
                $($name,)*
                refresh_quotes,
                crate::benchmarks::refresh_benchmark,
                crate::fints::fints_available,
                crate::fints::fints_banks,
                crate::fints::bank_connections,
                crate::fints::save_bank_connection,
                crate::fints::delete_bank_connection,
                crate::fints::bank_sync,
                crate::fints::bank_sync_tan,
                crate::fints::bank_sync_poll,
                crate::fints::bank_sync_cancel,
                crate::wealthfolio::wealthfolio_info,
                crate::wealthfolio::save_wealthfolio,
                crate::wealthfolio::wealthfolio_accounts,
                crate::wealthfolio::link_wealthfolio,
                crate::wealthfolio::wealthfolio_sync,
                crate::sync::sync_settings,
                crate::sync::save_sync_settings,
                crate::sync::sync_now,
                crate::lock::pin_enabled,
                crate::lock::set_pin,
                crate::lock::unlock,
                crate::lock::pin_cooldown,
                crate::lock::biometrics_status,
                crate::lock::set_biometrics,
                crate::lock::unlock_biometrics,
                crate::updater::update_status,
                crate::updater::check_update,
                crate::updater::install_update,
                crate::mcp_setup::mcp_setup,
                crate::mcp_setup::mcp_install_claude_desktop
            ]
        }
    };
}

commands! {
    read settings::get_settings() -> Settings, "Returns the app settings: language and whether the Yahoo Finance price service is on.";
    app settings::save_settings(settings: Settings) -> Settings, "Saves the app settings.";
    app settings::get_mcp_access() -> McpAccess, "Returns the MCP access settings.";
    app settings::save_mcp_access(access: McpAccess) -> McpAccess, "Saves the MCP access settings.";

    read accounts::list_accounts() -> Vec<Account>, "Lists all accounts with kind, institution, IBAN, currency and current balance. Archived accounts have archived = true.";
    write accounts::save_account(input: AccountInput) -> String, "Creates an account (without id) or updates it (with id) and returns its id. kind is checking, savings, credit_card, cash, depot, crypto, loan, property, vehicle or other. color is a hex color such as #4f7a8a.";
    delete accounts::delete_account(id: String) -> (), "Deletes an account together with its transactions, orders, value entries and the rules limited to it.";

    read categories::list_categories() -> Vec<Category>, "Lists all categories with parent, kind (expense, income or transfer), color and number of transactions.";
    write categories::save_category(input: CategoryInput) -> String, "Creates a category (without id) or updates it (with id) and returns its id. kind is expense, income or transfer. parent_id is a main category of the same kind, or null for a main category.";
    delete categories::delete_category(id: String) -> (), "Deletes a category. Its transactions become uncategorized. A category with subcategories cannot be deleted.";

    read transactions::list_transactions(filter: TransactionFilter) -> TransactionPage, "Lists transactions, newest first, with income and expense totals for the whole filter. Every filter field is optional. search matches counterparty, purpose, note and IBAN. from and to are dates. kinds is a subset of in, out and transfer. limit defaults to 100, at most 1000; use offset to page.";
    read transactions::get_transaction(id: String) -> Transaction, "Returns one transaction.";
    write transactions::save_transaction(input: TransactionInput) -> Transaction, "Creates a transaction (without id) or updates it (with id). amount_cents is negative for money going out. status is booked or pending. transfer_account_id books it as a transfer to another own account: without a linked booking yet, Midas creates the opposite booking in that account. To link two existing bookings use link_transfers. Setting transfer_account_id to null deletes the opposite booking only if Midas created it, a real booking is only unlinked. A new name becomes a rule for that recipient. Bank data of bookings imported from a bank or file (account, dates, amount, recipient, IBAN, purpose) cannot change.";
    write transactions::reset_transaction(id: String) -> (), "Clears manual category and contract locks on one transaction and reruns detection as if it had just been imported.";
    write transactions::reset_transactions(ids: Vec<String>) -> usize, "Clears manual category and contract locks on several transactions and reruns detection.";
    delete transactions::delete_transactions(ids: Vec<String>) -> Deleted, "Deletes transactions by id. A linked transfer booking that Midas created is deleted too, a real booking on the other side is only unlinked and gets its normal category back. Returns the deleted ids, the ids of opposite bookings deleted with them and the ids that were only unlinked.";
    write transactions::bulk_edit(edit: BulkEdit) -> usize, "Changes many transactions at once. set_category and set_contract choose which field to change, and a null id clears it. Returns the number of changed transactions.";
    read transactions::spending_by_category(from: String, to: String) -> Vec<CategorySpend>, "Expenses per category between two dates, both included.";
    read transactions::cashflow(from: String, to: String) -> Vec<MonthFlow>, "Income and expenses per month between two dates. Transfers between own accounts are left out.";
    read transactions::category_flow(from: String, to: String) -> Vec<CategoryFlow>, "Income and expenses per category and month between two dates.";
    read transactions::top_counterparties(from: String, to: String) -> Vec<CounterpartyFlow>, "Income and expenses per counterparty between two dates, with the number of transactions.";
    read transactions::counterparties() -> Vec<String>, "Lists up to 300 counterparty names, most frequent first.";

    read rules::list_rules() -> Vec<Rule>, "Lists the rules that categorize new and imported transactions.";
    write rules::save_rule(input: RuleInput) -> String, "Creates a rule (without id) or updates it (with id) and returns its id. A rule matches by counterparty or clean name, purpose, IBAN, account, direction (in, out or any) and amount range in cents, then sets a name (set_name), a category or a contract. Rules with a purpose, IBAN, account or amount condition come before rules that only match a name.";
    delete rules::delete_rule(id: String) -> (), "Deletes a rule.";
    write rules::apply_rules() -> usize, "Runs all active rules on existing transactions and returns how many changed. Categories the user set by hand are kept.";
    read rules::preview_rule(input: RuleInput) -> i64, "Counts the existing transactions a rule would match, without saving it.";
    read review::review_queue() -> Vec<ReviewCard>, "Lists bookings Midas is unsure about, grouped by merchant and direction, with the suggested category, up to three suggestions and a few samples. Heaviest groups first.";
    read review::review_count() -> usize, "Counts the review cards, the groups of bookings Midas is unsure about.";
    write review::review_decide(decision: ReviewDecision) -> usize, "Decides one review card: name is the card's pattern, direction and purpose come from the card, new_name renames the merchant, category_id sets its category, ids are the card's ids. Creates or updates a rule that also applies to future bookings, except for bookings without a name.";
    read transfers::transfer_candidates(id: String) -> Vec<Transaction>, "Lists existing bookings that could be the other side of a transfer: another account, the same amount with the opposite sign, at most 3 days apart and not linked yet. Bookings that name the other account's IBAN come first.";
    write transfers::link_transfers(first: String, second: String) -> (), "Links two existing bookings as a transfer between own accounts without creating a new booking. They must be in different accounts, have the same amount with opposite signs and not be linked yet. Both get a transfer category.";
    write transfers::unlink_transfer(id: String) -> (), "Removes the transfer link of a booking and its other side without deleting either. Both get their normal category back.";
    write refunds::relink_refunds() -> usize, "Links refunds that are not linked yet to a matching payment, including bookings created outside an import. Returns the number of new links.";
    write refunds::link_refunds(first: String, second: String) -> (), "Links one income and one expense as a refund pair by id, replacing their previous refund links. Either id may come first.";
    write refunds::unlink_refund(id: String) -> (), "Removes the refund link of a booking and its paired booking.";

    app import::import_preview(bytes: Vec<u8>) -> ImportPreview, "Reads a bank or broker CSV and finds its bookings and orders.";
    app import::csv_import(account_id: String, file_name: Option<String>, bytes: Vec<u8>, mapping: CsvMapping) -> ImportResult, "Imports a bank statement CSV.";
    app import::csv_draft(account_id: String, bytes: Vec<u8>, mapping: CsvMapping) -> ImportDraft, "Previews a bank statement import.";
    app depot_import::trade_csv_import(account_id: String, bytes: Vec<u8>, mapping: TradeMapping) -> ImportResult, "Imports a broker CSV.";
    app depot_import::trade_csv_draft(account_id: String, bytes: Vec<u8>, mapping: TradeMapping) -> TradeDraft, "Previews a broker import.";
    app import::list_imports_page(limit: i64, offset: i64) -> ImportLogPage, "Lists a page of bank and broker imports with file name, account, counts and time, newest first.";
    app import::clear_import_log() -> (), "Clears the import log without deleting imported bookings.";
    app import::rollback_import(id: String) -> usize, "Deletes all bookings and orders from one import and returns how many were removed.";

    read contracts::list_contracts() -> Vec<Contract>, "Lists contracts such as subscriptions, fixed costs and regular income, with frequency, next due date and monthly amount. amount_cents is negative for costs.";
    write contracts::save_contract(input: ContractInput) -> String, "Creates a contract (without id) or updates it (with id) and returns its id. frequency is weekly, biweekly, monthly, quarterly, half_yearly, yearly or custom with interval_days. status is active, paused or cancelled. notice_unit is days, weeks or months. Transactions whose counterparty contains match_counterparty belong to the contract.";
    delete contracts::delete_contract(id: String) -> (), "Deletes a contract.";
    read contracts::contract_overview() -> ContractOverview, "Monthly costs and income of all active contracts, their number, and payments due in the next 30 days.";
    write contracts::link_contract_transactions(id: String) -> usize, "Links existing transactions that match the contract's match_counterparty to it and returns how many were linked.";
    write contracts::dismiss_price_change(id: String) -> (), "Hides the price change notice of a contract.";
    read detect::contract_suggestions() -> Vec<Suggestion>, "Finds recurring payments of the last two years that are no contract yet. Dismissed suggestions are left out.";
    write detect::dismiss_suggestion(key: String) -> (), "Hides a contract suggestion for good, by its key.";
    write detect::clear_dismissed_suggestions() -> (), "Shows hidden contract suggestions again by clearing the dismissed list.";

    read assets::list_securities() -> Vec<Security>, "Lists securities with ISIN, ticker symbol, kind (stock, etf, fund, bond, crypto, commodity or other) and latest price.";
    write assets::save_security(input: SecurityInput) -> String, "Creates a security (without id) or updates it (with id) and returns its id.";
    delete assets::delete_security(id: String) -> (), "Deletes a security.";
    read assets::list_trades(security_id: Option<String>) -> Vec<Trade>, "Lists orders, optionally for one security. kind is buy, sell, dividend or split.";
    write assets::save_trade(input: TradeInput) -> String, "Creates an order (without id) or updates it (with id) and returns its id. buy and sell need quantity and price_micros. dividend needs amount_cents. split needs quantity as new units per old unit. Selling more than is held is rejected.";
    delete assets::delete_trade(id: String) -> (), "Deletes an order.";
    read assets::list_prices(security_id: String) -> Vec<Price>, "Lists the stored prices of a security.";
    write assets::save_price(security_id: String, date: String, price_micros: i64) -> (), "Stores the price of a security on a date and replaces an existing one.";
    delete assets::delete_price(security_id: String, date: String) -> (), "Deletes the price of a security on a date.";
    read assets::portfolio() -> Portfolio, "The depot: open and closed positions with value, unrealized and realized gain, dividends and weight, and the split by kind.";
    read assets::list_valuations(account_id: String) -> Vec<Valuation>, "Lists the value entries of an account without transactions, such as a property, vehicle or loan.";
    write assets::save_valuation(input: ValuationInput) -> String, "Creates a value entry (without id) or updates it (with id) and returns its id.";
    delete assets::delete_valuation(id: String) -> (), "Deletes a value entry.";

    read networth::net_worth() -> NetWorth, "Current net worth with assets, liabilities, securities and the value of every account.";
    read networth::net_worth_history(range: String) -> Vec<Point>, "Net worth over time. range is 1m, 3m, 6m, ytd, 1y, 5y or max.";
    read networth::brokerage_performance(range: String) -> Performance, "Market return of the depot and crypto accounts with deposits and withdrawals taken out (time-weighted), next to the chosen benchmark. Percent values are plain numbers, 5.2 means 5.2 %. range is 1m, 3m, 6m, ytd, 1y, 5y or max.";
    read reserve::emergency_fund() -> Reserve, "The emergency fund: money on checking, savings and cash accounts (no depot cash) against a target based on the last 12 full months. The target covers 3 months of average expenses plus up to 2 months for swinging income and up to 1 month for the share of fixed costs. Months are plain numbers, 4.5 means four and a half months. target_cents is null with fewer than 3 months of data.";
    write benchmarks::set_benchmark(key: Option<String>) -> (), "Sets the index the brokerage return is compared with: msci_world, msci_acwi, msci_acwi_imi, sp500 or inflation. null clears it.";
}

#[tauri::command]
pub async fn refresh_quotes(app: tauri::AppHandle) -> AppResult<QuoteRefresh> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        crate::quotes::refresh_with(&app.state::<AppState>(), &Yahoo::new())
    })
    .await
    .map_err(|e| AppError::Msg(e.to_string()))?
}
