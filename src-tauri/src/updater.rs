use std::time::{Duration, SystemTime};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::db::AppState;
use crate::error::{msg, AppResult};

const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY: Duration = Duration::from_secs(15 * 60);
const TICK: Duration = Duration::from_secs(60);
const FAKE_UPDATE: &str = "MIDAS_FAKE_UPDATE";
#[cfg(debug_assertions)]
const FAKE_INSTALLED: &str = "MIDAS_FAKE_INSTALLED";
const AVAILABLE_EVENT: &str = "update-available";
#[cfg(all(mobile, not(debug_assertions)))]
const LATEST: &str = "https://github.com/jannikmenzel/midas/releases/latest/download/latest.json";
#[cfg(all(desktop, not(debug_assertions)))]
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub struct UpdateState {
    running: tauri::async_runtime::Mutex<()>,
    available: std::sync::Mutex<Option<Release>>,
}

impl UpdateState {
    fn available(&self) -> Option<Release> {
        self.available
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn set_available(&self, release: Option<Release>) {
        *self.available.lock().unwrap_or_else(|e| e.into_inner()) = release;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Release {
    pub version: String,
    pub notes: Vec<NoteSection>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NoteSection {
    pub title: String,
    pub items: Vec<String>,
}

#[derive(Serialize)]
pub struct UpdateStatus {
    pub current: String,
    pub available: Option<Release>,
    pub download: bool,
}

pub fn parse_notes(markdown: &str) -> Vec<NoteSection> {
    let mut sections: Vec<NoteSection> = Vec::new();
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            let title = trimmed.trim_start_matches('#').trim().to_string();
            sections.push(NoteSection {
                title,
                items: Vec::new(),
            });
            continue;
        }
        let item = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "));
        if item.is_none() && trimmed.is_empty() {
            continue;
        }
        if sections.is_empty() {
            sections.push(NoteSection {
                title: String::new(),
                items: Vec::new(),
            });
        }
        let Some(section) = sections.last_mut() else {
            continue;
        };
        if let Some(item) = item {
            section.items.push(item.trim().to_string());
        } else if let Some(last) = section.items.last_mut() {
            last.push(' ');
            last.push_str(trimmed);
        }
    }
    sections.retain(|s| !s.items.is_empty());
    sections
}

#[cfg(any(debug_assertions, test))]
fn latest_changelog_notes(changelog: &str) -> &str {
    changelog
        .split("\n## ")
        .skip(1)
        .map(|section| section.split_once('\n').map_or("", |(_, body)| body).trim())
        .find(|body| !body.is_empty())
        .unwrap_or_default()
}

#[cfg(any(all(mobile, not(debug_assertions)), test))]
fn newer(candidate: &str, current: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        v.trim_start_matches('v')
            .split(['.', '-', '+'])
            .map_while(|p| p.parse().ok())
            .collect()
    };
    parts(candidate) > parts(current)
}

fn is_new(announced: Option<&Release>, version: &str) -> bool {
    announced.is_none_or(|r| r.version != version)
}

fn next_check(now: SystemTime, succeeded: bool) -> SystemTime {
    now + if succeeded { INTERVAL } else { RETRY }
}

fn no_update() -> crate::error::AppError {
    msg(crate::i18n::tr!(
        "No update available",
        "Kein Update verfügbar"
    ))
}

#[cfg(debug_assertions)]
fn fake_version() -> Option<String> {
    std::env::var(FAKE_UPDATE)
        .ok()
        .filter(|_| std::env::var_os(FAKE_INSTALLED).is_none())
}

#[cfg(debug_assertions)]
fn current_version(app: &AppHandle) -> String {
    std::env::var(FAKE_INSTALLED).unwrap_or_else(|_| app.package_info().version.to_string())
}

#[cfg(not(debug_assertions))]
fn current_version(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}

#[cfg(debug_assertions)]
async fn pause() -> AppResult<()> {
    tauri::async_runtime::spawn_blocking(|| std::thread::sleep(Duration::from_secs(2)))
        .await
        .map_err(|e| msg(e.to_string()))
}

#[cfg(debug_assertions)]
async fn fetch(_app: &AppHandle) -> AppResult<Option<Release>> {
    let Some(version) = fake_version() else {
        return Ok(None);
    };
    pause().await?;
    let changelog =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../CHANGELOG.md"))
            .unwrap_or_default();
    Ok(Some(Release {
        version,
        notes: parse_notes(latest_changelog_notes(&changelog)),
    }))
}

#[cfg(debug_assertions)]
async fn install(_app: &AppHandle) -> AppResult<()> {
    let Some(version) = fake_version() else {
        return Err(no_update());
    };
    pause().await?;
    std::env::set_var(FAKE_INSTALLED, version);
    Ok(())
}

#[cfg(all(desktop, not(debug_assertions)))]
async fn fetch(app: &AppHandle) -> AppResult<Option<Release>> {
    use tauri_plugin_updater::UpdaterExt;
    let update = app
        .updater()
        .map_err(|e| msg(e.to_string()))?
        .check()
        .await
        .map_err(|e| msg(e.to_string()))?;
    Ok(update.map(|u| Release {
        notes: parse_notes(u.body.as_deref().unwrap_or_default()),
        version: u.version,
    }))
}

#[cfg(all(desktop, not(debug_assertions)))]
async fn install(app: &AppHandle) -> AppResult<()> {
    use tauri_plugin_updater::UpdaterExt;
    let updater = app
        .updater_builder()
        .timeout(DOWNLOAD_TIMEOUT)
        .build()
        .map_err(|e| msg(e.to_string()))?;
    let Some(update) = updater.check().await.map_err(|e| msg(e.to_string()))? else {
        return Err(no_update());
    };
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| msg(e.to_string()))
}

