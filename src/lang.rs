//! Ausgabesprache. Jeder Text steht mit beiden Fassungen direkt im Code: `t!("deutsch", "english")`.

use clap::ValueEnum;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Lang {
    De,
    En,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set(lang: Lang) {
    ENGLISH.store(lang == Lang::En, Ordering::Relaxed);
}

pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Deutsch auf deutschem Windows, auch in Österreich und der Schweiz, sonst Englisch.
pub fn from_langid(id: u16) -> Lang {
    const PRIMARY: u16 = 0x3ff;
    const GERMAN: u16 = 0x07;
    if id & PRIMARY == GERMAN { Lang::De } else { Lang::En }
}

/// `--lang` muss schon vor dem Auswerten der Befehlszeile gelten, sonst wäre die Hilfe
/// in der falschen Sprache. Ungültige Werte meldet danach clap.
pub fn choose(args: impl IntoIterator<Item = String>) -> Lang {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let value = if arg == "--lang" { args.next() } else { arg.strip_prefix("--lang=").map(Into::into) };
        if let Some(lang) = value.and_then(|v| Lang::from_str(&v, true).ok()) {
            return lang;
        }
    }
    from_langid(unsafe { GetUserDefaultUILanguage() })
}

/// Text in der gewählten Sprache, sonst wie `format!`
#[macro_export]
macro_rules! t {
    ($de:literal, $en:literal $(, $($args:tt)*)?) => {
        if $crate::lang::is_english() { format!($en $(, $($args)*)?) } else { format!($de $(, $($args)*)?) }
    };
}

/// `println!` in der gewählten Sprache
#[macro_export]
macro_rules! say {
    ($($text:tt)*) => { println!("{}", $crate::t!($($text)*)) };
}

/// `eprintln!` in der gewählten Sprache
#[macro_export]
macro_rules! complain {
    ($($text:tt)*) => { eprintln!("{}", $crate::t!($($text)*)) };
}

/// `bail!` in der gewählten Sprache
#[macro_export]
macro_rules! fail {
    ($($text:tt)*) => { anyhow::bail!($crate::t!($($text)*)) };
}

/// `anyhow!` in der gewählten Sprache
#[macro_export]
macro_rules! error {
    ($($text:tt)*) => { anyhow::anyhow!($crate::t!($($text)*)) };
}
