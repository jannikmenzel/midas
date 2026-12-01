use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::error::{msg, AppError, AppResult};
use crate::i18n::tr;

const SERVICE: &str = "app.midas";

fn unavailable(e: impl std::fmt::Display) -> AppError {
    msg(tr!(
        "The secure storage of the system is not available: {e}",
        "Der sichere Speicher des Systems ist nicht verfügbar: {e}"
    ))
}

const BUNDLE: &str = "secrets";

type Bundle = BTreeMap<String, String>;

static CACHE: Mutex<Option<Bundle>> = Mutex::new(None);

fn with_bundle<T>(f: impl FnOnce(&mut Bundle) -> AppResult<T>) -> AppResult<T> {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.is_none() {
        let loaded = store::get(SERVICE, BUNDLE)
            .map_err(unavailable)?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        *cache = Some(loaded);
    }
    f(cache.get_or_insert_with(Bundle::new))
}

fn ascii_json(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

fn persist(bundle: &Bundle) -> AppResult<()> {
    store::set(
        SERVICE,
        BUNDLE,
        &ascii_json(&serde_json::to_string(bundle)?),
    )
    .map_err(unavailable)
}

pub fn read(key: &str) -> AppResult<Option<String>> {
    with_bundle(|bundle| {
        if let Some(value) = bundle.get(key) {
            return Ok(Some(value.clone()));
        }
        let Some(value) = store::get(SERVICE, key).map_err(unavailable)? else {
            return Ok(None);
        };
        bundle.insert(key.into(), value.clone());
        persist(bundle)?;
        store::remove(SERVICE, key).ok();
        Ok(Some(value))
    })
}

pub fn write(key: &str, value: &str) -> AppResult<()> {
    with_bundle(|bundle| {
        if bundle.get(key).map(String::as_str) == Some(value) {
            return Ok(());
        }
        bundle.insert(key.into(), value.into());
        persist(bundle)
    })
}

pub fn remove(key: &str) -> AppResult<()> {
    with_bundle(|bundle| {
        if bundle.remove(key).is_some() {
            persist(bundle)?;
        }
        store::remove(SERVICE, key).map_err(unavailable)
    })
}

#[cfg(any(test, all(debug_assertions, target_os = "macos")))]
fn decode_cli_password(out: &str) -> String {
    let out = out.strip_suffix('\n').unwrap_or(out);
    let hex = out.len().is_multiple_of(2)
        && !out.is_empty()
        && out.bytes().all(|b| b.is_ascii_hexdigit());
    if hex {
        let bytes: Option<Vec<u8>> = (0..out.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&out[i..i + 2], 16).ok())
            .collect();
        if let Some(text) = bytes
            .filter(|b| b.iter().any(|&c| c >= 0x80))
            .and_then(|b| String::from_utf8(b).ok())
        {
            return text;
        }
    }
    out.to_string()
}

#[cfg(all(not(test), debug_assertions, target_os = "macos"))]
mod store {
    use std::process::{Command, Output};

    const NOT_FOUND: i32 = 44;

    fn security(args: &[&str]) -> Result<Output, String> {
        Command::new("/usr/bin/security")
            .args(args)
            .output()
            .map_err(|e| e.to_string())
    }

    fn failed(out: &Output) -> String {
        String::from_utf8_lossy(&out.stderr).trim().to_string()
    }

    pub fn get(service: &str, key: &str) -> Result<Option<String>, String> {
        let out = security(&["find-generic-password", "-s", service, "-a", key, "-w"])?;
        match out.status.code() {
            Some(0) => Ok(Some(super::decode_cli_password(&String::from_utf8_lossy(
                &out.stdout,
            )))),
            Some(NOT_FOUND) => Ok(None),
            _ => Err(failed(&out)),
        }
    }

    pub fn set(service: &str, key: &str, value: &str) -> Result<(), String> {
        let out = security(&[
            "add-generic-password",
            "-U",
            "-s",
            service,
            "-a",
            key,
            "-w",
            value,
        ])?;
        if out.status.success() {
            Ok(())
        } else {
            Err(failed(&out))
        }
    }

    pub fn remove(service: &str, key: &str) -> Result<(), String> {
        let out = security(&["delete-generic-password", "-s", service, "-a", key])?;
        match out.status.code() {
            Some(0) | Some(NOT_FOUND) => Ok(()),
            _ => Err(failed(&out)),
        }
    }
}

