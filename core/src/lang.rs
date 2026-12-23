//! Les deux langues de SkyDrop. Chaque appareil lit la sienne, même quand
//! l'ordinateur et le téléphone n'ont pas la même.

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Fr,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

impl Lang {
    /// À partir d'un code comme « fr-CH ». Tout ce qui n'est pas français est en anglais.
    pub fn of(tag: &str) -> Self {
        let main = tag.split(['-', '_']).next().unwrap_or_default();
        if main.eq_ignore_ascii_case("fr") { Lang::Fr } else { Lang::En }
    }

    /// La langue de cet ordinateur.
    pub fn current() -> Self {
        if ENGLISH.load(Ordering::Relaxed) { Lang::En } else { Lang::Fr }
    }

    /// À appeler une fois, au démarrage.
    pub fn set(self) {
        ENGLISH.store(self == Lang::En, Ordering::Relaxed);
    }

    pub fn code(self) -> &'static str {
        self.pick("fr", "en")
    }

    pub fn pick<T>(self, fr: T, en: T) -> T {
        match self {
            Lang::Fr => fr,
            Lang::En => en,
        }
    }

    pub fn items(self, count: usize) -> String {
        format!("{count} {}", self.pick("éléments", "items"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn francais_ou_anglais() {
        for tag in ["fr", "fr-CH", "fr_FR.UTF-8", "FR"] {
            assert_eq!(Lang::of(tag), Lang::Fr, "{tag}");
        }
        for tag in ["en-US", "de-CH", "fri", "", "1"] {
            assert_eq!(Lang::of(tag), Lang::En, "{tag}");
        }
    }
}
