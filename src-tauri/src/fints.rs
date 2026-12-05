use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use chrono::NaiveDate;
use fints_client::jobs::{
    self, BankClient, Credentials, Dialog, JobKind, Opened, Range, Resume, Statement, Step,
    Support, TanKind,
};
use fints_client::{
    Account, AccountBalance, Pin, ProductId, SessionState, Transaction, TransactionStatus, UserId,
};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::bank::{self, Booking};
use crate::db::AppState;
use crate::error::{msg, AppError, AppResult};
use crate::i18n::tr;
use crate::import::{parse_decimal, BalanceCheck};
use crate::util::{new_id, today};

pub fn product_id() -> Option<&'static str> {
    option_env!("MIDAS_FINTS_PRODUCT_ID").filter(|id| !id.trim().is_empty())
}

fn date(d: fints_client::jiff::civil::Date) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(d.year().into(), d.month() as u32, d.day() as u32)
}

fn jiff_date(d: NaiveDate) -> AppResult<fints_client::jiff::civil::Date> {
    use chrono::Datelike;
    fints_client::jiff::civil::Date::new(d.year() as i16, d.month() as i8, d.day() as i8)
        .map_err(|e| msg(e.to_string()))
}

fn cents(amount: &impl ToString) -> Option<i64> {
    parse_decimal(&amount.to_string(), 2, Some('.'))
}

pub fn booking(tx: &Transaction) -> Option<Booking> {
    if tx.status != TransactionStatus::Booked {
        return None;
    }
    Some(Booking {
        date: date(tx.date)?,
        value_date: tx.valuta_date.and_then(date),
        amount_cents: cents(&tx.amount)?,
        currency: tx.currency.to_string(),
        counterparty: tx.applicant_name.clone(),
        iban: tx.applicant_iban.as_ref().map(|i| i.to_string()),
        purpose: tx.purpose.clone().or_else(|| tx.posting_text.clone()),
        creditor: tx.creditor_id.clone(),
        mandate: tx.mandate_id.clone(),
    })
}

fn balance(b: &AccountBalance) -> Option<(NaiveDate, i64)> {
    Some((date(b.date?)?, cents(&b.amount)?))
}