#[cfg(all(not(test), not(all(debug_assertions, target_os = "macos"))))]
mod store {
    use keyring_core::{Entry, Error};
    use std::sync::OnceLock;

    fn ready() -> Result<(), String> {
        static READY: OnceLock<()> = OnceLock::new();
        if READY.get().is_some() {
            return Ok(());
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let store = apple_native_keyring_store::keychain::Store::new();
        #[cfg(target_os = "windows")]
        let store = windows_native_keyring_store::Store::new();
        #[cfg(target_os = "android")]
        let store = android_native_keyring_store::Store::new();
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        let store = zbus_secret_service_keyring_store::Store::new();
        keyring_core::set_default_store(store.map_err(|e| e.to_string())?);
        let _ = READY.set(());
        Ok(())
    }

    pub fn get(service: &str, key: &str) -> Result<Option<String>, String> {
        ready()?;
        match Entry::new(service, key).and_then(|e| e.get_password()) {
            Ok(value) => Ok(Some(value)),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn set(service: &str, key: &str, value: &str) -> Result<(), String> {
        ready()?;
        Entry::new(service, key)
            .and_then(|e| e.set_password(value))
            .map_err(|e| e.to_string())
    }

    pub fn remove(service: &str, key: &str) -> Result<(), String> {
        ready()?;
        match Entry::new(service, key).and_then(|e| e.delete_credential()) {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod store {
    use std::collections::HashMap;
    use std::sync::Mutex;

    static VALUES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

    pub fn get(service: &str, key: &str) -> Result<Option<String>, String> {
        let values = VALUES.lock().unwrap();
        Ok(values
            .as_ref()
            .and_then(|v| v.get(&format!("{service}/{key}")).cloned()))
    }

    pub fn set(service: &str, key: &str, value: &str) -> Result<(), String> {
        VALUES
            .lock()
            .unwrap()
            .get_or_insert_with(HashMap::new)
            .insert(format!("{service}/{key}"), value.into());
        Ok(())
    }

    pub fn remove(service: &str, key: &str) -> Result<(), String> {
        if let Some(values) = VALUES.lock().unwrap().as_mut() {
            values.remove(&format!("{service}/{key}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_single_entries_move_into_the_bundle() {
        store::set(SERVICE, "legacy-key", "old").unwrap();
        assert_eq!(read("legacy-key").unwrap().as_deref(), Some("old"));
        assert_eq!(store::get(SERVICE, "legacy-key").unwrap(), None);
        assert_eq!(read("legacy-key").unwrap().as_deref(), Some("old"));
        remove("legacy-key").unwrap();
        assert_eq!(read("legacy-key").unwrap(), None);
    }

    #[test]
    fn the_bundle_is_stored_as_plain_ascii() {
        let json = serde_json::to_string(&Bundle::from([(
            "k".into(),
            "Gr\u{fc}\u{df}e \u{1f511}".into(),
        )]))
        .unwrap();
        let ascii = ascii_json(&json);
        assert!(ascii.is_ascii());
        let back: Bundle = serde_json::from_str(&ascii).unwrap();
        assert_eq!(back["k"], "Gr\u{fc}\u{df}e \u{1f511}");
    }

    #[test]
    fn hex_output_of_the_security_tool_is_decoded() {
        assert_eq!(decode_cli_password("12345\n"), "12345");
        assert_eq!(decode_cli_password("abcd\n"), "abcd");
        assert_eq!(decode_cli_password("47c3bc6e\n"), "G\u{fc}n");
        assert_eq!(decode_cli_password("{\"a\":\"b\"}\n"), "{\"a\":\"b\"}");
    }

    #[test]
    fn written_values_are_read_back_and_removed() {
        write("bundle-key", "one").unwrap();
        write("bundle-key", "two").unwrap();
        assert_eq!(read("bundle-key").unwrap().as_deref(), Some("two"));
        let stored = store::get(SERVICE, BUNDLE).unwrap().unwrap();
        assert!(stored.contains("bundle-key"));
        remove("bundle-key").unwrap();
        assert_eq!(read("bundle-key").unwrap(), None);
    }
}
