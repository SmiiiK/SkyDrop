//! Android : tout ce que seul le système sait faire passe par `DevicePlugin.kt`.

use crate::{About, App, Work, lock, refresh};
use serde::Deserialize;
use serde_json::{Value, json};
use skydrop_core::{Direction, Error as Problem, Lent, Note, Phase, Source, Transfer};
use std::error::Error;
use std::fs::File;
use std::os::fd::FromRawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::plugin::{PluginHandle, TauriPlugin};
use tauri::{AppHandle, Builder, Emitter, Manager, State, Wry, generate_handler};

struct Device {
    plugin: PluginHandle<Wry>,
    visible: AtomicBool,
    /// Reçu du menu Partager, en attendant de savoir à qui l'envoyer.
    shared: Mutex<Option<Shared>>,
}

#[derive(Clone)]
enum Shared {
    Files(Vec<Source>),
    Text(String),
}

/// Ce que la page a le droit d'en savoir.
#[derive(Clone, serde::Serialize)]
struct Waiting {
    items: usize,
    /// Nom du fichier, s'il est seul.
    name: Option<String>,
    text: bool,
}

#[derive(Deserialize)]
struct Named {
    uri: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Signal {
    /// De retour à l'écran, après tant de secondes.
    Shown { away: u64 },
    Hidden,
    Shared {
        files: Vec<Named>,
        #[serde(default)]
        text: Option<String>,
    },
}

/// Une réponse vide, quelle que soit sa forme.
type Nothing = Value;

/// Un fichier dont Android ne donne qu'une référence, à rouvrir à chaque lecture.
fn lend(app: &AppHandle, f: Named) -> Source {
    #[derive(Deserialize)]
    struct Opened {
        fd: i32,
    }
    let (app, uri) = (app.clone(), f.uri.clone());
    let open = Arc::new(move || {
        let answer = app.state::<Device>().plugin.run_mobile_plugin::<Opened>("open", json!({ "uri": uri }));
        let fd = answer.map_err(std::io::Error::other)?.fd;
        // SAFETY : Android nous cède ce descripteur, plus personne d'autre ne le tient.
        Ok(unsafe { File::from_raw_fd(fd) })
    });
    Source::Lent(Lent { id: f.uri, name: f.name, open })
}

fn waiting(shared: &Shared) -> Waiting {
    let (items, name) = match shared {
        Shared::Files(f) => (f.len(), if let [Source::Lent(one)] = &f[..] { Some(one.name.clone()) } else { None }),
        Shared::Text(_) => (1, None),
    };
    Waiting { items, name, text: matches!(shared, Shared::Text(_)) }
}

// ---- Commandes de la page -------------------------------------------------------

/// Ouvre le choix des fichiers, puis les envoie à l'appareil choisi.
#[tauri::command]
async fn pick(handle: AppHandle, app: State<'_, App>, device: State<'_, Device>) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Picked {
        files: Vec<Named>,
    }
    let picked: Picked = device.plugin.run_mobile_plugin_async("pick", ()).await.map_err(|e| e.to_string())?;
    if picked.files.is_empty() {
        return Ok(());
    }
    let sources = picked.files.into_iter().map(|f| lend(&handle, f)).collect();
    app.engine.send_sources(None, sources).map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
fn shared(device: State<Device>) -> Option<Waiting> {
    lock(&device.shared).as_ref().map(waiting)
}

#[tauri::command]
async fn send_shared(app: State<'_, App>, device: State<'_, Device>, to: String) -> Result<(), String> {
    let Some(what) = lock(&device.shared).clone() else { return Ok(()) };
    let say = |e: Problem| e.to_string();
    match what {
        Shared::Files(sources) => {
            app.engine.send_sources(Some(&to), sources).map_err(say)?;
        }
        Shared::Text(text) => {
            app.engine.select(&to).map_err(say)?;
            app.engine.send_text(&text).await.map_err(say)?;
        }
    }
    lock(&device.shared).take();
    Ok(())
}

#[tauri::command]
fn drop_shared(device: State<Device>) {
    lock(&device.shared).take();
}

// ---- Ce que lib.rs attend de chaque système ----------------------------------------

pub fn is_visible(app: &AppHandle) -> bool {
    app.state::<Device>().visible.load(Relaxed)
}

pub fn reveal(app: &AppHandle, _: &[PathBuf]) {
    let _ = app.state::<Device>().plugin.run_mobile_plugin::<Nothing>("reveal", ());
}

pub async fn clipboard(app: &AppHandle) -> String {
    #[derive(Deserialize)]
    struct Pasted {
        text: String,
    }
    let device = app.state::<Device>();
    let pasted = device.plugin.run_mobile_plugin_async::<Pasted>("paste", ()).await;
    pasted.map(|p| p.text.replace("\r\n", "\n")).unwrap_or_default()
}

pub async fn copy(app: &AppHandle, text: String) -> bool {
    let device = app.state::<Device>();
    device.plugin.run_mobile_plugin_async::<Nothing>("copy", json!({ "text": text })).await.is_ok()
}

/// Prévient Android quand un transfert commence ou finit, pour qu'il ne nous endorme pas.
#[derive(Default)]
pub struct Awake(Option<Work>);

impl Awake {
    pub fn set(&mut self, app: &AppHandle, work: Work) {
        if self.0.replace(work) == Some(work) {
            return;
        }
        let name = match work {
            Work::None => "none",
            Work::Waiting => "waiting",
            Work::Active => "active",
        };
        let _ = app.state::<Device>().plugin.run_mobile_plugin::<Nothing>("work", json!({ "work": name }));
    }
}

/// L'app est ouverte quand ça arrive : la page suffit à le montrer.
pub fn announce_note(_: &AppHandle, _: &Note) {}

pub fn announce(app: &AppHandle, t: &Transfer) {
    if t.phase == Phase::Done && t.direction == Direction::Receive {
        let _ = app.state::<Device>().plugin.run_mobile_plugin::<Nothing>("scan", json!({ "paths": t.paths }));
    }
}

fn heard(app: &AppHandle, signal: Signal) {
    let device = app.state::<Device>();
    let engine = &app.state::<App>().engine;
    match signal {
        Signal::Hidden => {
            device.visible.store(false, Relaxed);
            engine.show_code(false);
        }
        Signal::Shown { away } => {
            device.visible.store(true, Relaxed);
            engine.show_code(engine.snapshot().devices.is_empty());
            // Gelée tout ce temps, l'app a peut-être perdu ses connexions sans le savoir.
            if away > 10 {
                engine.revive();
            }
            refresh(app);
        }
        Signal::Shared { files, text } => {
            let shared = match text {
                Some(text) => Shared::Text(text),
                None => Shared::Files(files.into_iter().map(|f| lend(app, f)).collect()),
            };
            let news = waiting(&shared);
            *lock(&device.shared) = Some(shared);
            let _ = app.emit("shared", news);
        }
    }
}

pub fn about(app: &tauri::App) -> Result<About, Box<dyn Error>> {
    #[derive(Deserialize)]
    struct Answer {
        name: String,
        language: String,
        downloads: PathBuf,
    }
    let a: Answer = app.state::<Device>().plugin.run_mobile_plugin("about", ())?;
    Ok(About { name: Some(a.name), language: a.language, downloads: a.downloads })
}

pub fn ready(app: &mut tauri::App) -> Result<(), Box<dyn Error>> {
    let engine = &app.state::<App>().engine;
    engine.show_code(engine.snapshot().devices.is_empty());
    let handle = app.handle().clone();
    let events = Channel::<Value>::new(move |body| {
        if let InvokeResponseBody::Json(text) = body
            && let Ok(signal) = serde_json::from_str(&text)
        {
            heard(&handle, signal);
        }
        Ok(())
    });
    app.state::<Device>().plugin.run_mobile_plugin::<Nothing>("start", json!({ "events": events }))?;
    Ok(())
}

fn plugin() -> TauriPlugin<Wry> {
    tauri::plugin::Builder::new("device")
        .setup(|app, api| {
            let plugin = api.register_android_plugin("dev.skydrop.app", "DevicePlugin")?;
            app.manage(Device { plugin, visible: AtomicBool::new(true), shared: Mutex::default() });
            Ok(())
        })
        .build()
}

pub fn prepare(builder: Builder<Wry>) -> Builder<Wry> {
    use crate::*;
    builder.plugin(plugin()).invoke_handler(generate_handler![
        language, snapshot, transfers, pair, pairing, select, forget, set_address, cancel, reveal, note,
        send_clipboard, copy_note, drop_note, pick, shared, send_shared, drop_shared
    ])
}
