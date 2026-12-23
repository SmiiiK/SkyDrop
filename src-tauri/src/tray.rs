//! Barre des menus (Mac) ou zone près de l'horloge (Windows).

use crate::{App, is_visible, set_visible};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, Wry};
use tauri_plugin_autostart::ManagerExt;

/// L'icône dessinée à la taille exacte de l'écran : agrandie ou réduite par
/// Windows, elle serait floue.
#[cfg(not(target_os = "macos"))]
fn windows_icon(app: &tauri::App) -> &'static [u8] {
    let scale = app.primary_monitor().ok().flatten().map_or(1.0, |m| m.scale_factor());
    match (16.0 * scale).round() as u32 {
        0..=16 => include_bytes!("../icons/tray-win-16.png"),
        17..=20 => include_bytes!("../icons/tray-win-20.png"),
        21..=24 => include_bytes!("../icons/tray-win-24.png"),
        25..=32 => include_bytes!("../icons/tray-win-32.png"),
        33..=40 => include_bytes!("../icons/tray-win-40.png"),
        _ => include_bytes!("../icons/tray-win-48.png"),
    }
}

pub fn build(app: &tauri::App) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let autostart = app.autolaunch().is_enabled().unwrap_or(false);
    let start = CheckMenuItem::with_id(app, "start", "Démarrer avec l'ordinateur", true, autostart, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &item("open", "Ouvrir SkyDrop")?,
            &PredefinedMenuItem::separator(app)?,
            &start,
            // Dans un sous-menu : un clic par erreur ne doit pas rompre la liaison.
            &Submenu::with_items(app, "Relier un autre ordinateur", true, &[&item("forget", "Oublier l'ordinateur actuel")?])?,
            &PredefinedMenuItem::separator(app)?,
            &item("quit", "Quitter SkyDrop")?,
        ],
    )?;
    let tray = TrayIconBuilder::<Wry>::with_id("tray");
    #[cfg(target_os = "macos")]
    let tray = tray.icon_templated(Image::from_bytes(include_bytes!("../icons/tray-mac.png"))?);
    #[cfg(not(target_os = "macos"))]
    let tray = tray.icon(Image::from_bytes(windows_icon(app))?);
    tray
        .tooltip("SkyDrop")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "open" => set_visible(app, true),
            "start" => {
                let auto = app.autolaunch();
                let _ = if auto.is_enabled().unwrap_or(false) { auto.disable() } else { auto.enable() };
                // La coche dit la vérité, même si le système a refusé.
                let _ = start.set_checked(auto.is_enabled().unwrap_or(false));
            }
            "forget" => {
                app.state::<App>().engine.forget();
                set_visible(app, true);
                app.state::<App>().engine.show_code(true);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                let app = tray.app_handle();
                let front = crate::window(app).is_some_and(|w| w.is_focused().unwrap_or(false));
                set_visible(app, !(is_visible(app) && front));
            }
        })
        .build(app)?;
    Ok(())
}
