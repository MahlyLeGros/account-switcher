//! Langue de l'interface : anglais par défaut, français en option.
//! Le choix est gardé dans `lang.txt` à côté des profils.

use std::sync::atomic::{AtomicBool, Ordering};

static FRENCH: AtomicBool = AtomicBool::new(false);

/// Vrai si l'interface est en français.
pub fn fr() -> bool {
    FRENCH.load(Ordering::Relaxed)
}

pub fn set_french(on: bool) {
    FRENCH.store(on, Ordering::Relaxed);
}

/// Choisit le texte anglais ou français.
pub fn t<'a>(en: &'a str, fr_text: &'a str) -> &'a str {
    if fr() {
        fr_text
    } else {
        en
    }
}

/// `format!` en anglais ou en français : `tf!("Hello {x}", "Bonjour {x}")`.
#[macro_export]
macro_rules! tf {
    ($en:literal, $fr:literal $(, $a:expr)* $(,)?) => {
        if $crate::lang::fr() { format!($fr $(, $a)*) } else { format!($en $(, $a)*) }
    };
}
