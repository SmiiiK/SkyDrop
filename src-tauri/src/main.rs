// Pas de console noire derrière l'app sous Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod notify;
mod tray;

use skydrop_core::{
    Config, DEFAULT_PORT, Direction, Engine, Event, Events, Lang, Note, Phase, Snapshot, Transfer, WEB_PORT, Web,
};
use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, RunEvent, State, WebviewWindow, WindowEvent};

/// Argument ajouté au démarrage automatique : l'app se lance sans fenêtre.
const HIDDEN: &str = "--hidden";

struct App {
    engine: Engine,
    downloads: PathBuf,
    /// Transferts non terminés, dans leur dernier état.
    live: Mutex<BTreeMap<u64, Transfer>>,
    /// Où sont les fichiers reçus depuis le lancement, pour les montrer au clic.
    received: Mutex<HashMap<u64, Vec<PathBuf>>>,
    /// Ce qui vient d'être lâché sur la fenêtre, le temps que la page l'accepte.
    dropped: Mutex<Vec<PathBuf>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- Commandes appelées par l'interface -------------------------------------

/// La langue du système, que la page ne devine pas toujours bien.
#[tauri::command]
fn language() -> &'static str {
    Lang::current().code()
}

#[tauri::command]
fn snapshot(app: State<App>) -> Snapshot {
    app.engine.snapshot()
}

#[tauri::command]
fn transfers(app: State<App>) -> Vec<Transfer> {
    lock(&app.live).values().cloned().collect()
}

#[tauri::command]
async fn pair(app: State<'_, App>, target: String, code: String) -> Result<(), String> {
    app.engine.pair(&target, &code).await.map_err(|e| e.to_string())
}

/// Ouvre ou ferme l'écran pour relier un appareil. Le code n'existe que là.
#[tauri::command]
fn pairing(app: State<App>, open: bool) {
    app.engine.show_code(open);
}

