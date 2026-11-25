use std::sync::atomic::{AtomicBool, Ordering};

static GERMAN: AtomicBool = AtomicBool::new(false);

pub fn set_language(lang: &str) {
    GERMAN.store(lang == "de", Ordering::Relaxed);
}

pub fn is_de() -> bool {
    GERMAN.load(Ordering::Relaxed)
}

macro_rules! tr {
    ($en:literal, $de:literal) => {
        if $crate::i18n::is_de() { format!($de) } else { format!($en) }
    };
    ($en:literal, $de:literal, $($arg:tt)*) => {
        if $crate::i18n::is_de() { format!($de, $($arg)*) } else { format!($en, $($arg)*) }
    };
}
pub(crate) use tr;
