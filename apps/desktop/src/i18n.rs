//! Interface language. English and Brazilian Portuguese are written side by side
//! at each call site with `tr!` (static text) or `tf!` (formatted text), so no
//! key catalogue can drift from the code. The agent answers in whatever language
//! the person writes; this only governs Forge's own interface text.
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Pt,
}

impl Lang {
    pub const ALL: [Self; 2] = [Self::En, Self::Pt];
    pub fn id(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Pt => "pt-BR",
        }
    }
    /// Each language names itself, so a person can always find their own.
    pub fn name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Pt => "Português (Brasil)",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim().to_ascii_lowercase();
        if value.starts_with("pt") {
            Some(Self::Pt)
        } else if value.starts_with("en") {
            Some(Self::En)
        } else {
            None
        }
    }
}

const UNSET: u8 = 0;
static CURRENT: AtomicU8 = AtomicU8::new(UNSET);

fn encode(lang: Lang) -> u8 {
    match lang {
        Lang::En => 1,
        Lang::Pt => 2,
    }
}

/// Current interface language; resolved from `FORGE_LANG` or the OS on first use.
pub fn lang() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Pt,
        _ => {
            let detected = detect();
            let _ = CURRENT.compare_exchange(
                UNSET,
                encode(detected),
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
            lang()
        }
    }
}

pub fn set(lang: Lang) {
    CURRENT.store(encode(lang), Ordering::Relaxed);
}

pub fn is_pt() -> bool {
    lang() == Lang::Pt
}

/// Applies a saved preference (`"language"` in preferences.json); absent or
/// `"system"` keeps the environment/OS choice.
pub fn apply_preference(preferences: &serde_json::Value) {
    match preferences["language"].as_str().and_then(Lang::parse) {
        Some(lang) => set(lang),
        None => set(detect()),
    }
}

/// `FORGE_LANG` wins; otherwise the Windows UI language. Anything that is not
/// Portuguese falls back to English.
pub fn detect() -> Lang {
    if let Some(lang) = std::env::var("FORGE_LANG")
        .ok()
        .as_deref()
        .and_then(Lang::parse)
    {
        return lang;
    }
    os_language().unwrap_or(Lang::En)
}

#[cfg(windows)]
fn os_language() -> Option<Lang> {
    // Primary language id 0x16 is Portuguese (all regions).
    // SAFETY: no arguments or preconditions; it only reads the user's UI language.
    let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    Some(if id & 0x3ff == 0x16 {
        Lang::Pt
    } else {
        Lang::En
    })
}

#[cfg(not(windows))]
fn os_language() -> Option<Lang> {
    std::env::var("LANG").ok().as_deref().and_then(Lang::parse)
}

/// `tr!("English", "Português")` → `&'static str` in the current language.
#[macro_export]
macro_rules! tr {
    ($en:expr, $pt:expr $(,)?) => {
        if $crate::i18n::is_pt() { $pt } else { $en }
    };
}

/// `tf!("Saved {name}", "{name} salvo")` → `String`; both literals may capture
/// the same inline arguments, or take trailing positional ones.
#[macro_export]
macro_rules! tf {
    ($en:literal, $pt:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::is_pt() { format!($pt $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}

/// Lib tests share one process-global language. A test that asserts interface
/// text holds this guard (English pinned) so the language test cannot flip it.
#[cfg(test)]
pub(crate) fn pin_english() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    set(Lang::En);
    guard
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_tags() {
        assert_eq!(Lang::parse("pt-BR"), Some(Lang::Pt));
        assert_eq!(Lang::parse("PT"), Some(Lang::Pt));
        assert_eq!(Lang::parse("en-US"), Some(Lang::En));
        assert_eq!(Lang::parse("system"), None);
    }

    #[test]
    fn macros_follow_current_language() {
        let _pinned = pin_english();
        let name = "x";
        set(Lang::Pt);
        assert_eq!(tr!("Cancel", "Cancelar"), "Cancelar");
        assert_eq!(tf!("Saved {name}", "{name} salvo"), "x salvo");
        set(Lang::En);
        assert_eq!(tr!("Cancel", "Cancelar"), "Cancel");
        assert_eq!(tf!("Saved {}", "{} salvo", name), "Saved x");
    }
}