#[derive(Debug, Serialize)]
pub struct TanPrompt {
    pub challenge: String,
    pub decoupled: bool,
    pub wait_ms: u64,
    pub ask_before_poll: bool,
    pub rejected: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AccountResult {
    pub account_id: String,
    pub account_name: String,
    pub imported: usize,
    pub duplicates: usize,
    pub other_currency: usize,
    pub balance: Option<BalanceCheck>,
    pub new_ids: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct SyncStep {
    pub run: Option<String>,
    pub need_pin: bool,
    pub tan: Option<TanPrompt>,
    pub accounts: Vec<AccountResult>,
    pub unlinked: Vec<String>,
}

enum Waiting {
    Open(Resume<Opened>),
    Balance(Resume<Option<AccountBalance>>),
    Statement(Resume<Statement>),
}

enum Next {
    Open(Step<Opened>),
    Balance(Step<Option<AccountBalance>>),
    Statement(Step<Statement>),
}

struct Target {
    account_id: String,
    account_name: String,
    account: Account,
    from: NaiveDate,
}

struct Run {
    connection_id: String,
    dialog: Dialog,
    waiting: Option<Waiting>,
    targets: Vec<Target>,
    index: usize,
    balance: Option<(NaiveDate, i64)>,
    done: SyncStep,
    state_path: PathBuf,
}

#[derive(Default)]
pub struct Runs(Mutex<HashMap<String, Run>>);

fn state_path(app: &AppHandle, connection_id: &str) -> AppResult<PathBuf> {
    let dir = app.state::<crate::db::AppState>().dir.join("fints");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(format!("{connection_id}.json")))
}

fn write_private(path: &PathBuf, text: &str) -> AppResult<()> {
    std::fs::write(path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

fn fail(e: impl std::fmt::Display) -> AppError {
    msg(e.to_string())
}

fn prompt(challenge: &jobs::TanChallenge) -> TanPrompt {
    let (decoupled, wait, ask) = match &challenge.kind {
        TanKind::Decoupled {
            first_wait,
            next_wait,
            polls_done,
            auto_polling_allowed,
            ..
        } => (
            true,
            if *polls_done == 0 {
                *first_wait
            } else {
                *next_wait
            },
            *auto_polling_allowed == Some(false),
        ),
        _ => (false, None, false),
    };
    let wait = challenge
        .not_before
        .and_then(|at| {
            std::time::Duration::try_from(at.duration_since(fints_client::jiff::Timestamp::now()))
                .ok()
        })
        .or(wait)
        .unwrap_or(std::time::Duration::from_secs(if decoupled {
            3
        } else {
            0
        }));
    TanPrompt {
        challenge: challenge.challenge.to_string(),
        decoupled,
        wait_ms: wait.as_millis() as u64,
        ask_before_poll: ask,
        rejected: challenge.rejected.as_ref().map(|r| r.code.text.to_string()),
    }
}

fn targets(
    app: &AppHandle,
    connection_id: &str,
    opened: &Opened,
) -> AppResult<(Vec<Target>, Vec<String>)> {
    let state = app.state::<AppState>();
    let conn = state.conn()?;
    let mut found = Vec::new();
    let mut unlinked = Vec::new();
    for info in &opened.accounts {
        let Some(iban) = info.iban.as_ref().map(|i| i.to_string()) else {
            continue;
        };
        let Ok(account) = info.account() else {
            continue;
        };
        match bank::link_by_iban(&conn, connection_id, &iban)? {
            bank::Link::Linked(account_id) => {
                let account_name: String = conn.query_row(
                    "SELECT name FROM accounts WHERE id = ?1",
                    [&account_id],
                    |r| r.get(0),
                )?;
                let from = bank::since(&conn, &account_id, today())?;
                found.push(Target {
                    account_id,
                    account_name,
                    account,
                    from,
                });
            }
            bank::Link::Elsewhere => {}
            bank::Link::Missing => unlinked.push(iban),
        }
    }
    Ok((found, unlinked))
}

async fn next_account(run: &mut Run) -> AppResult<Option<Next>> {
    let Some(target) = run.targets.get(run.index) else {
        return Ok(None);
    };
    run.balance = None;
    Ok(Some(Next::Balance(
        jobs::balance(&mut run.dialog, &target.account)
            .await
            .map_err(fail)?,
    )))
}

fn days_stored(dialog: &Dialog, account: &Account) -> Option<u32> {
    let capabilities = dialog.capabilities(std::slice::from_ref(account));
    match &capabilities
        .accounts
        .first()?
        .job(JobKind::Transactions)?
        .support
    {
        Support::Available { days_stored, .. } => *days_stored,
        _ => None,
    }
}

async fn statement(run: &mut Run) -> AppResult<Next> {
    let target = &run.targets[run.index];
    let from = bank::within_storage(
        target.from,
        today(),
        days_stored(&run.dialog, &target.account),
    );
    let range = Range::new(jiff_date(from)?, jiff_date(today())?);
    Ok(Next::Statement(
        jobs::transactions(&mut run.dialog, &target.account, range, Default::default())
            .await
            .map_err(fail)?,
    ))
}

fn save(app: &AppHandle, run: &mut Run, statement: Statement) -> AppResult<()> {
    let target = &run.targets[run.index];
    let bookings = statement.booked.iter().filter_map(booking).collect();
    let state = app.state::<AppState>();
    let conn = state.conn()?;
    let result = bank::store(&conn, &target.account_id, bookings, run.balance)?;
    run.done.accounts.push(AccountResult {
        account_id: target.account_id.clone(),
        account_name: target.account_name.clone(),
        imported: result.imported,
        duplicates: result.duplicates,
        other_currency: result.other_currency,
        balance: result.balance,
        new_ids: result.new_ids,
    });
    run.index += 1;
    Ok(())
}

fn pause(
    app: &AppHandle,
    mut run: Run,
    challenge: &jobs::TanChallenge,
    waiting: Waiting,
) -> SyncStep {
    let id = new_id();
    let tan = prompt(challenge);
    run.waiting = Some(waiting);
    app.state::<Runs>()
        .0
        .lock()
        .unwrap()
        .insert(id.clone(), run);
    SyncStep {
        run: Some(id),
        tan: Some(tan),
        ..Default::default()
    }
}

async fn advance(
    app: &AppHandle,
    run: &mut Run,
    first: Next,
) -> AppResult<Option<(jobs::TanChallenge, Waiting)>> {
    let mut next = Some(first);
    while let Some(step) = next.take() {
        next = match step {
            Next::Open(Step::Done(done)) => {
                let (targets, unlinked) = targets(app, &run.connection_id, &done.value)?;
                run.targets = targets;
                run.done.unlinked = unlinked;
                next_account(run).await?
            }
            Next::Balance(Step::Done(done)) => {
                run.balance = done.value.as_ref().and_then(balance);
                Some(statement(run).await?)
            }
            Next::Statement(Step::Done(done)) => {
                save(app, run, done.value)?;
                next_account(run).await?
            }
            Next::Open(Step::NeedTan(c, r)) => return Ok(Some((c, Waiting::Open(r)))),
            Next::Balance(Step::NeedTan(c, r)) => return Ok(Some((c, Waiting::Balance(r)))),
            Next::Statement(Step::NeedTan(c, r)) => return Ok(Some((c, Waiting::Statement(r)))),
            _ => return Err(fail("payee check")),
        };
    }
    Ok(None)
}

async fn close(run: Run) {
    if let Ok(state) = run.dialog.end().await {
        if let Ok(json) = state.to_json() {
            write_private(&run.state_path, &json).ok();
        }
    }
}

async fn drive(app: &AppHandle, mut run: Run, first: Next) -> AppResult<SyncStep> {
    match advance(app, &mut run, first).await {
        Ok(Some((challenge, waiting))) => Ok(pause(app, run, &challenge, waiting)),
        Ok(None) => {
            let state = run.dialog.end().await.map_err(fail)?;
            write_private(&run.state_path, &state.to_json().map_err(fail)?)?;
            Ok(run.done)
        }
        Err(e) => {
            close(run).await;
            Err(e)
        }
    }
}

async fn guarded(
    app: &AppHandle,
    connection_id: &str,
    work: impl std::future::Future<Output = AppResult<SyncStep>>,
) -> AppResult<SyncStep> {
    let result = work.await;
    let state = app.state::<AppState>();
    let conn = state.conn()?;
    match &result {
        Ok(step) if step.tan.is_none() && !step.need_pin => {
            bank::finish(&conn, connection_id, None)?
        }
        Err(e) => bank::finish(&conn, connection_id, Some(&e.to_string()))?,
        _ => {}
    }
    result
}

#[derive(Debug, Serialize)]
pub struct BankHit {
    pub blz: String,
    pub name: String,
}

#[tauri::command]
pub fn fints_available() -> bool {
    product_id().is_some()
}

#[tauri::command]
pub fn fints_banks(query: String) -> Vec<BankHit> {
    let q = query.trim().to_lowercase();
    if q.len() < 2 {
        return Vec::new();
    }
    fints_client::all_banks()
        .into_iter()
        .filter(|b| b.blz.as_str().starts_with(&q) || b.name.as_str().to_lowercase().contains(&q))
        .take(20)
        .map(|b| BankHit {
            blz: b.blz.to_string(),
            name: b.name.to_string(),
        })
        .collect()
}

#[tauri::command]
pub fn bank_connections(app: AppHandle) -> AppResult<Vec<bank::BankConnection>> {
    let state = app.state::<AppState>();
    let conn = state.conn()?;
    bank::list_connections(&conn)
}

#[tauri::command]
pub fn save_bank_connection(
    app: AppHandle,
    input: bank::ConnectionInput,
) -> AppResult<bank::BankConnection> {
    let state = app.state::<AppState>();
    let conn = state.conn()?;
    bank::save_connection(&conn, input)
}

#[tauri::command]
pub fn delete_bank_connection(app: AppHandle, id: String) -> AppResult<()> {
    {
        let state = app.state::<AppState>();
        let conn = state.conn()?;
        bank::delete_connection(&conn, &id)?;
    }
    let path = state_path(&app, &id)?;
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn bank_sync(
    app: AppHandle,
    id: String,
    pin: Option<String>,
    remember: bool,
) -> AppResult<SyncStep> {
    let work = async {
        let product = product_id().ok_or_else(|| {
            msg(tr!(
                "Bank sync is not available in this build of Midas",
                "Der Bank-Abruf ist in diesem Build von Midas nicht verfügbar"
            ))
        })?;
        let connection = {
            let state = app.state::<AppState>();
            let conn = state.conn()?;
            bank::get_connection(&conn, &id)?
        };
        let key = bank::pin_key(&id);
        let pin = match pin.filter(|p| !p.is_empty()) {
            Some(pin) => {
                if remember {
                    crate::secrets::write(&key, &pin)?;
                } else {
                    crate::secrets::remove(&key)?;
                }
                pin
            }
            None => match crate::secrets::read(&key)? {
                Some(pin) => pin,
                None => {
                    return Ok(SyncStep {
                        need_pin: true,
                        ..Default::default()
                    })
                }
            },
        };
        let blz = connection.blz.unwrap_or_default();
        let config = fints_client::bank_by_blz(&blz).ok_or_else(|| {
            msg(tr!(
                "This bank does not offer FinTS",
                "Diese Bank bietet kein FinTS an"
            ))
        })?;
        let user = UserId::new(connection.user_id.unwrap_or_default());
        let creds = Credentials::new(user.clone(), Pin::new(pin));
        let client = BankClient::new(config.clone(), ProductId::new(product));
        let path = state_path(&app, &id)?;
        let session = std::fs::read_to_string(&path)
            .ok()
            .and_then(|json| SessionState::from_json(&json).ok())
            .unwrap_or_else(|| SessionState::new(&config.blz, &user));
        let (dialog, step) = match jobs::open(&client, &creds, &session).await {
            Ok(opened) => opened,
            Err(e) if e.is_credentials_error() => {
                crate::secrets::remove(&key)?;
                return Err(msg(tr!(
                    "The bank did not accept the PIN or the login is locked. A remembered PIN was removed. {e}",
                    "Die Bank hat die PIN nicht angenommen oder der Zugang ist gesperrt. Eine gemerkte PIN wurde gelöscht. {e}"
                )));
            }
            Err(e) => return Err(fail(e)),
        };
        let run = Run {
            connection_id: id.clone(),
            dialog,
            waiting: None,
            targets: Vec::new(),
            index: 0,
            balance: None,
            done: SyncStep::default(),
            state_path: path,
        };
        drive(&app, run, Next::Open(step)).await
    };
    guarded(&app, &id, work).await
}

fn take(app: &AppHandle, run: &str) -> AppResult<Run> {
    app.state::<Runs>()
        .0
        .lock()
        .unwrap()
        .remove(run)
        .ok_or_else(|| {
            msg(tr!(
                "The bank session has ended. Start again.",
                "Die Sitzung mit der Bank ist beendet. Bitte neu starten."
            ))
        })
}

async fn resume(app: &AppHandle, run_id: &str, tan: Option<String>) -> AppResult<SyncStep> {
    let mut run = take(app, run_id)?;
    let id = run.connection_id.clone();
    let work = async {
        let next = async {
            let waiting = run.waiting.take().ok_or_else(|| fail("no TAN pending"))?;
            let dialog = &mut run.dialog;
            Ok::<_, AppError>(match (waiting, tan) {
                (Waiting::Open(r), Some(t)) => {
                    Next::Open(dialog.submit_tan(r, &t).await.map_err(fail)?)
                }
                (Waiting::Open(r), None) => Next::Open(dialog.poll(r).await.map_err(fail)?),
                (Waiting::Balance(r), Some(t)) => {
                    Next::Balance(dialog.submit_tan(r, &t).await.map_err(fail)?)
                }
                (Waiting::Balance(r), None) => Next::Balance(dialog.poll(r).await.map_err(fail)?),
                (Waiting::Statement(r), Some(t)) => {
                    Next::Statement(dialog.submit_tan(r, &t).await.map_err(fail)?)
                }
                (Waiting::Statement(r), None) => {
                    Next::Statement(dialog.poll(r).await.map_err(fail)?)
                }
            })
        }
        .await;
        match next {
            Ok(next) => drive(app, run, next).await,
            Err(e) => {
                close(run).await;
                Err(e)
            }
        }
    };
    guarded(app, &id, work).await
}

#[tauri::command]
pub async fn bank_sync_tan(app: AppHandle, run: String, tan: String) -> AppResult<SyncStep> {
    resume(&app, &run, Some(tan.trim().to_string())).await
}

#[tauri::command]
pub async fn bank_sync_poll(app: AppHandle, run: String) -> AppResult<SyncStep> {
    resume(&app, &run, None).await
}

#[tauri::command]
pub async fn bank_sync_cancel(app: AppHandle, run: String) -> AppResult<()> {
    if let Ok(mut run) = take(&app, &run) {
        match run.waiting.take() {
            Some(Waiting::Open(r)) => drop(run.dialog.cancel(r)),
            Some(Waiting::Balance(r)) => drop(run.dialog.cancel(r)),
            Some(Waiting::Statement(r)) => drop(run.dialog.cancel(r)),
            None => {}
        }
        close(run).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tx(extra: serde_json::Value) -> Transaction {
        let mut base = json!({
            "date": "2026-11-20",
            "amount": "-12.34",
            "currency": "EUR",
            "reversal": false,
            "raw": {},
            "status": "Booked",
            "applicant_name": "Kiosk Sonne",
            "applicant_iban": "DE02120300000000202051",
            "purpose": "Einkauf Filiale 12",
            "posting_text": "KARTENZAHLUNG"
        });
        base.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(base).unwrap()
    }

    #[test]
    fn bank_transactions_become_bookings() {
        let b = booking(&tx(json!({
            "valuta_date": "2026-11-21",
            "mandate_id": "M-1",
            "creditor_id": "DE98ZZZ09999999999"
        })))
        .unwrap();
        assert_eq!(b.date, NaiveDate::from_ymd_opt(2026, 11, 20).unwrap());
        assert_eq!(b.value_date, NaiveDate::from_ymd_opt(2026, 11, 21));
        assert_eq!(b.amount_cents, -1234);
        assert_eq!(b.currency, "EUR");
        assert_eq!(b.counterparty.as_deref(), Some("Kiosk Sonne"));
        assert_eq!(b.iban.as_deref(), Some("DE02120300000000202051"));
        assert_eq!(b.purpose.as_deref(), Some("Einkauf Filiale 12"));
        assert_eq!(b.mandate.as_deref(), Some("M-1"));
        assert_eq!(b.creditor.as_deref(), Some("DE98ZZZ09999999999"));
    }

    #[test]
    fn pending_entries_are_left_out_and_posting_text_fills_a_missing_purpose() {
        assert!(booking(&tx(json!({ "status": "Pending" }))).is_none());
        let b = booking(&tx(json!({ "purpose": null, "amount": "2500" }))).unwrap();
        assert_eq!(b.purpose.as_deref(), Some("KARTENZAHLUNG"));
        assert_eq!(b.amount_cents, 250000);
    }

    #[test]
    fn no_registration_number_is_checked_in() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        for entry in std::fs::read_dir(dir).unwrap() {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap_or_default();
            let suspicious = text
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|w| w.len() == 25)
                .filter(|w| {
                    w.chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                })
                .count();
            assert_eq!(suspicious, 0);
        }
    }

    #[test]
    fn the_bank_directory_knows_the_large_banks() {
        assert!(fints_banks("sparkasse".into()).len() > 5);
        assert!(fints_banks("x".into()).is_empty());
    }
}
