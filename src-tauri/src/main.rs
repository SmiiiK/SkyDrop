// Pas de console noire derrière l'app sous Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    if let Some(code) = skydrop_app::firewall::asked() {
        std::process::exit(code);
    }
    skydrop_app::run();
}
