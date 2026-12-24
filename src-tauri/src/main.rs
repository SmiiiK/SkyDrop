// Pas de console noire derrière l'app sous Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    skydrop_app::run();
}
