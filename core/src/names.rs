//! Noms de fichiers : validation, adaptation à Windows, numérotation.

use crate::error::{Error, Result};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rules {
    Mac,
    Windows,
    Android,
}

pub const LOCAL: Rules = if cfg!(windows) {
    Rules::Windows
} else if cfg!(target_os = "android") {
    Rules::Android
} else {
    Rules::Mac
};

/// Marge sous la limite de 255, pour pouvoir ajouter un numéro.
const MAX_LEN: usize = 240;

/// Transforme un nom reçu en nom sûr pour cet ordinateur. Refuse tout ce qui
/// pourrait désigner un autre dossier.
pub fn safe_name(raw: &str, rules: Rules) -> Result<String> {
    if raw.is_empty() || raw == "." || raw == ".." || raw.contains(['/', '\0']) {
        return Err(Error::BadPath(raw.chars().take(80).collect()));
    }
    // macOS peut décomposer les accents (e + ´) : on les recompose, sinon
    // Windows verrait deux noms différents.
    let mut name: String = raw.nfc().collect();

    // Les mêmes caractères sont interdits dans les Téléchargements d'Android.
    if rules != Rules::Mac {
        name = name
            .chars()
            .map(|c| match c {
                '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*' => '_',
                c if c.is_ascii_control() => '_',
                c => c,
            })
            .collect();
    }
    if rules == Rules::Windows {
        let kept = name.trim_end_matches([' ', '.']).len();
        if kept < name.len() {
            name.truncate(kept);
            name.push('_');
        }
        if is_reserved(&name) {
            name.insert(0, '_');
        }
    }
    Ok(shorten(name, rules))
}

fn is_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    ["COM", "LPT"].iter().any(|p| {
        stem.strip_prefix(p).is_some_and(|n| {
            let mut c = n.chars();
            matches!(c.next(), Some('0'..='9' | '¹' | '²' | '³')) && c.next().is_none()
        })
    })
}

fn length(s: &str, rules: Rules) -> usize {
    match rules {
        Rules::Windows => s.encode_utf16().count(),
        Rules::Mac | Rules::Android => s.len(),
    }
}

fn shorten(name: String, rules: Rules) -> String {
    if length(&name, rules) <= MAX_LEN {
        return name;
    }
    let (stem, ext) = split_ext(&name);
    let ext = if length(ext, rules) <= 32 { ext } else { "" };
    let room = MAX_LEN - length(ext, rules);
    let mut out = String::new();
    let mut used = 0;
    for c in stem.chars() {
        used += match rules {
            Rules::Windows => c.len_utf16(),
            Rules::Mac | Rules::Android => c.len_utf8(),
        };
        if used > room {
            break;
        }
        out.push(c);
    }
    let out = out.trim_end_matches([' ', '.']);
    format!("{out}{ext}")
}

/// Sépare « archive.tar.gz » en (« archive », « .tar.gz »).
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        None | Some(0) => (name, ""),
        Some(i) => {
            let i = if name[..i].to_lowercase().ends_with(".tar") && i > 4 { i - 4 } else { i };
            name.split_at(i)
        }
    }
}

/// n = 0 : le nom tel quel ; sinon « nom (n).ext ».
pub fn numbered(name: &str, n: u32, is_dir: bool) -> String {
    if n == 0 {
        return name.to_owned();
    }
    let (stem, ext) = if is_dir { (name, "") } else { split_ext(name) };
    format!("{stem} ({n}){ext}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(s: &str) -> String {
        safe_name(s, Rules::Windows).unwrap()
    }

    #[test]
    fn refuse_les_chemins_qui_sortent() {
        for bad in ["", ".", "..", "../x", "/etc/passwd", "a/b", "a\0b"] {
            for rules in [Rules::Mac, Rules::Windows, Rules::Android] {
                assert!(safe_name(bad, rules).is_err(), "{bad:?}");
            }
        }
        // Un antislash est légal sur Mac ; sous Windows il ne doit rien séparer.
        assert_eq!(win("..\\..\\evil.exe"), ".._.._evil.exe");
        assert_eq!(win("C:\\x"), "C__x");
        assert_eq!(win("fichier.txt:flux"), "fichier.txt_flux");
    }

    #[test]
    fn noms_interdits_sous_windows() {
        assert_eq!(win("CON"), "_CON");
        assert_eq!(win("nul.txt"), "_nul.txt");
        assert_eq!(win("Com1.tar.gz"), "_Com1.tar.gz");
        assert_eq!(win("LPT¹"), "_LPT¹");
        assert_eq!(win("CONSOLE.txt"), "CONSOLE.txt");
        assert_eq!(win("COM10"), "COM10");
        assert_eq!(win("Quoi ? <oui>*.txt"), "Quoi _ _oui__.txt");
        assert_eq!(win("fin. . "), "fin_");
        assert_eq!(win("..."), "_");
        assert_eq!(safe_name("a:b?", Rules::Mac).unwrap(), "a:b?");
        assert_eq!(safe_name("a:b?\u{7f}", Rules::Android).unwrap(), "a_b__");
        assert_eq!(safe_name("CON", Rules::Android).unwrap(), "CON");
    }

    #[test]
    fn accents_recomposes() {
        assert_eq!(win("e\u{301}te\u{301}.txt"), "été.txt");
        assert_eq!(safe_name("e\u{301}", Rules::Mac).unwrap(), "é");
    }

    #[test]
    fn noms_trop_longs() {
        for rules in [Rules::Mac, Rules::Windows, Rules::Android] {
            let n = safe_name(&format!("{}.jpeg", "é🎈".repeat(200)), rules).unwrap();
            assert!(length(&n, rules) <= MAX_LEN && n.ends_with(".jpeg"));
        }
    }

    #[test]
    fn numerotation() {
        assert_eq!(numbered("photo.jpg", 0, false), "photo.jpg");
        assert_eq!(numbered("photo.jpg", 2, false), "photo (2).jpg");
        assert_eq!(numbered("a.tar.gz", 1, false), "a (1).tar.gz");
        assert_eq!(numbered(".env", 1, false), ".env (1)");
        assert_eq!(numbered("Projet v1.2", 1, true), "Projet v1.2 (1)");
    }
}
