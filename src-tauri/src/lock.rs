use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::AppHandle;

use crate::error::{msg, AppError, AppResult};
use crate::i18n::tr;
use crate::sync::data_dir;

const FILE: &str = "lock.json";
const ROUNDS: u32 = 100_000;
const MAX_ATTEMPTS: u32 = 5;
const COOLDOWN: Duration = Duration::from_secs(30);

static PROMPTING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Biometrics {
    pub available: bool,
    pub enabled: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredPin {
    salt: String,
    hash: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    pin: Option<StoredPin>,
    biometrics: bool,
}

#[derive(Default)]
struct Throttle {
    failures: u32,
    until: Option<Instant>,
}

impl Throttle {
    fn wait(&self, now: Instant) -> Option<u64> {
        self.until
            .filter(|until| *until > now)
            .map(|until| (until - now).as_secs().max(1))
    }

    fn record(&mut self, now: Instant, correct: bool) {
        if correct {
            *self = Throttle::default();
            return;
        }
        self.failures += 1;
        if self.failures >= MAX_ATTEMPTS {
            self.failures = 0;
            self.until = Some(now + COOLDOWN);
        }
    }
}

static THROTTLE: Mutex<Throttle> = Mutex::new(Throttle {
    failures: 0,
    until: None,
});

fn load(dir: &Path) -> Stored {
    std::fs::read(dir.join(FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn store(dir: &Path, stored: &Stored) -> AppResult<()> {
    if stored.pin.is_none() {
        return match std::fs::remove_file(dir.join(FILE)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec(stored)?)?;
    std::fs::rename(tmp, dir.join(FILE))?;
    Ok(())
}

fn hash_pin(salt: &str, pin: &str) -> String {
    let mut digest = Sha256::digest(format!("{salt}:{pin}").as_bytes());
    for _ in 0..ROUNDS {
        digest = Sha256::digest(digest);
    }
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn valid_pin(pin: &str) -> bool {
    pin.len() == 5 && pin.bytes().all(|b| b.is_ascii_digit())
}

fn matches(stored: &StoredPin, pin: &str) -> bool {
    valid_pin(pin) && hash_pin(&stored.salt, pin) == stored.hash
}

fn attempt(stored: &StoredPin, pin: &str) -> AppResult<bool> {
    let now = Instant::now();
    let mut throttle = THROTTLE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(seconds) = throttle.wait(now) {
        return Err(msg(tr!(
            "Too many attempts. Try again in {seconds} s.",
            "Zu viele Versuche. In {seconds} s erneut versuchen."
        )));
    }
    let correct = matches(stored, pin);
    throttle.record(now, correct);
    Ok(correct)
}

fn change_pin(dir: &Path, current: Option<String>, pin: Option<String>) -> AppResult<bool> {
    let mut stored = load(dir);
    if let Some(old) = &stored.pin {
        if !attempt(old, current.as_deref().unwrap_or_default())? {
            return Err(msg(tr!(
                "The current PIN is wrong.",
                "Die aktuelle PIN ist falsch."
            )));
        }
    }
    let Some(pin) = pin else {
        store(dir, &Stored::default())?;
        return Ok(false);
    };
    if !valid_pin(&pin) {
        return Err(msg(tr!(
            "The PIN must have exactly 5 digits.",
            "Die PIN muss genau 5 Ziffern haben."
        )));
    }
    let salt = uuid::Uuid::new_v4().simple().to_string();
    stored.pin = Some(StoredPin {
        hash: hash_pin(&salt, &pin),
        salt,
    });
    store(dir, &stored)?;
    Ok(true)
}

fn check_pin(dir: &Path, pin: &str) -> AppResult<bool> {
    match load(dir).pin {
        Some(stored) => attempt(&stored, pin),
        None => Ok(true),
    }
}

fn biometrics_on(dir: &Path) -> bool {
    let stored = load(dir);
    stored.pin.is_some() && stored.biometrics
}

fn switch_biometrics(dir: &Path, enabled: bool, verify: impl FnOnce() -> bool) -> AppResult<bool> {
    let mut stored = load(dir);
    if !enabled {
        stored.biometrics = false;
        store(dir, &stored)?;
        return Ok(false);
    }
    if stored.pin.is_none() {
        return Err(msg(tr!("Set a PIN first.", "Lege zuerst eine PIN fest.")));
    }
    if !verify() {
        return Ok(false);
    }
    stored.biometrics = true;
    store(dir, &stored)?;
    Ok(true)
}

fn unlock_with(dir: &Path, verify: impl FnOnce() -> bool) -> bool {
    biometrics_on(dir) && verify()
}

fn prompt(app: &AppHandle) -> bool {
    use tauri_plugin_biometric::{AuthOptions, BiometricExt};
    PROMPTING.store(true, Ordering::Relaxed);
    let ok = app
        .biometric()
        .authenticate(
            tr!("unlock Midas", "Midas entsperren"),
            AuthOptions {
                title: Some("Midas".into()),
                cancel_title: Some(tr!("Use PIN", "PIN verwenden")),
                ..Default::default()
            },
        )
        .is_ok();
    PROMPTING.store(false, Ordering::Relaxed);
    ok
}

fn available(app: &AppHandle) -> bool {
    use tauri_plugin_biometric::BiometricExt;
    app.biometric().status().is_ok_and(|s| s.is_available)
}

async fn blocking<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&AppHandle, &Path) -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(move || f(&app, &data_dir(&app)?))
        .await
        .map_err(|e| AppError::Msg(e.to_string()))?
}

#[tauri::command]
pub fn pin_enabled(app: AppHandle) -> AppResult<bool> {
    Ok(load(&data_dir(&app)?).pin.is_some())
}

#[tauri::command]
pub async fn set_pin(
    app: AppHandle,
    current: Option<String>,
    pin: Option<String>,
) -> AppResult<bool> {
    blocking(app, |_, dir| change_pin(dir, current, pin)).await
}

#[tauri::command]
pub async fn unlock(app: AppHandle, pin: String) -> AppResult<bool> {
    blocking(app, move |_, dir| check_pin(dir, &pin)).await
}

#[tauri::command]
pub fn pin_cooldown() -> Option<u64> {
    THROTTLE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .wait(Instant::now())
}

#[tauri::command]
pub async fn biometrics_status(app: AppHandle) -> AppResult<Biometrics> {
    blocking(app, |app, dir| {
        Ok(Biometrics {
            available: available(app),
            enabled: biometrics_on(dir),
        })
    })
    .await
}

#[tauri::command]
pub async fn set_biometrics(app: AppHandle, enabled: bool) -> AppResult<bool> {
    blocking(app, move |app, dir| {
        switch_biometrics(dir, enabled, || prompt(app))
    })
    .await
}

#[tauri::command]
pub async fn unlock_biometrics(app: AppHandle) -> AppResult<bool> {
    blocking(app, |app, dir| Ok(unlock_with(dir, || prompt(app)))).await
}

#[cfg(mobile)]
pub fn on_window_event(app: &AppHandle, event: &tauri::WindowEvent) {
    use std::time::SystemTime;
    use tauri::Emitter;
    const GRACE: Duration = Duration::from_secs(30);
    static AWAY: Mutex<Option<SystemTime>> = Mutex::new(None);
    let mut away = AWAY.lock().unwrap_or_else(|e| e.into_inner());
    match event {
        tauri::WindowEvent::Suspended if !PROMPTING.load(Ordering::Relaxed) => {
            *away = Some(SystemTime::now());
        }
        tauri::WindowEvent::Resumed => {
            let left = away.take();
            if left.is_some_and(|t| t.elapsed().map_or(true, |d| d >= GRACE)) {
                let _ = app.emit("app-lock", ());
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(std::path::PathBuf);

    impl Dir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("midas-lock-{}", crate::util::new_id()));
            std::fs::create_dir_all(&path).unwrap();
            Dir(path)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn pin_is_stored_hashed_and_needs_the_current_one_to_change() {
        let d = Dir::new();
        let dir = d.0.as_path();
        assert!(load(dir).pin.is_none());
        assert!(check_pin(dir, "").unwrap(), "no PIN, nothing to unlock");

        assert!(
            change_pin(dir, None, Some("1234".into())).is_err(),
            "four digits"
        );
        assert!(
            change_pin(dir, None, Some("12a45".into())).is_err(),
            "digits only"
        );
        assert!(change_pin(dir, None, Some("04711".into())).unwrap());
        let raw = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(!raw.contains("04711"), "never in plain text");

        assert!(check_pin(dir, "04711").unwrap());
        assert!(
            change_pin(dir, Some("11111".into()), None).is_err(),
            "wrong current PIN"
        );
        assert!(change_pin(dir, Some("04711".into()), Some("99999".into())).unwrap());
        assert!(check_pin(dir, "99999").unwrap());
        assert!(!change_pin(dir, Some("99999".into()), None).unwrap());
        assert!(load(dir).pin.is_none());
        assert!(!dir.join(FILE).exists(), "no PIN, no file");
    }

    #[test]
    fn biometrics_need_a_pin_and_a_confirmed_prompt() {
        let d = Dir::new();
        let dir = d.0.as_path();
        assert!(switch_biometrics(dir, true, || true).is_err(), "no PIN yet");
        change_pin(dir, None, Some("04711".into())).unwrap();
        assert!(!unlock_with(dir, || true), "off until turned on");
        assert!(
            !switch_biometrics(dir, true, || false).unwrap(),
            "cancelled prompt"
        );
        assert!(!biometrics_on(dir));

        assert!(switch_biometrics(dir, true, || true).unwrap());
        assert!(biometrics_on(dir));
        assert!(unlock_with(dir, || true));
        assert!(!unlock_with(dir, || false), "wrong finger");

        assert!(!switch_biometrics(dir, false, || false).unwrap());
        assert!(!unlock_with(dir, || true), "turned off");

        switch_biometrics(dir, true, || true).unwrap();
        change_pin(dir, Some("04711".into()), Some("12345".into())).unwrap();
        assert!(biometrics_on(dir), "a new PIN keeps it on");
        change_pin(dir, Some("12345".into()), None).unwrap();
        assert!(!biometrics_on(dir), "removing the PIN turns it off");
        change_pin(dir, None, Some("12345".into())).unwrap();
        assert!(!unlock_with(dir, || true), "stays off with a new PIN");
    }

    #[test]
    fn five_wrong_attempts_pause_the_input() {
        let start = Instant::now();
        let mut t = Throttle::default();
        for _ in 0..MAX_ATTEMPTS - 1 {
            t.record(start, false);
            assert_eq!(t.wait(start), None);
        }
        t.record(start, false);
        assert_eq!(t.wait(start), Some(30));
        assert_eq!(t.wait(start + COOLDOWN), None, "free again after the pause");
        t.record(start + COOLDOWN, true);
        assert_eq!((t.failures, t.until), (0, None));
    }
}
