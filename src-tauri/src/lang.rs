//! The two languages of the interface. English comes first; a French text always sits next to the English one, so that
//! neither can be forgotten.

use std::sync::atomic::{AtomicBool, Ordering};

static FRENCH: AtomicBool = AtomicBool::new(false);

/// "en", "fr", or anything else to follow Windows.
pub fn is_french(choice: &str) -> bool {
    match choice {
        "en" => false,
        "fr" => true,
        _ => crate::win::shows_french(),
    }
}

pub fn set(choice: &str) {
    FRENCH.store(is_french(choice), Ordering::Relaxed);
}

pub fn french() -> bool {
    FRENCH.load(Ordering::Relaxed)
}

/// A text without anything to fill in.
pub fn pick(en: &'static str, fr: &'static str) -> &'static str {
    if french() { fr } else { en }
}

/// `format!` in the language of the interface.
#[macro_export]
macro_rules! say {
    ($en:literal, $fr:literal $(, $arg:expr)* $(,)?) => {
        if $crate::lang::french() { format!($fr $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}
