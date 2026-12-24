//! Mac et Windows : une fenêtre, une icône près de l'horloge, des notifications.

use crate::{About, App, Work, lock, notify, refresh, show_received, tray};
use skydrop_core::{Direction, Lang, Note, Phase, Transfer};
use std::error::Error;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Builder, DragDropEvent, Manager, State, WebviewWindow, WindowEvent, Wry, generate_handler};

/// Argument ajouté au démarrage automatique : l'app se lance sans fenêtre.
const HIDDEN: &str = "--hidden";

/// Ce qui vient d'être lâché sur la fenêtre, le temps que la page l'accepte.
#[derive(Default)]
struct Dropped(Mutex<Vec<PathBuf>>);

/// La page dit seulement que le dépôt est accepté, jamais quels fichiers.
#[tauri::command]
fn send_dropped(app: State<App>, dropped: State<Dropped>) -> Result<(), String> {
    let paths = std::mem::take(&mut *lock(&dropped.0));
    app.engine.send(None, paths).map(|_| ()).map_err(|e| e.to_string())
}

/// Ouvre Téléchargements par son raccourci, comme un clic à gauche dans
/// l'Explorateur : la barre d'adresse n'affiche pas « C: › Utilisateurs › … ».
#[cfg(windows)]
fn open_downloads(downloads: &std::path::Path, paths: &[PathBuf]) -> windows::core::Result<()> {
    use windows::Win32::System::Com::CoInitialize;
    use windows::Win32::UI::Shell::*;
    use windows::core::HSTRING;
    // SAFETY: chaque liste rendue par Windows est vérifiée, puis libérée une seule fois.
    unsafe {
        let _ = CoInitialize(None);
        let mut files = Vec::new();
        for name in paths.iter().filter_map(|p| p.file_name()) {
            files.push(ILCreateFromPathW(&HSTRING::from(downloads.join(name).as_path())));
        }
        files.retain(|f| !f.is_null());
        if files.is_empty() {
            // Sans rien à sélectionner, l'autre appel montrerait le dossier parent.
            std::process::Command::new("explorer.exe").arg("shell:Downloads").spawn()?;
            return Ok(());
        }
        let folder = SHGetKnownFolderIDList(&FOLDERID_Downloads, 0, None)?;
        let names: Vec<_> = files.iter().map(|f| ILFindLastID(*f).cast_const()).collect();
        let opened = SHOpenFolderAndSelectItems(folder, Some(&names), 0);
        files.push(folder);
        files.into_iter().for_each(|f| ILFree(Some(f)));
        opened
    }
}

pub fn reveal(app: &AppHandle, paths: &[PathBuf]) {
    #[cfg(windows)]
    if app.path().download_dir().is_ok_and(|d| open_downloads(&d, paths).is_ok()) {
        return;
    }
    if !paths.is_empty() {
        let _ = tauri_plugin_opener::reveal_items_in_dir(paths);
    } else if let Ok(downloads) = app.path().download_dir() {
        let _ = tauri_plugin_opener::open_path(downloads, None::<&str>);
    }
}

// ---- Presse-papiers ------------------------------------------------------------

pub async fn clipboard(_: &AppHandle) -> String {
    let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
    // Windows marque les fins de ligne autrement.
    text.replace("\r\n", "\n")
}