#[cfg(all(mobile, not(debug_assertions)))]
async fn fetch(app: &AppHandle) -> AppResult<Option<Release>> {
    let current = current_version(app);
    tauri::async_runtime::spawn_blocking(move || {
        let latest: serde_json::Value = ureq::get(LATEST)
            .timeout(Duration::from_secs(20))
            .call()
            .map_err(|e| msg(e.to_string()))?
            .into_string()
            .map_err(|e| msg(e.to_string()))
            .and_then(|body| serde_json::from_str(&body).map_err(|e| msg(e.to_string())))?;
        let version = latest["version"]
            .as_str()
            .unwrap_or_default()
            .trim_start_matches('v')
            .to_string();
        Ok(newer(&version, &current).then(|| Release {
            notes: parse_notes(latest["notes"].as_str().unwrap_or_default()),
            version,
        }))
    })
    .await
    .map_err(|e| msg(e.to_string()))?
}

#[cfg(all(mobile, not(debug_assertions)))]
async fn install(app: &AppHandle) -> AppResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let Some(release) = app.state::<UpdateState>().available() else {
        return Err(no_update());
    };
    let v = release.version;
    let url = format!(
        "https://github.com/jannikmenzel/midas/releases/download/v{v}/Midas_{v}_android_aarch64.apk"
    );
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| msg(e.to_string()))
}

#[cfg(debug_assertions)]
fn relaunch(app: &AppHandle) {
    app.state::<UpdateState>().set_available(None);
    for window in app.webview_windows().values() {
        let _ = window.eval("location.reload()");
    }
}

#[cfg(all(desktop, not(debug_assertions)))]
fn relaunch(app: &AppHandle) {
    app.restart()
}

#[cfg(all(mobile, not(debug_assertions)))]
fn relaunch(_app: &AppHandle) {}

async fn check(app: &AppHandle) -> AppResult<Option<Release>> {
    let state = app.state::<UpdateState>();
    let _running = state.running.lock().await;
    let Some(release) = fetch(app).await? else {
        state.set_available(None);
        return Ok(None);
    };
    if is_new(state.available().as_ref(), &release.version) {
        state.set_available(Some(release.clone()));
        let _ = app.emit(AVAILABLE_EVENT, &release);
    }
    Ok(Some(release))
}

fn enabled(app: &AppHandle) -> bool {
    app.state::<AppState>()
        .conn()
        .ok()
        .and_then(|conn| crate::settings::get_settings(&conn).ok())
        .is_some_and(|s| s.check_updates)
}

pub fn spawn(app: AppHandle) {
    if cfg!(debug_assertions) && std::env::var_os(FAKE_UPDATE).is_none() {
        return;
    }
    std::thread::spawn(move || {
        let mut due = SystemTime::UNIX_EPOCH;
        loop {
            let now = SystemTime::now();
            if now >= due && enabled(&app) {
                let result = tauri::async_runtime::block_on(check(&app));
                if let Err(e) = &result {
                    eprintln!("[updater] {e}");
                }
                due = next_check(now, result.is_ok());
            }
            std::thread::sleep(TICK);
        }
    });
}

#[tauri::command]
pub fn update_status(app: AppHandle) -> UpdateStatus {
    UpdateStatus {
        current: current_version(&app),
        available: app.state::<UpdateState>().available(),
        download: cfg!(mobile),
    }
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> AppResult<Option<Release>> {
    check(&app).await
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> AppResult<()> {
    let state = app.state::<UpdateState>();
    let _running = state.running.lock().await;
    install(&app).await?;
    relaunch(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(title: &str, items: &[&str]) -> NoteSection {
        NoteSection {
            title: title.into(),
            items: items.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn notes_are_grouped_by_heading() {
        let notes =
            "### Added\n\n- Order import\n- Automatic updates\n\n### Fixed\n\n- Duplicates\n";
        assert_eq!(
            parse_notes(notes),
            vec![
                section("Added", &["Order import", "Automatic updates"]),
                section("Fixed", &["Duplicates"])
            ]
        );
    }

    #[test]
    fn wrapped_lines_continue_the_previous_item() {
        let notes = "### Fixed\n- A long entry that\n  wraps onto the next line\n* Star bullet";
        assert_eq!(
            parse_notes(notes),
            vec![section(
                "Fixed",
                &["A long entry that wraps onto the next line", "Star bullet"]
            )]
        );
        assert!(parse_notes("See CHANGELOG.md for details.").is_empty());
    }

    #[test]
    fn fake_update_uses_the_first_filled_changelog_section() {
        let changelog = "# Changelog\n\n## [Unreleased]\n\n## [0.1.2] - 2026-10-18\n\n### Added\n\n- List view\n";
        assert_eq!(
            latest_changelog_notes(changelog),
            "### Added\n\n- List view"
        );
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(newer("0.10.0", "0.9.3"));
        assert!(newer("v0.2.0", "0.1.0"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("", "0.1.0"));
    }

    #[test]
    fn checks_back_off_and_announce_once() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        assert_eq!(next_check(now, true), now + INTERVAL);
        assert_eq!(next_check(now, false), now + RETRY);
        let announced = Release {
            version: "0.2.0".into(),
            notes: Vec::new(),
        };
        assert!(is_new(None, "0.2.0"));
        assert!(!is_new(Some(&announced), "0.2.0"));
        assert!(is_new(Some(&announced), "0.2.1"));
    }
}
