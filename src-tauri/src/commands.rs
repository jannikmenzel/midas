use crate::accounts::{Account, AccountInput};
use crate::assets::{
    Portfolio, Price, Security, SecurityInput, Trade, TradeInput, Valuation, ValuationInput,
};
use crate::categories::{Category, CategoryInput};
use crate::contracts::{Contract, ContractInput, ContractOverview};
use crate::db::AppState;
use crate::depot_import::{TradeDraft, TradeMapping, TradePreview};
use crate::detect::Suggestion;
use crate::error::{AppError, AppResult};
use crate::import::{CsvMapping, CsvPreview, ImportDraft, ImportResult};
use crate::networth::{NetWorth, Point};
use crate::quotes::{QuoteRefresh, Yahoo};
use crate::rules::{Rule, RuleInput};
use crate::settings::Settings;
use crate::transactions::{
    BulkEdit, CategoryFlow, CategorySpend, CounterpartyFlow, MonthFlow, Transaction,
    TransactionFilter, TransactionInput, TransactionPage,
};

macro_rules! commands {
    ($( $module:ident::$name:ident($($arg:ident: $ty:ty),*) -> $ret:ty; )*) => {
        $(
            #[tauri::command]
            pub async fn $name(state: tauri::State<'_, AppState>, $($arg: $ty),*) -> AppResult<$ret> {
                let conn = state.conn()?;
                crate::$module::$name(&conn, $($arg),*)
            }
        )*

        pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
            tauri::generate_handler![
                $($name,)*
                refresh_quotes,
                crate::updater::update_status,
                crate::updater::check_update,
                crate::updater::install_update
            ]
        }
    };
}

commands! {
    settings::get_settings() -> Settings;
    settings::save_settings(settings: Settings) -> Settings;

    accounts::list_accounts() -> Vec<Account>;
    accounts::save_account(input: AccountInput) -> String;
    accounts::delete_account(id: String) -> ();

    categories::list_categories() -> Vec<Category>;
    categories::save_category(input: CategoryInput) -> String;
    categories::delete_category(id: String) -> ();

    transactions::list_transactions(filter: TransactionFilter) -> TransactionPage;
    transactions::get_transaction(id: String) -> Transaction;
    transactions::save_transaction(input: TransactionInput) -> Transaction;
    transactions::delete_transactions(ids: Vec<String>) -> usize;
    transactions::bulk_edit(edit: BulkEdit) -> usize;
    transactions::spending_by_category(from: String, to: String) -> Vec<CategorySpend>;
    transactions::cashflow(from: String, to: String) -> Vec<MonthFlow>;
    transactions::category_flow(from: String, to: String) -> Vec<CategoryFlow>;
    transactions::top_counterparties(from: String, to: String) -> Vec<CounterpartyFlow>;
    transactions::counterparties() -> Vec<String>;

    rules::list_rules() -> Vec<Rule>;
    rules::save_rule(input: RuleInput) -> String;
    rules::delete_rule(id: String) -> ();
    rules::apply_rules() -> usize;
    rules::preview_rule(input: RuleInput) -> i64;

    import::csv_preview(bytes: Vec<u8>) -> CsvPreview;
    import::csv_import(account_id: String, file_name: Option<String>, bytes: Vec<u8>, mapping: CsvMapping) -> ImportResult;
    import::csv_draft(account_id: String, bytes: Vec<u8>, mapping: CsvMapping) -> ImportDraft;
    depot_import::trade_csv_preview(bytes: Vec<u8>) -> TradePreview;
    depot_import::trade_csv_import(account_id: String, bytes: Vec<u8>, mapping: TradeMapping) -> ImportResult;
    depot_import::trade_csv_draft(account_id: String, bytes: Vec<u8>, mapping: TradeMapping) -> TradeDraft;

    contracts::list_contracts() -> Vec<Contract>;
    contracts::save_contract(input: ContractInput) -> String;
    contracts::delete_contract(id: String) -> ();
    contracts::contract_overview() -> ContractOverview;
    contracts::link_contract_transactions(id: String) -> usize;
    contracts::dismiss_price_change(id: String) -> ();
    detect::contract_suggestions() -> Vec<Suggestion>;
    detect::dismiss_suggestion(key: String) -> ();

    assets::list_securities() -> Vec<Security>;
    assets::save_security(input: SecurityInput) -> String;
    assets::delete_security(id: String) -> ();
    assets::list_trades(security_id: Option<String>) -> Vec<Trade>;
    assets::save_trade(input: TradeInput) -> String;
    assets::delete_trade(id: String) -> ();
    assets::list_prices(security_id: String) -> Vec<Price>;
    assets::save_price(security_id: String, date: String, price_micros: i64) -> ();
    assets::delete_price(security_id: String, date: String) -> ();
    assets::portfolio() -> Portfolio;
    assets::list_valuations(account_id: String) -> Vec<Valuation>;
    assets::save_valuation(input: ValuationInput) -> String;
    assets::delete_valuation(id: String) -> ();

    networth::net_worth() -> NetWorth;
    networth::net_worth_history(range: String) -> Vec<Point>;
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
