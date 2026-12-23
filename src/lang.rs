//! Idioma de la interfaz. Los dos textos van juntos en cada sitio: `t("Abrir", "Open")`.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// 0 = el de Windows, 1 = español, 2 = inglés (los valores de `config::LANG`).
pub fn set(choice: i32) {
    ENGLISH.store(is_english(choice, unsafe { GetUserDefaultUILanguage() }), Relaxed);
}

/// Un Windows en cualquier idioma que no sea español ve Lince en inglés.
fn is_english(choice: i32, windows: u16) -> bool {
    match choice {
        1 => false,
        2 => true,
        _ => windows & 0x3FF != 0x0A, // los 10 bits bajos son el idioma; el resto, el país
    }
}

pub fn english() -> bool {
    ENGLISH.load(Relaxed)
}

pub fn t(es: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { es }
}

/// Como `t`, con huecos: `tf!("Abriendo «{title}»…", "Opening “{title}”…")`.
macro_rules! tf {
    ($es:literal, $en:literal $(, $a:expr)*) => {
        if crate::lang::english() { format!($en $(, $a)*) } else { format!($es $(, $a)*) }
    };
}
pub(crate) use tf;

#[cfg(test)]
mod tests {
    #[test]
    fn idioma() {
        use super::is_english;
        assert!(!is_english(0, 0x080A) && !is_english(0, 0x0C0A)); // español de México y de España
        assert!(is_english(0, 0x0409) && is_english(0, 0x0416) && is_english(0, 0x0407)); // inglés, portugués, alemán
        assert!(!is_english(1, 0x0409) && is_english(2, 0x080A));
    }
}