#[tauri::command]
fn select(app: State<App>, id: String) -> Result<(), String> {
    app.engine.select(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn forget(app: State<App>, id: String) -> Result<(), String> {
    app.engine.forget(&id).map_err(|e| e.to_string())?;
    if app.engine.snapshot().devices.is_empty() {
        app.engine.show_code(true);
    }
    Ok(())
}

/// La page dit seulement que le dépôt est accepté, jamais quels fichiers.
#[tauri::command]
fn send_dropped(app: State<App>) -> Result<(), String> {
    let paths = std::mem::take(&mut *lock(&app.dropped));
    app.engine.send(None, paths).map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_address(app: State<App>, id: String, address: String) -> Result<(), String> {
    app.engine.set_address(&id, &address).map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel(app: State<App>, id: u64) {
    app.engine.cancel(id);
}

#[tauri::command]
async fn reveal(app: AppHandle, id: u64) {
    show_received(&app, id);
}

// ---- Texte ---------------------------------------------------------------------

#[tauri::command]
fn note(app: State<App>) -> Option<Note> {
    app.engine.note()
}

/// Lu ici, au moment du clic : la page ne voit jamais le presse-papiers.
#[tauri::command]
async fn send_clipboard(app: State<'_, App>) -> Result<(), String> {
    let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
    // Windows marque les fins de ligne autrement.
    app.engine.send_text(&text.replace("\r\n", "\n")).await.map_err(|e| e.to_string())
}

/// Demande aux historiques du presse-papiers, et à celui que Windows
/// synchronise, d'ignorer ce texte : c'est peut-être un mot de passe.
fn confidential(set: arboard::Set<'_>) -> arboard::Set<'_> {
    #[cfg(target_os = "macos")]
    return arboard::SetExtApple::exclude_from_history(set);
    #[cfg(windows)]
    return arboard::SetExtWindows::exclude_from_monitoring(set);
}

#[tauri::command]
fn copy_note(app: State<App>, id: u64) -> Result<(), String> {
    let Some(text) = app.engine.note_text(id) else { return Ok(()) };
    #[cfg(windows)]
    let text = text.replace('\n', "\r\n");
    arboard::Clipboard::new()
        .and_then(|mut c| confidential(c.set()).text(text))
        .map_err(|_| Lang::current().pick("Impossible de copier. Réessaie.", "Couldn't copy. Try again.").to_string())?;
    app.engine.drop_note(id);
    Ok(())
}

#[tauri::command]
fn drop_note(app: State<App>, id: u64) {
    app.engine.drop_note(id);
}

/// Ouvre Téléchargements avec les fichiers reçus sélectionnés.
fn show_received(app: &AppHandle, id: u64) {
    let state = app.state::<App>();
    let mut paths = lock(&state.received).get(&id).cloned().unwrap_or_default();
    paths.retain(|p| p.exists());
    // Déplacé ou supprimé depuis : on ouvre au moins le dossier.
    let _ = if paths.is_empty() {
        tauri_plugin_opener::open_path(&state.downloads, None::<&str>)
    } else {
        tauri_plugin_opener::reveal_items_in_dir(&paths)
    };
}

// ---- Fenêtre -----------------------------------------------------------------

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

fn is_visible(app: &AppHandle) -> bool {
    window(app).is_some_and(|w| w.is_visible().unwrap_or(false))
}

fn set_visible(app: &AppHandle, visible: bool) {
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
            for t in lock(&app.state::<App>().live).values() {
                let _ = app.emit("transfer", t);
            }
        }
    } else {
        let _ = w.hide();
        app.state::<App>().engine.show_code(false);
    }
}

// ---- Événements du moteur ----------------------------------------------------

/// Sur son propre fil : sous Windows, empêcher la veille est lié au fil appelant.
fn forward(app: AppHandle, mut events: Events) {
    let mut awake = None;
    while let Some(event) = events.blocking_recv() {
        let state = app.state::<App>();
        match event {
            Event::State => {
                let _ = app.emit("state", state.engine.snapshot());
            }
            Event::Note(n) => {
                let _ = app.emit("note", &n);
                // Le contenu n'est pas montré : c'est peut-être un mot de passe.
                if !window(&app).is_some_and(|w| w.is_focused().unwrap_or(false)) {
                    let (title, body) = Lang::current().pick(
                        (format!("Texte reçu de {}", n.peer), "Clique pour le copier."),
                        (format!("Text from {}", n.peer), "Click to copy it."),
                    );
                    notify::show(&app, n.id, &title, body);
                }
            }
            Event::Transfer(t) => {
                let over = matches!(t.phase, Phase::Done | Phase::Failed);
                let known = {
                    let mut live = lock(&state.live);
                    let known = live.contains_key(&t.id);
                    if over {
                        live.remove(&t.id);
                    } else {
                        live.insert(t.id, t.clone());
                    }
                    // En attente de reprise, l'ordinateur a le droit de s'endormir.
                    if live.values().all(|t| matches!(t.phase, Phase::Waiting | Phase::Offered)) {
                        awake = None;
                    } else if awake.is_none() {
                        awake = keepawake::Builder::default()
                            .idle(true)
                            .reason(Lang::current().pick("Transfert de fichiers", "File transfer"))
                            .app_name("SkyDrop")
                            .create()
                            .ok();
                    }
                    known
                };
                if t.phase == Phase::Done && t.direction == Direction::Receive {
                    lock(&state.received).insert(t.id, t.paths.clone());
                }
                // Fenêtre cachée : inutile de réveiller l'interface dix fois par seconde.
                if over || !known || is_visible(&app) {
                    let _ = app.emit("transfer", &t);
                }
                if over {
                    announce(&app, &t);
                }
            }
        }
    }
}

fn announce(app: &AppHandle, t: &Transfer) {
    let watching = window(app).is_some_and(|w| w.is_focused().unwrap_or(false));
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
fn notification_clicked(app: &AppHandle, id: u64) {
    let received = lock(&app.state::<App>().received).contains_key(&id);
    if received {
        show_received(app, id);
    } else {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || set_visible(&handle, true));
    }
}

// ---- Démarrage ---------------------------------------------------------------

fn computer_name() -> String {
    #[cfg(target_os = "macos")]
    let name = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok());
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").ok();
    name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| Lang::current().pick("Ordinateur", "Computer").into())
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    Lang::of(&sys_locale::get_locale().unwrap_or_default()).set();
    let downloads = app.path().download_dir()?;
    let handle = app.handle().clone();
    let assets = move |name: &str| handle.asset_resolver().get(name.into()).map(|a| (a.bytes, a.mime_type));
    let config = Config {
        data_dir: app.path().app_local_data_dir()?,
        downloads: downloads.clone(),
        name: computer_name(),
        bind: Ipv4Addr::UNSPECIFIED,
        port: DEFAULT_PORT,
        discovery: true,
        stall: Duration::from_secs(15),
        web: Some(Web { port: WEB_PORT, assets: Arc::new(assets) }),
    };
    let (engine, events) = tauri::async_runtime::block_on(Engine::start(config))?;
    app.manage(App {
        engine,
        downloads,
        live: Default::default(),
        received: Default::default(),
        dropped: Default::default(),
    });
    let handle = app.handle().clone();
    std::thread::Builder::new().name("événements".into()).spawn(move || forward(handle, events))?;
    tray::build(app)?;
    notify::init(app.handle());
    set_visible(app.handle(), !std::env::args().any(|a| a == HIDDEN));
    Ok(())
}

fn main() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| set_visible(app, true)))
        .plugin(tauri_plugin_autostart::Builder::new().arg(HIDDEN).app_name("SkyDrop").build());
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_notification::init());
    builder
        .invoke_handler(tauri::generate_handler![
            language, snapshot, transfers, pair, pairing, select, forget, set_address, send_dropped, cancel, reveal, note,
            send_clipboard, copy_note, drop_note
        ])
        .setup(setup)
        .on_window_event(|w, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                set_visible(w.app_handle(), false);
            }
            // Retenu ici et non dans la page : elle ne peut pas choisir un fichier à envoyer.
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                *lock(&w.state::<App>().dropped) = paths.clone();
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("SkyDrop n'a pas pu démarrer")
        .run(|app, event| match event {
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => set_visible(app, true),
            RunEvent::Exit => app.state::<App>().engine.stop(),
            _ => {}
        });
}
