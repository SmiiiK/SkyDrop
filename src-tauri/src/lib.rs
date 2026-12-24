//! Ce que toutes les versions de l'app ont en commun : les commandes de la page
//! et les événements du moteur. Le reste dépend du système : `desktop` pour Mac
//! et Windows, `android` pour Android. Les deux offrent les mêmes fonctions.

#[cfg(target_os = "android")]
mod android;
#[cfg(not(target_os = "android"))]
mod desktop;
#[cfg(windows)]
pub mod firewall;
#[cfg(not(target_os = "android"))]
mod notify;
#[cfg(not(target_os = "android"))]
mod tray;

#[cfg(target_os = "android")]
use android as system;
#[cfg(not(target_os = "android"))]
use desktop as system;

use skydrop_core::{Config, DEFAULT_PORT, Direction, Engine, Event, Events, Lang, Note, Phase, Snapshot, Transfer, WEB_PORT, Web};
use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

struct App {
    engine: Engine,
    /// Transferts non terminés, dans leur dernier état.
    live: Mutex<BTreeMap<u64, Transfer>>,
    /// Où sont les fichiers reçus depuis le lancement, pour les montrer au clic.
    received: Mutex<HashMap<u64, Vec<PathBuf>>>,
}

/// Ce que chaque système dit de lui au démarrage.
struct About {
    name: Option<String>,
    language: String,
    downloads: PathBuf,
}

/// L'appareil a-t-il le droit de s'endormir ?
#[derive(Clone, Copy, PartialEq)]
enum Work {
    None,
    /// Un transfert attend : une reprise, ou quelqu'un.
    Waiting,
    Active,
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

/// Ouvre Téléchargements, si possible avec les fichiers reçus sélectionnés.
fn show_received(app: &AppHandle, id: u64) {
    let state = app.state::<App>();
    let mut paths = lock(&state.received).get(&id).cloned().unwrap_or_default();
    // Déplacé ou supprimé depuis : on ouvre au moins le dossier.
    paths.retain(|p| p.exists());
    system::reveal(app, &paths);
}

// ---- Texte ---------------------------------------------------------------------

#[tauri::command]
fn note(app: State<App>) -> Option<Note> {
    app.engine.note()
}

/// Lu ici, au moment du clic : la page ne voit jamais le presse-papiers.
#[tauri::command]
async fn send_clipboard(handle: AppHandle, app: State<'_, App>) -> Result<(), String> {
    let text = system::clipboard(&handle).await;
    app.engine.send_text(&text).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn copy_note(handle: AppHandle, app: State<'_, App>, id: u64) -> Result<(), String> {
    let Some(text) = app.engine.note_text(id) else { return Ok(()) };
    if !system::copy(&handle, text).await {
        return Err(Lang::current().pick("Impossible de copier. Réessaie.", "Couldn't copy. Try again.").into());
    }
    app.engine.drop_note(id);
    Ok(())
}

#[tauri::command]
fn drop_note(app: State<App>, id: u64) {
    app.engine.drop_note(id);
}

// ---- Événements du moteur ----------------------------------------------------

/// Remet la page à jour quand elle redevient visible : on ne la réveillait plus.
fn refresh(app: &AppHandle) {
    let state = app.state::<App>();
    let _ = app.emit("state", state.engine.snapshot());
    for t in lock(&state.live).values() {
        let _ = app.emit("transfer", t);
    }
}

/// Sur son propre fil : sous Windows, empêcher la veille est lié au fil appelant.
fn forward(app: AppHandle, mut events: Events) {
    let mut awake = system::Awake::default();
    while let Some(event) = events.blocking_recv() {
        let state = app.state::<App>();
        match event {
            Event::State => {
                let _ = app.emit("state", state.engine.snapshot());
            }
            Event::Note(n) => {
                let _ = app.emit("note", &n);
                system::announce_note(&app, &n);
            }
            Event::Transfer(t) => {
                let over = matches!(t.phase, Phase::Done | Phase::Failed);
                let (known, work) = {
                    let mut live = lock(&state.live);
                    let known = live.contains_key(&t.id);
                    if over {
                        live.remove(&t.id);
                    } else {
                        live.insert(t.id, t.clone());
                    }
                    let quiet = |t: &Transfer| matches!(t.phase, Phase::Waiting | Phase::Offered);
                    let work = match live.values().all(quiet) {
                        _ if live.is_empty() => Work::None,
                        true => Work::Waiting,
                        false => Work::Active,
                    };
                    (known, work)
                };
                awake.set(&app, work);
                if t.phase == Phase::Done && t.direction == Direction::Receive {
                    lock(&state.received).insert(t.id, t.paths.clone());
                }
                // Fenêtre cachée : inutile de réveiller l'interface dix fois par seconde.
                if over || !known || system::is_visible(&app) {
                    let _ = app.emit("transfer", &t);
                }
                if over {
                    system::announce(&app, &t);
                }
            }
        }
    }
}

// ---- Démarrage ---------------------------------------------------------------

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let about = system::about(app)?;
    let lang = Lang::of(&about.language);
    lang.set();
    let handle = app.handle().clone();
    let assets = move |name: &str| handle.asset_resolver().get(name.into()).map(|a| (a.bytes, a.mime_type));
    let config = Config {
        data_dir: app.path().app_local_data_dir()?,
        downloads: about.downloads,
        name: about.name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| lang.pick("Appareil", "Device").into()),
        bind: Ipv4Addr::UNSPECIFIED,
        port: DEFAULT_PORT,
        discovery: true,
        stall: Duration::from_secs(15),
        web: Some(Web { port: WEB_PORT, assets: Arc::new(assets) }),
    };
    let (engine, events) = tauri::async_runtime::block_on(Engine::start(config))?;
    app.manage(App { engine, live: Default::default(), received: Default::default() });
    let handle = app.handle().clone();
    std::thread::Builder::new().name("événements".into()).spawn(move || forward(handle, events))?;
    system::ready(app)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    system::prepare(tauri::Builder::default())
        .setup(setup)
        .build(tauri::generate_context!())
        .expect("SkyDrop n'a pas pu démarrer")
        .run(|app, event| match event {
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => system::set_visible(app, true),
            RunEvent::Exit => app.state::<App>().engine.stop(),
            _ => {}
        });
}