/// Demande aux historiques du presse-papiers, et à celui que Windows
/// synchronise, d'ignorer ce texte : c'est peut-être un mot de passe.
fn confidential(set: arboard::Set<'_>) -> arboard::Set<'_> {
    #[cfg(target_os = "macos")]
    return arboard::SetExtApple::exclude_from_history(set);
    #[cfg(windows)]
    return arboard::SetExtWindows::exclude_from_monitoring(set);
}

pub async fn copy(_: &AppHandle, text: String) -> bool {
    #[cfg(windows)]
    let text = text.replace('\n', "\r\n");
    arboard::Clipboard::new().and_then(|mut c| confidential(c.set()).text(text)).is_ok()
}

// ---- Fenêtre -----------------------------------------------------------------

pub fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

pub fn is_visible(app: &AppHandle) -> bool {
    window(app).is_some_and(|w| w.is_visible().unwrap_or(false))
}

fn is_focused(app: &AppHandle) -> bool {
    window(app).is_some_and(|w| w.is_focused().unwrap_or(false))
}

pub fn set_visible(app: &AppHandle, visible: bool) {
    let Some(w) = window(app) else { return };
    // L'icône du Dock n'est là que tant que la fenêtre l'est.
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(if visible {
        tauri::ActivationPolicy::Regular
    } else {
        tauri::ActivationPolicy::Accessory
    });
    if visible {
        let was = is_visible(app);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        if !was {
            let engine = &app.state::<App>().engine;
            engine.show_code(engine.snapshot().devices.is_empty());
            refresh(app);
        }
    } else {
        let _ = w.hide();
        app.state::<App>().engine.show_code(false);
    }
}

// ---- Événements du moteur ----------------------------------------------------

/// Empêche la veille. En attente de reprise, l'ordinateur a le droit de s'endormir.
#[derive(Default)]
pub struct Awake(Option<keepawake::KeepAwake>);

impl Awake {
    pub fn set(&mut self, _: &AppHandle, work: Work) {
        if work != Work::Active {
            self.0 = None;
        } else if self.0.is_none() {
            self.0 = keepawake::Builder::default()
                .idle(true)
                .reason(Lang::current().pick("Transfert de fichiers", "File transfer"))
                .app_name("SkyDrop")
                .create()
                .ok();
        }
    }
}

/// Le contenu n'est pas montré : c'est peut-être un mot de passe.
pub fn announce_note(app: &AppHandle, n: &Note) {
    if !is_focused(app) {
        let (title, body) = Lang::current().pick(
            (format!("Texte reçu de {}", n.peer), "Clique pour le copier."),
            (format!("Text from {}", n.peer), "Click to copy it."),
        );
        notify::show(app, n.id, &title, body);
    }
}

pub fn announce(app: &AppHandle, t: &Transfer) {
    let watching = is_focused(app);
    let (l, peer, what) = (Lang::current(), &t.peer, t.title());
    let (title, body) = match (t.phase, t.direction) {
        (Phase::Done, Direction::Receive) => {
            (l.pick(format!("Reçu de {peer}"), format!("Received from {peer}")),
             format!("{what}\n{}", l.pick("Clique pour l'afficher.", "Click to show it.")))
        }
        // Le reste n'est signalé que si la fenêtre ne le montre pas déjà.
        _ if watching => return,
        (Phase::Done, _) => (l.pick(format!("Bien arrivé sur {peer}"), format!("Delivered to {peer}")), what),
        _ if t.cancelled && t.direction == Direction::Send => return,
        _ => (what, t.error.as_ref().map(ToString::to_string).unwrap_or_default()),
    };
    notify::show(app, t.id, &title, &body);
}

/// Clic sur une notification.
pub fn notification_clicked(app: &AppHandle, id: u64) {
    let received = lock(&app.state::<App>().received).contains_key(&id);
    if received {
        show_received(app, id);
    } else {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || set_visible(&handle, true));
    }
}

// ---- Démarrage ---------------------------------------------------------------

fn computer_name() -> Option<String> {
    #[cfg(target_os = "macos")]
    let name = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok());
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").ok();
    name
}

pub fn about(app: &tauri::App) -> Result<About, Box<dyn Error>> {
    Ok(About {
        name: computer_name(),
        language: sys_locale::get_locale().unwrap_or_default(),
        downloads: app.path().download_dir()?,
    })
}

pub fn ready(app: &mut tauri::App) -> Result<(), Box<dyn Error>> {
    tray::build(app)?;
    notify::init(app.handle());
    set_visible(app.handle(), !std::env::args().any(|a| a == HIDDEN));
    Ok(())
}

pub fn prepare(builder: Builder<Wry>) -> Builder<Wry> {
    use crate::*;
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, _, _| set_visible(app, true)))
        .plugin(tauri_plugin_autostart::Builder::new().arg(HIDDEN).app_name("SkyDrop").build());
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_notification::init());
    builder
        .manage(Dropped::default())
        .invoke_handler(generate_handler![
            language, snapshot, transfers, pair, pairing, select, forget, set_address, cancel, reveal, note,
            send_clipboard, copy_note, drop_note, send_dropped
        ])
        .on_window_event(|w, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                set_visible(w.app_handle(), false);
            }
            // Retenu ici et non dans la page : elle ne peut pas choisir un fichier à envoyer.
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                *lock(&w.state::<Dropped>().0) = paths.clone();
            }
            _ => {}
        })
}
