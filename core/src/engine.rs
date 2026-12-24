//! Le chef d'orchestre : écoute, présence, liaison et transferts.

mod phone;
mod web;

pub use web::{Assets, WEB_PORT};

use crate::devices::{Book, Device, Link};
use crate::discovery::{Change, Discovery, Found, clean_name};
use crate::error::{Error, Result, spoken};
use crate::identity::{Fingerprint, Identity, fingerprint};
use crate::inbox::{self, Inbox, Incoming, KEEP};
use crate::lang::Lang;
use crate::outbox::{self, Parcel, Source, Start};
use crate::pairing::{CODE_LIFE, Channel, CodeSlot, Handshake};
use crate::runway::{Hold, Runway};
use crate::tls;
use crate::wire::{self, CHUNK, Kind, MAX_FRAME, MAX_HELLO, MAX_TEXT, Offer, Reply, Request, encode, encode_json};
use serde::Serialize;
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::{HashMap, HashSet};
use std::future::pending;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use tokio::io::{AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::sync::{Semaphore, mpsc, watch};
use tokio::task::{AbortHandle, JoinSet, spawn_blocking};
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};
use tokio_rustls::{TlsAcceptor, TlsConnector, TlsStream};

pub const DEFAULT_PORT: u16 = 47820;

const CONNECT: Duration = Duration::from_secs(4);
const HANDSHAKE: Duration = Duration::from_secs(10);
/// Temps laissé à l'autre côté pour lire notre dernier message.
const LINGER: Duration = Duration::from_secs(2);
const TICK: Duration = Duration::from_millis(100);
/// Trames gardées en mémoire entre le disque et le réseau (2 Mo au plus).
const PIPELINE: usize = 8;

pub struct Config {
    pub data_dir: PathBuf,
    pub downloads: PathBuf,
    pub name: String,
    pub bind: Ipv4Addr,
    pub port: u16,
    pub discovery: bool,
    /// Silence au bout duquel la connexion est considérée comme coupée.
    pub stall: Duration,
    /// La page pour téléphone. Absente, SkyDrop ne relie que des ordinateurs.
    pub web: Option<Web>,
}

pub struct Web {
    /// Port souhaité, ou 0 pour n'importe lequel.
    pub port: u16,
    pub assets: Assets,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Send,
    Receive,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Queued,
    Preparing,
    /// Prêt, en attente que quelqu'un le prenne sur le téléphone.
    Offered,
    Active,
    /// Coupé, en attendant de reprendre là où il en était.
    Waiting,
    Verifying,
    Done,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub struct Transfer {
    pub id: u64,
    pub direction: Direction,
    pub phase: Phase,
    pub label: String,
    pub items: u32,
    pub done: u64,
    pub total: u64,
    /// Octets par seconde.
    pub speed: f64,
    #[serde(serialize_with = "spoken")]
    pub error: Option<Error>,
    /// Vrai si quelqu'un a annulé, plutôt qu'une panne.
    pub cancelled: bool,
    /// L'appareil de l'autre côté.
    pub device: String,
    pub peer: String,
    /// En attente parce qu'un transfert avec cet appareil n'est pas fini.
    pub behind: Option<String>,
    pub skipped: u32,
    #[serde(skip)]
    pub paths: Vec<PathBuf>,
}

impl Transfer {
    /// Le nom du fichier, ou leur nombre dans la langue de cet ordinateur.
    pub fn title(&self) -> String {
        if self.items > 1 { Lang::current().items(self.items as usize) } else { self.label.clone() }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub phone: bool,
    pub online: bool,
    /// L'autre ordinateur a oublié cette liaison.
    pub refused: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Nearby {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub name: String,
    pub addresses: Vec<String>,
    /// Adresses à ouvrir sur un téléphone.
    pub web: Vec<String>,
    pub devices: Vec<DeviceView>,
    /// L'appareil à qui on envoie.
    pub selected: Option<String>,
    /// Il faut retirer un appareil avant d'en ajouter un.
    pub full: bool,
    /// L'appareil avec qui un transfert occupe la piste.
    pub busy: Option<String>,
    /// L'écran pour relier un appareil est demandé.
    pub pairing: bool,
    pub nearby: Vec<Nearby>,
    pub code: Option<String>,
}

/// Un texte reçu. Son contenu n'est jamais affiché : ce peut être un mot de passe.
#[derive(Clone, Debug, Serialize)]
pub struct Note {
    pub id: u64,
    /// Nom de l'appareil qui l'a envoyé.
    pub peer: String,
}

#[derive(Clone, Debug)]
pub enum Event {
    State,
    Transfer(Transfer),
    Note(Note),
}

pub type Events = mpsc::UnboundedReceiver<Event>;

type Conn = TlsStream<TcpStream>;
type Reader = ReadHalf<Conn>;
type Writer = WriteHalf<Conn>;

#[derive(Default)]
struct State {
    book: Book,
    links: HashMap<String, Presence>,
    phones: HashMap<String, phone::Phone>,
    /// Le colis proposé à un téléphone, et l'envoi qu'il est en train de faire.
    shelf: Option<phone::Shelf>,
    upload: Option<phone::Upload>,
    pairing: bool,
    found: HashMap<String, Found>,
    code: CodeSlot,
    code_timer: Option<AbortHandle>,
    /// Transferts non terminés, avec leur appareil et de quoi les annuler.
    cancels: HashMap<u64, (String, watch::Sender<bool>)>,
    route: Option<SocketAddr>,
    /// Réceptions en cours, avec de quoi remplacer une connexion morte.
    receiving: HashMap<String, watch::Sender<bool>>,
    /// Réceptions coupées qui attendent de reprendre.
    parked: HashMap<String, Parked>,
    /// Réceptions finies : vrai si tout est arrivé, faux si on a annulé ici.
    /// Répond à un expéditeur qui n'a pas eu le temps de l'apprendre.
    settled: HashMap<String, bool>,
    /// Envois annulés dont l'autre côté garde peut-être encore le début.
    abandoned: HashSet<(String, String)>,
    note: Option<Text>,
}

/// Un texte reçu, et l'appareil dont il vient.
struct Text {
    id: u64,
    device: String,
    text: String,
}

/// Ce qu'on sait d'un appareil relié pendant que l'app tourne.
#[derive(Default)]
struct Presence {
    /// Change si l'appareil est retiré puis relié : l'ancienne boucle s'arrête.
    token: u64,
    online: bool,
    refused: bool,
}

struct Parked {
    token: u64,
    transfer: Transfer,
    cancel: watch::Receiver<bool>,
    incoming: Option<Incoming>,
    /// La place reste réservée à la reprise.
    hold: Hold,
}

struct Job {
    device: Device,
    transfer: Transfer,
    sources: Vec<Source>,
    cancel: watch::Receiver<bool>,
}

struct Inner {
    cfg: Config,
    port: u16,
    identity: Identity,
    inbox: Inbox,
    state: Mutex<State>,
    events: mpsc::UnboundedSender<Event>,
    jobs: mpsc::UnboundedSender<Job>,
    next_id: AtomicU64,
    runway: Runway,
    /// Change dès que la liste des appareils change.
    epoch: watch::Sender<u64>,
    /// Une adresse vient d'apparaître : inutile d'attendre pour réessayer.
    wake: watch::Sender<u64>,
    /// L'app se réveille : ses connexions sont peut-être mortes sans le savoir.
    revive: watch::Sender<u64>,
    /// Change dès qu'un téléphone a quelque chose de nouveau à afficher.
    pulse: watch::Sender<u64>,
    web_port: OnceLock<Option<u16>>,
    discovery: Mutex<Option<Discovery>>,
    handle: Handle,
}

#[derive(Clone)]
pub struct Engine(Arc<Inner>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn listen(bind: Ipv4Addr, port: u16) -> std::io::Result<TcpListener> {
    let s = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    // Sous Windows cette option laisserait un autre programme voler le port.
    #[cfg(unix)]
    s.set_reuse_address(true)?;
    s.set_nonblocking(true)?;
    s.bind(&SocketAddr::from((bind, port)).into())?;
    s.listen(64)?;
    TcpListener::from_std(s.into())
}

pub fn parse_address(text: &str) -> Result<SocketAddr> {
    let t = text.trim();
    t.parse()
        .or_else(|_| t.parse::<IpAddr>().map(|ip| SocketAddr::new(ip, DEFAULT_PORT)))
        .map_err(|_| Error::BadAddress)
}

impl Engine {
    /// Démarre tout. À appeler depuis tokio.
    pub async fn start(cfg: Config) -> std::io::Result<(Engine, Events)> {
        std::fs::create_dir_all(&cfg.data_dir)?;
        let identity = Identity::load_or_create(&cfg.data_dir)?;
        let listener = listen(cfg.bind, cfg.port).or_else(|_| listen(cfg.bind, 0))?;
        let port = listener.local_addr()?.port();
        let acceptor = TlsAcceptor::from(tls::server(&identity).map_err(std::io::Error::other)?);
        let inbox = Inbox::new(cfg.downloads.clone(), &cfg.data_dir);
        let (events, events_rx) = mpsc::unbounded_channel();
        let (jobs, jobs_rx) = mpsc::unbounded_channel();
        let state = State { book: Book::load(&cfg.data_dir), ..State::default() };
        let bell = events.clone();
        // Part de l'heure : après un redémarrage, une page restée ouverte ne doit
        // pas croire qu'elle est déjà à jour.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let pulse = watch::Sender::new(now.map_or(0, |d| d.as_millis() as u64));
        let beat = pulse.clone();
        let runway = Runway::new(move || {
            let _ = bell.send(Event::State);
            beat.send_modify(|n| *n += 1);
        });
        let engine = Engine(Arc::new(Inner {
            port,
            identity,
            inbox,
            state: Mutex::new(state),
            events,
            jobs,
            next_id: AtomicU64::new(1),
            epoch: watch::Sender::new(0),
            wake: watch::Sender::new(0),
            revive: watch::Sender::new(0),
            runway,
            pulse,
            web_port: OnceLock::new(),
            discovery: Mutex::new(None),
            handle: Handle::current(),
            cfg,
        }));
        let e = engine.clone();
        spawn_blocking(move || e.0.inbox.clean(true)).await.map_err(std::io::Error::other)?;
        tokio::spawn(engine.clone().accept_loop(listener, acceptor));
        let known = lock(&engine.0.state).book.devices.clone();
        known.iter().for_each(|d| engine.follow(d));
        let web_port = engine.start_web();
        let _ = engine.0.web_port.set(web_port);
        tokio::spawn(engine.clone().send_loop(jobs_rx));
        tokio::spawn(engine.clone().clean_loop());
        engine.start_discovery();
        Ok((engine, events_rx))
    }

    async fn clean_loop(self) {
        loop {
            sleep(Duration::from_secs(3600)).await;
            let e = self.clone();
            let _ = spawn_blocking(move || e.0.inbox.clean(false)).await;
        }
    }

    fn start_discovery(&self) {
        if !self.0.cfg.discovery {
            return;
        }
        let e = self.clone();
        // Sans mDNS, l'adresse IP saisie à la main reste utilisable.
        *lock(&self.0.discovery) =
            Discovery::start(self.0.identity.id(), &self.0.cfg.name, self.0.port, move |change| {
                {
                    let mut s = lock(&e.0.state);
                    match change {
                        // Borne la mémoire si le réseau est rempli d'annonces.
                        Change::Seen(f) if s.found.len() < 64 || s.found.contains_key(&f.id) => {
                            s.found.insert(f.id.clone(), f);
                        }
                        Change::Seen(_) => {}
                        Change::Gone(id) => {
                            s.found.remove(&id);
                        }
                    }
                }
                e.0.wake.send_modify(|n| *n += 1);
                e.changed();
            })
            .ok();
    }

    /// À appeler quand le système nous rend la main après une longue pause :
    /// renoue tout de suite, sans attendre que les silences soient trop longs.
    pub fn revive(&self) {
        self.0.revive.send_modify(|n| *n += 1);
        self.0.wake.send_modify(|n| *n += 1);
    }

    pub fn stop(&self) {
        if let Some(d) = lock(&self.0.discovery).take() {
            d.stop();
        }
    }

    /// Port de la page pour téléphone, si elle est ouverte.
    pub fn web_port(&self) -> Option<u16> {
        self.0.web_port.get().copied().flatten()
    }

    pub fn port(&self) -> u16 {
        self.0.port
    }

    fn changed(&self) {
        let _ = self.0.events.send(Event::State);
        self.0.pulse.send_modify(|n| *n += 1);
    }

    fn emit(&self, t: &Transfer) {
        let _ = self.0.events.send(Event::Transfer(t.clone()));
        let mine = lock(&self.0.state).phones.get_mut(&t.device).map(|p| p.last = Some(t.clone()));
        if mine.is_some() {
            self.0.pulse.send_modify(|n| *n += 1);
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let ips: Vec<_> = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            // Sur un téléphone, l'adresse du réseau mobile ne sert à personne ici.
            .filter(|i| !["rmnet", "v4-rmnet", "ccmni", "pdp", "clat", "tun", "ppp"].iter().any(|p| i.name.starts_with(p)))
            .filter_map(|i| match i.ip() {
                IpAddr::V4(ip) if ip.is_private() => Some(ip.to_string()),
                _ => None,
            })
            .collect();
        let port = |p| if p == DEFAULT_PORT { String::new() } else { format!(":{p}") };
        let addresses = ips.iter().map(|ip| format!("{ip}{}", port(self.0.port))).collect();
        let s = lock(&self.0.state);
        let web = self.web_port().map_or(vec![], |p| ips.iter().map(|ip| format!("{ip}:{p}")).collect());
        // Un ordinateur déjà relié n'est proposé que s'il a oublié la liaison.
        let known = |id: &String| s.book.get(id).is_some() && !s.links.get(id).is_some_and(|l| l.refused);
        let mut nearby: Vec<_> = s
            .found
            .values()
            .filter(|f| !known(&f.id))
            .map(|f| Nearby { id: f.id.clone(), name: f.name.clone() })
            .collect();
        nearby.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        let view = |d: &Device| {
            let link = s.links.get(&d.id);
            DeviceView {
                id: d.id.clone(),
                name: d.name.clone(),
                phone: d.is_phone(),
                online: link.is_some_and(|l| l.online),
                refused: link.is_some_and(|l| l.refused),
            }
        };
        Snapshot {
            name: self.0.cfg.name.clone(),
            addresses,
            web,
            devices: s.book.devices.iter().map(view).collect(),
            selected: s.book.selected.clone(),
            full: s.book.is_full(),
            busy: self.0.runway.holder().map(|h| h.device),
            pairing: s.pairing,
            nearby,
            code: s.code.visible().map(str::to_owned),
        }
    }

    // ---- Liste ----------------------------------------------------------

    fn device(&self, id: &str) -> Result<Device> {
        lock(&self.0.state).book.get(id).cloned().ok_or(Error::NotPaired)
    }

    fn selected(&self) -> Result<Device> {
        let s = lock(&self.0.state);
        s.book.selected.as_ref().and_then(|id| s.book.get(id)).cloned().ok_or(Error::NotPaired)
    }

    /// Enregistre la liste modifiée. Si le disque refuse, rien ne change.
    fn edit(&self, s: &mut State, change: impl FnOnce(&mut Book) -> Result<()>) -> Result<()> {
        let mut book = s.book.clone();
        change(&mut book)?;
        if book != s.book {
            book.save(&self.0.cfg.data_dir)?;
            s.book = book;
        }
        Ok(())
    }

    /// Choisit à qui envoyer. Impossible tant qu'un transfert est en cours : ce
    /// qui part, ou attend de partir, va toujours vers le nom affiché.
    pub fn select(&self, id: &str) -> Result<()> {
        {
            let mut s = lock(&self.0.state);
            if s.book.selected.as_deref() == Some(id) {
                return Ok(());
            }
            self.check_idle(&s)?;
            self.edit(&mut s, |b| {
                b.selected = Some(b.get(id).ok_or(Error::NotPaired)?.id.clone());
                Ok(())
            })?;
        }
        self.changed();
        Ok(())
    }

    fn check_idle(&self, s: &State) -> Result<()> {
        match self.0.runway.holder() {
            Some(h) => Err(Error::Busy(h.name)),
            None if s.cancels.is_empty() => Ok(()),
            None => {
                let to = s.book.selected.as_ref().and_then(|id| s.book.get(id));
                Err(Error::Busy(to.map_or_else(|| "un appareil".into(), |d| d.name.clone())))
            }
        }
    }

    /// Commence à suivre la présence d'un appareil qui vient d'entrer dans la liste.
    fn follow(&self, d: &Device) {
        static TOKENS: AtomicU64 = AtomicU64::new(1);
        let token = TOKENS.fetch_add(1, Relaxed);
        let mut s = lock(&self.0.state);
        s.links.insert(d.id.clone(), Presence { token, ..Presence::default() });
        if d.is_phone() {
            s.phones.insert(d.id.clone(), phone::Phone::default());
        } else {
            drop(s);
            self.0.handle.spawn(self.clone().presence_loop(d.id.clone(), token));
        }
    }

    // ---- Connexion ------------------------------------------------------

    async fn dial(&self, addr: SocketAddr, expected: Option<Fingerprint>) -> Result<Conn> {
        let cfg = tls::client(&self.0.identity, expected).map_err(|_| Error::Protocol)?;
        let tcp = timeout(CONNECT, TcpStream::connect(addr))
            .await
            .map_err(|_| Error::Offline)?
            .map_err(|_| Error::Offline)?;
        let _ = tcp.set_nodelay(true);
        let conn = timeout(HANDSHAKE, TlsConnector::from(cfg).connect(tls::server_name(), tcp))
            .await
            .map_err(|_| Error::Offline)?
            .map_err(|_| Error::Offline)?;
        Ok(conn.into())
    }

    /// Essaie toutes les adresses en même temps et garde la première qui répond
    /// avec la bonne identité.
    async fn dial_any(
        &self,
        addrs: impl IntoIterator<Item = SocketAddr>,
        expected: Option<Fingerprint>,
    ) -> Result<(Conn, SocketAddr)> {
        let mut race = JoinSet::new();
        for addr in addrs.into_iter().collect::<HashSet<_>>() {
            let e = self.clone();
            race.spawn(async move { e.dial(addr, expected).await.map(|c| (c, addr)) });
        }
        while let Some(r) = race.join_next().await {
            if let Ok(Ok(won)) = r {
                return Ok(won);
            }
        }
        Err(Error::Offline)
    }

    async fn dial_peer(&self, id: &str) -> Result<(Conn, SocketAddr)> {
        let (addrs, fp) = {
            let s = lock(&self.0.state);
            let d = s.book.get(id).ok_or(Error::NotPaired)?;
            let Link::Computer { fingerprint, last_addr, manual } = &d.link else { return Err(Error::Protocol) };
            let mut addrs: Vec<_> = last_addr.iter().chain(manual).copied().collect();
            addrs.extend(s.found.get(id).into_iter().flat_map(|f| f.addrs.iter().copied()));
            if let Some(route) = s.route {
                addrs = vec![route];
            }
            (addrs, *fingerprint)
        };
        self.dial_any(addrs, Some(fp)).await
    }

    /// Pour les tests : impose le chemin réseau vers l'autre ordinateur.
    #[doc(hidden)]
    pub fn force_route(&self, addr: Option<SocketAddr>) {
        lock(&self.0.state).route = addr;
    }

    async fn accept_loop(self, listener: TcpListener, acceptor: TlsAcceptor) {
        let slots = Arc::new(Semaphore::new(32));
        loop {
            let Ok((tcp, from)) = listener.accept().await else {
                sleep(Duration::from_millis(200)).await;
                continue;
            };
            let Ok(slot) = slots.clone().try_acquire_owned() else { continue };
            let (e, acceptor) = (self.clone(), acceptor.clone());
            tokio::spawn(async move {
                let _slot = slot;
                let _ = tcp.set_nodelay(true);
                if let Ok(Ok(conn)) = timeout(HANDSHAKE, acceptor.accept(tcp)).await {
                    e.serve(conn.into(), from.ip()).await;
                }
            });
        }
    }

    fn is_peer(&self, fp: &Fingerprint) -> bool {
        lock(&self.0.state).book.by_fingerprint(fp).is_some()
    }

    async fn serve(&self, conn: Conn, from: IpAddr) {
        let Some(channel) = channel(&conn, &self.0.identity, false) else { return };
        let (mut r, mut w) = tokio::io::split(conn);
        let request = match timeout(HANDSHAKE, wire::expect::<_, Request>(&mut r, MAX_HELLO)).await {
            Ok(Ok(request)) => request,
            // Sans doute une autre version de SkyDrop : autant le dire.
            Ok(Err(e @ Error::Protocol)) => return fault(&mut r, &mut w, &e).await,
            _ => return,
        };
        let theirs = channel.client;
        let known = lock(&self.0.state).book.by_fingerprint(&theirs).cloned();
        let result = match (request, known) {
            (Request::Pair { name, port, message }, _) => {
                let addr = SocketAddr::new(from, port);
                let job = self.serve_pair(&mut r, &mut w, channel, clean_name(&name), addr, message);
                timeout(HANDSHAKE, job).await.unwrap_or(Err(Error::Disconnected))
            }
            // Au-delà de cette ligne, uniquement les ordinateurs reliés.
            (_, None) => Err(Error::NotPaired),
            (Request::Presence { name, port }, Some(d)) => {
                let addr = SocketAddr::new(from, port);
                self.serve_presence(&mut r, &mut w, theirs, &d.id, clean_name(&name), addr).await
            }
            (Request::Send(offer), Some(d)) => self.receive(&mut r, &mut w, &d, offer).await,
            (Request::Abandon { key }, Some(d)) => {
                self.serve_abandon(&slot(&d, &key)).await;
                wire::send(&mut w, &Reply::Done).await
            }
            (Request::Text { bytes }, Some(d)) => {
                let job = self.serve_text(&mut r, &mut w, &d, bytes as usize);
                timeout(HANDSHAKE, job).await.unwrap_or(Err(Error::Disconnected))
            }
        };
        if let Err(e) = result {
            fault(&mut r, &mut w, &e).await;
        }
        let _ = timeout(LINGER, w.shutdown()).await;
    }

    // ---- Présence -------------------------------------------------------

    /// Garde une petite connexion ouverte vers l'autre ordinateur : c'est elle
    /// qui allume le point vert, et sa coupure se voit tout de suite.
    async fn presence_loop(self, id: String, token: u64) {
        let mut epoch = self.0.epoch.subscribe();
        let mut wake = self.0.wake.subscribe();
        let mut revive = self.0.revive.subscribe();
        let mut pause = Duration::from_secs(2);
        loop {
            epoch.borrow_and_update();
            wake.borrow_and_update();
            revive.borrow_and_update();
            if lock(&self.0.state).links.get(&id).is_none_or(|l| l.token != token) {
                return;
            }
            let outcome = tokio::select! {
                r = self.hold_presence(&id) => r,
                // On rappelle aussitôt, sans se dire hors ligne pour autant.
                _ = revive.changed() => continue,
                // La liste a changé : on continue si cet appareil y est toujours.
                _ = self.dropped(&id, token) => return,
            };
            let was_online = lock(&self.0.state).links.get(&id).is_some_and(|l| l.online);
            self.set_online(&id, false, outcome == Err(Error::NotPaired));
            pause = if was_online { Duration::from_secs(1) } else { (pause * 2).min(Duration::from_secs(20)) };
            tokio::select! {
                _ = sleep(pause) => {}
                _ = wake.changed() => sleep(Duration::from_millis(200)).await,
                _ = epoch.changed() => pause = Duration::from_secs(2),
            }
        }
    }

    /// Attend que cet appareil soit retiré de la liste.
    async fn dropped(&self, id: &str, token: u64) {
        let mut epoch = self.0.epoch.subscribe();
        while lock(&self.0.state).links.get(id).is_some_and(|l| l.token == token) {
            if epoch.changed().await.is_err() {
                return;
            }
        }
    }

    fn set_online(&self, id: &str, online: bool, refused: bool) {
        let mut s = lock(&self.0.state);
        let Some(l) = s.links.get_mut(id) else { return };
        if (l.online, l.refused) != (online, refused) {
            (l.online, l.refused) = (online, refused);
            drop(s);
            self.changed();
        }
    }

    fn is_online(&self, id: &str) -> bool {
        lock(&self.0.state).links.get(id).is_some_and(|l| l.online)
    }

    async fn hold_presence(&self, id: &str) -> Result<()> {
        let (conn, addr) = self.dial_peer(id).await?;
        let (mut r, mut w) = tokio::io::split(conn);
        let hello = Request::Presence { name: self.0.cfg.name.clone(), port: self.0.port };
        wire::send(&mut w, &hello).await?;
        let Reply::Welcome { name } =
            timeout(HANDSHAKE, wire::expect(&mut r, MAX_HELLO)).await.map_err(|_| Error::Offline)??
        else {
            return Err(Error::Protocol);
        };
        self.remember(id, clean_name(&name), addr);
        self.set_online(id, true, false);
        let beat = self.0.cfg.stall * 2 / 3;
        let listen = async {
            loop {
                match timeout(self.0.cfg.stall * 2, wire::read(&mut r, MAX_HELLO)).await {
                    Ok(Ok((Kind::Beat, _))) => {}
                    Ok(Ok((Kind::Fault, b))) => return Err(wire::remote_fault(&b)),
                    _ => return Err(Error::Disconnected),
                }
            }
        };
        let talk = async {
            loop {
                sleep(beat).await;
                wire::write(&mut w, &encode(Kind::Beat, &[])).await?;
            }
        };
        tokio::select! { r = listen => r, r = talk => r }
    }

    async fn serve_presence(
        &self,
        r: &mut Reader,
        w: &mut Writer,
        theirs: Fingerprint,
        id: &str,
        name: String,
        addr: SocketAddr,
    ) -> Result<()> {
        // L'autre nous a trouvés : on connaît donc aussi son adresse.
        self.remember(id, name, addr);
        self.0.wake.send_modify(|n| *n += 1);
        wire::send(w, &Reply::Welcome { name: self.0.cfg.name.clone() }).await?;
        let mut epoch = self.0.epoch.subscribe();
        let echo = async {
            loop {
                match timeout(self.0.cfg.stall * 2, wire::read(r, MAX_HELLO)).await {
                    Ok(Ok((Kind::Beat, _))) => wire::write(w, &encode(Kind::Beat, &[])).await?,
                    _ => return Err(Error::Disconnected),
                }
            }
        };
        let forgotten = async {
            while self.is_peer(&theirs) {
                if epoch.changed().await.is_err() {
                    break;
                }
            }
        };
        tokio::select! { r = echo => return r, _ = forgotten => {} }
        Err(Error::NotPaired)
    }

    /// Met à jour le nom et l'adresse d'un ordinateur relié s'ils ont changé.
    fn remember(&self, id: &str, name: String, addr: SocketAddr) {
        let mut s = lock(&self.0.state);
        let renamed = s.book.get(id).is_some_and(|d| d.name != name);
        // Sans disque, on retrouvera l'adresse autrement la prochaine fois.
        let _ = self.edit(&mut s, |b| {
            if let Some(d) = b.get_mut(id) {
                d.name = name;
                if let Link::Computer { last_addr, .. } = &mut d.link {
                    *last_addr = Some(addr);
                }
            }
            Ok(())
        });
        drop(s);
        if renamed {
            self.changed();
        }
    }

    pub fn set_address(&self, id: &str, text: &str) -> Result<()> {
        let addr = parse_address(text)?;
        self.edit(&mut lock(&self.0.state), |b| match &mut b.get_mut(id).ok_or(Error::NotPaired)?.link {
            Link::Computer { manual, .. } => {
                *manual = Some(addr);
                Ok(())
            }
            Link::Phone { .. } => Err(Error::BadAddress),
        })?;
        self.0.wake.send_modify(|n| *n += 1);
        Ok(())
    }

    // ---- Liaison --------------------------------------------------------

    /// Affiche ou retire le code. Il n'existe que si l'écran de liaison est
    /// visible, et il est renouvelé tant que personne ne se trompe trois fois.
    pub fn show_code(&self, visible: bool) {
        let mut s = lock(&self.0.state);
        if let Some(t) = s.code_timer.take() {
            t.abort();
        }
        s.code.clear();
        s.pairing = visible && !s.book.is_full();
        if s.pairing {
            s.code.renew();
            let e = self.clone();
            let timer = self.0.handle.spawn(async move {
                loop {
                    sleep(CODE_LIFE).await;
                    let mut s = lock(&e.0.state);
                    if s.code.burned() {
                        return;
                    }
                    s.code.renew();
                    drop(s);
                    e.changed();
                }
            });
            s.code_timer = Some(timer.abort_handle());
        }
        drop(s);
        self.changed();
    }

    async fn serve_pair(
        &self,
        r: &mut Reader,
        w: &mut Writer,
        channel: Channel,
        name: String,
        addr: SocketAddr,
        message: Vec<u8>,
    ) -> Result<()> {
        let code = {
            let mut s = lock(&self.0.state);
            if s.book.is_full() && s.book.by_fingerprint(&channel.client).is_none() {
                return Err(Error::ListFull);
            }
            s.code.take_try()?
        };
        self.changed();
        let theirs = channel.client;
        let hand = Handshake::start(&code, channel, false);
        wire::send(w, &Reply::PairMessage(hand.message.clone())).await?;
        let confirm = hand.finish(&message)?;
        // On ne répond rien de vérifiable avant d'avoir contrôlé leur preuve.
        let (kind, tag) = wire::read(r, MAX_HELLO).await?;
        if kind != Kind::Data {
            return Err(Error::Protocol);
        }
        confirm.verify(true, &tag)?;
        self.link(Device::computer(name, theirs, Some(addr), None))?;
        wire::send(w, &Reply::PairConfirm { tag: confirm.tag(false), name: self.0.cfg.name.clone() }).await
    }

    /// Ajoute l'appareil à la liste, et le choisit : on vient de le relier pour
    /// s'en servir. Sauf pendant un transfert, qui garde sa destination.
    fn link(&self, device: Device) -> Result<()> {
        {
            let mut s = lock(&self.0.state);
            let idle = self.check_idle(&s).is_ok();
            self.edit(&mut s, |b| {
                b.add(device.clone())?;
                if idle || b.selected.is_none() {
                    b.selected = Some(device.id.clone());
                }
                Ok(())
            })?;
            s.pairing = false;
            s.code.clear();
            if let Some(t) = s.code_timer.take() {
                t.abort();
            }
        }
        self.follow(&device);
        self.0.epoch.send_modify(|n| *n += 1);
        self.changed();
        Ok(())
    }

    /// `target` : identifiant d'un ordinateur trouvé, ou adresse IP.
    pub async fn pair(&self, target: &str, code: &str) -> Result<()> {
        let code: String = code.chars().filter(char::is_ascii_digit).collect();
        if code.len() != 6 {
            return Err(Error::BadCode);
        }
        let found = lock(&self.0.state).found.get(target).map(|f| f.addrs.clone());
        let (addrs, manual) = match found {
            Some(a) => (a, None),
            None => parse_address(target).map(|a| (vec![a], Some(a)))?,
        };
        let (conn, addr) = self.dial_any(addrs, None).await?;
        let channel = channel(&conn, &self.0.identity, true).ok_or(Error::Protocol)?;
        let theirs = channel.server;
        let (mut r, mut w) = tokio::io::split(conn);
        let exchange = async {
            let hand = Handshake::start(&code, channel, true);
            let hello = Request::Pair {
                name: self.0.cfg.name.clone(),
                port: self.0.port,
                message: hand.message.clone(),
            };
            wire::send(&mut w, &hello).await?;
            let Reply::PairMessage(m) = wire::expect(&mut r, MAX_HELLO).await? else {
                return Err(Error::Protocol);
            };
            let confirm = hand.finish(&m)?;
            wire::write(&mut w, &encode(Kind::Data, &confirm.tag(true))).await?;
            let Reply::PairConfirm { tag, name } = wire::expect(&mut r, MAX_HELLO).await? else {
                return Err(Error::Protocol);
            };
            confirm.verify(false, &tag)?;
            Ok(clean_name(&name))
        };
        let name = timeout(HANDSHAKE, exchange).await.map_err(|_| Error::Offline)??;
        self.link(Device::computer(name, theirs, Some(addr), manual))
    }

    /// Retire un appareil de la liste. Lui ne pourra plus rien envoyer ici.
    pub fn forget(&self, id: &str) -> Result<()> {
        {
            let mut s = lock(&self.0.state);
            self.edit(&mut s, |b| {
                b.remove(id);
                Ok(())
            })?;
            s.links.remove(id);
            s.phones.remove(id);
            if s.note.as_ref().is_some_and(|n| n.device == id) {
                s.note = None;
            }
            // Un seul appareil transfère à la fois, mais des envois peuvent attendre.
            for (_, c) in s.cancels.values().filter(|(device, _)| device == id) {
                let _ = c.send(true);
            }
        }
        self.0.epoch.send_modify(|n| *n += 1);
        self.changed();
        Ok(())
    }

    // ---- Transferts -----------------------------------------------------

    fn new_transfer(&self, device: &Device, direction: Direction, label: String, items: u32) -> (Transfer, watch::Receiver<bool>) {
        let id = self.0.next_id.fetch_add(1, Relaxed);
        let (tx, rx) = watch::channel(false);
        lock(&self.0.state).cancels.insert(id, (device.id.clone(), tx));
        let t = Transfer {
            id,
            direction,
            phase: Phase::Queued,
            label,
            items,
            done: 0,
            total: 0,
            speed: 0.0,
            error: None,
            cancelled: false,
            device: device.id.clone(),
            peer: device.name.clone(),
            behind: None,
            skipped: 0,
            paths: vec![],
        };
        (t, rx)
    }

    fn close(&self, mut t: Transfer, result: Result<Vec<PathBuf>>) {
        t.behind = None;
        match result {
            Ok(paths) => {
                t.phase = Phase::Done;
                t.done = t.total;
                t.paths = paths;
            }
            Err(e) => {
                t.phase = Phase::Failed;
                t.cancelled = matches!(e, Error::Cancelled | Error::PeerCancelled);
                t.error = Some(e);
            }
        }
        lock(&self.0.state).cancels.remove(&t.id);
        self.emit(&t);
        self.changed();
    }

    /// Envoie à l'appareil choisi, ou à `to`, qui devient alors l'appareil choisi.
    pub fn send(&self, to: Option<&str>, paths: Vec<PathBuf>) -> Result<u64> {
        self.send_sources(to, paths.into_iter().map(Source::Path).collect())
    }

    pub fn send_sources(&self, to: Option<&str>, sources: Vec<Source>) -> Result<u64> {
        if sources.is_empty() {
            return Err(Error::Nothing);
        }
        if let Some(id) = to {
            self.select(id)?;
        }
        let device = self.selected()?;
        // Un fichier lâché pendant qu'un autre appareil occupe l'écran pourrait
        // partir au mauvais endroit : on préfère refuser.
        if let Some(h) = self.0.runway.holder().filter(|h| h.device != device.id) {
            return Err(Error::Busy(h.name));
        }
        Ok(self.queue(device, sources))
    }

    fn queue(&self, device: Device, sources: Vec<Source>) -> u64 {
        let (transfer, cancel) =
            self.new_transfer(&device, Direction::Send, outbox::label(&sources), sources.len() as u32);
        let id = transfer.id;
        self.emit(&transfer);
        let _ = self.0.jobs.send(Job { device, transfer, sources, cancel });
        id
    }

    pub fn cancel(&self, id: u64) {
        if let Some((_, c)) = lock(&self.0.state).cancels.get(&id) {
            let _ = c.send(true);
        }
    }

    async fn send_loop(self, mut jobs: mpsc::UnboundedReceiver<Job>) {
        while let Some(mut job) = jobs.recv().await {
            let result = if job.device.is_phone() { self.offer(&mut job).await } else { self.run_send(&mut job).await };
            self.close(job.transfer, result.map(|()| vec![]));
        }
    }

    async fn run_send(&self, job: &mut Job) -> Result<()> {
        let (device, t) = (&job.device, &mut job.transfer);
        t.phase = Phase::Preparing;
        self.emit(t);
        let mut cancel = job.cancel.clone();
        let sources = std::mem::take(&mut job.sources);
        let parcel = tokio::select! {
            r = spawn_blocking(move || outbox::pack(&sources)) => r.map_err(|_| Error::Protocol)??,
            _ = cancelled(&mut cancel) => return Err(Error::Cancelled),
        };
        t.total = parcel.offer.bytes;
        t.skipped = parcel.skipped;
        let parcel = Arc::new(parcel);
        lock(&self.0.state).abandoned.remove(&(device.id.clone(), parcel.offer.key.clone()));
        loop {
            let hold = self.take_runway(device, t, &mut cancel).await?;
            let busy = match self.deliver(device, &parcel, t, &cancel).await {
                Err(Error::Busy(with)) => with,
                r => return r,
            };
            // Là-bas, la piste est prise. On rend la nôtre en attendant, sinon
            // deux appareils qui s'envoient quelque chose en même temps se
            // bloqueraient l'un l'autre. L'attente varie pour qu'ils se décalent.
            drop(hold);
            self.stand_behind(t, busy);
            tokio::select! {
                _ = sleep(jitter()) => {}
                _ = cancelled(&mut cancel) => return Err(Error::Cancelled),
            }
        }
    }

    /// Réserve la piste, en disant derrière qui on attend.
    async fn take_runway(&self, d: &Device, t: &mut Transfer, cancel: &mut watch::Receiver<bool>) -> Result<Hold> {
        if let Some(h) = self.0.runway.try_hold(&d.id, &d.name) {
            return Ok(h);
        }
        if let Some(h) = self.0.runway.holder() {
            self.stand_behind(t, h.name);
        }
        tokio::select! {
            h = self.0.runway.hold(&d.id, &d.name) => Ok(h),
            _ = cancelled(cancel) => Err(Error::Cancelled),
        }
    }

    fn stand_behind(&self, t: &mut Transfer, name: String) {
        if t.behind.as_ref() != Some(&name) {
            (t.phase, t.behind) = (Phase::Queued, Some(name));
            self.emit(t);
        }
    }

    /// Livre le colis à un ordinateur, en reprenant autant de fois qu'il le faut.
    async fn deliver(
        &self,
        device: &Device,
        parcel: &Arc<Parcel>,
        t: &mut Transfer,
        cancel: &watch::Receiver<bool>,
    ) -> Result<()> {
        let mut stop = cancel.clone();
        let mut link = Progress { started: false, ended: false, resumed: false };
        let mut restarted = false;
        let mut lost = Instant::now();
        loop {
            let conn = tokio::select! {
                r = self.dial_peer(&device.id) => r.map(|c| c.0),
                _ = cancelled(&mut stop) => Err(Error::Cancelled),
            };
            let result = match conn {
                Ok(c) => {
                    let (r, w) = tokio::io::split(c);
                    self.send_once(r, w, parcel, t, cancel, &mut link).await
                }
                Err(e) => Err(e),
            };
            match result {
                // Le début gardé là-bas ne valait plus rien : on repart de zéro.
                Err(Error::Corrupt) if link.resumed && !restarted => restarted = true,
                Err(Error::Disconnected | Error::Offline | Error::Busy(_)) if link.started => {
                    if t.phase != Phase::Waiting {
                        (t.phase, t.speed, lost) = (Phase::Waiting, 0.0, Instant::now());
                        self.emit(t);
                    } else if lost.elapsed() > KEEP {
                        return Err(Error::Disconnected);
                    }
                    let pause = if lost.elapsed() < Duration::from_secs(60) { 1 } else { 5 };
                    tokio::select! {
                        _ = sleep(Duration::from_secs(pause).min(self.0.cfg.stall)) => {}
                        _ = cancelled(&mut stop) => {
                            self.abandon(device, &parcel.offer.key);
                            return Err(Error::Cancelled);
                        }
                    }
                }
                Err(Error::Cancelled) if link.started => {
                    self.abandon(device, &parcel.offer.key);
                    return Err(Error::Cancelled);
                }
                r => return r,
            }
        }
    }

    /// Prévient l'autre côté, dès que possible, qu'un envoi ne reprendra pas.
    fn abandon(&self, device: &Device, key: &str) {
        let what = (device.id.clone(), key.to_owned());
        lock(&self.0.state).abandoned.insert(what.clone());
        let e = self.clone();
        let start = Instant::now();
        self.0.handle.spawn(async move {
            while start.elapsed() < KEEP {
                let conn = e.dial_peer(&what.0).await;
                // Le même fichier a pu être renvoyé entre-temps.
                if !lock(&e.0.state).abandoned.contains(&what) || matches!(conn, Err(Error::NotPaired)) {
                    return;
                }
                if let Ok((conn, _)) = conn {
                    let (mut r, mut w) = tokio::io::split(conn);
                    let told = async {
                        wire::send(&mut w, &Request::Abandon { key: what.1.clone() }).await?;
                        wire::expect::<_, Reply>(&mut r, MAX_HELLO).await
                    };
                    if !matches!(timeout(HANDSHAKE, told).await, Err(_) | Ok(Err(Error::Disconnected))) {
                        lock(&e.0.state).abandoned.remove(&what);
                        return;
                    }
                }
                sleep(Duration::from_secs(5).min(e.0.cfg.stall)).await;
            }
        });
    }

    /// Une connexion, du début ou de là où la précédente s'est arrêtée.
    async fn send_once(
        &self,
        mut r: Reader,
        mut w: Writer,
        parcel: &Arc<Parcel>,
        t: &mut Transfer,
        cancel: &watch::Receiver<bool>,
        link: &mut Progress,
    ) -> Result<()> {
        let mut cancel = cancel.clone();
        let stop = cancel.clone();
        let stall = self.0.cfg.stall;
        let offer = Offer { resume: link.started, ..parcel.offer.clone() };
        wire::send(&mut w, &Request::Send(offer)).await?;
        // L'autre côté relit peut-être un long début : il fait signe entre-temps.
        let answer = async {
            loop {
                let frame = timeout(HANDSHAKE.max(stall), wire::read(&mut r, MAX_HELLO)).await;
                match frame.map_err(|_| Error::Disconnected)?? {
                    (Kind::Beat, _) => {}
                    (Kind::Json, body) => return wire::parse::<Reply>(&body),
                    (Kind::Fault, body) => return Err(wire::remote_fault(&body)),
                    _ => return Err(Error::Protocol),
                }
            }
        };
        let answer = tokio::select! {
            a = answer => a?,
            _ = cancelled(&mut cancel) => return Err(Error::Cancelled),
        };
        let start = match answer {
            // Tout était arrivé, seule la confirmation s'était perdue.
            Reply::Done => return Ok(()),
            Reply::Ready { known: false, .. } if link.ended => return Err(Error::DisconnectedAtEnd),
            Reply::Ready { entries, offset, .. } => Start { entries, offset },
            _ => return Err(Error::Protocol),
        };
        t.done = parcel.bytes_before(start).min(t.total);
        t.behind = None;
        *link = Progress { started: true, ended: false, resumed: t.done > 0 };
        t.phase = Phase::Active;
        self.emit(t);

        // Le disque et le hachage travaillent sur leur propre fil d'exécution.
        let (tx, mut rx) = mpsc::channel::<Result<Vec<u8>>>(PIPELINE);
        let source = parcel.clone();
        spawn_blocking(move || {
            if let Err(e) = source.stream(start, |f| tx.blocking_send(Ok(f)).is_ok()) {
                let _ = tx.blocking_send(Err(e));
            }
        });
        let ended = AtomicBool::new(false);
        let writer = async {
            loop {
                let next = timeout(stall / 5, rx.recv()).await;
                let failure = match &next {
                    _ if *stop.borrow() => Some(Error::Cancelled),
                    Ok(Some(Err(e))) => Some(e.clone()),
                    _ => None,
                };
                if let Some(e) = failure {
                    let _ = wire::write(&mut w, &encode_json(Kind::Fault, &e)).await;
                    return e;
                }
                let frame = match next {
                    Ok(Some(Ok(f))) => f,
                    Ok(_) => break,
                    // Disque lent à répondre : on signale qu'on est toujours là.
                    Err(_) => encode(Kind::Beat, &[]),
                };
                if let Err(e) = wire::write(&mut w, &frame).await {
                    return e;
                }
            }
            ended.store(true, Relaxed);
            pending().await
        };
        let mut meter = Meter::new(t.done);
        let reader = async {
            loop {
                let (kind, body) =
                    timeout(stall, wire::read(&mut r, MAX_HELLO)).await.map_err(|_| Error::Disconnected)??;
                match kind {
                    Kind::Progress => {
                        let n = body.try_into().map(u64::from_be_bytes).map_err(|_| Error::Protocol)?;
                        t.done = n.min(t.total);
                        t.speed = meter.update(t.done);
                        t.phase = if ended.load(Relaxed) && t.done == t.total { Phase::Verifying } else { Phase::Active };
                        self.emit(t);
                    }
                    Kind::Beat => {}
                    Kind::Fault => return Err(wire::remote_fault(&body)),
                    Kind::Json if matches!(wire::parse(&body)?, Reply::Done) => return Ok(()),
                    _ => return Err(Error::Protocol),
                }
            }
        };
        tokio::pin!(reader, writer);
        let result = tokio::select! {
            r = &mut reader => r,
            e = &mut writer => {
                // L'autre côté a peut-être expliqué pourquoi il a raccroché.
                match timeout(LINGER, &mut reader).await {
                    Ok(Err(why)) if e == Error::Disconnected => Err(why),
                    _ => Err(e),
                }
            }
            // Une fois tout envoyé, il est trop tard pour annuler.
            _ = async { cancelled(&mut cancel).await; if ended.load(Relaxed) { pending::<()>().await } } => {
                let _ = timeout(LINGER, &mut writer).await;
                Err(Error::Cancelled)
            }
        };
        link.ended = ended.load(Relaxed);
        result
    }

    /// Réserve cet envoi. Si une ancienne connexion le reçoit encore sans savoir
    /// qu'elle est morte, elle cède la place.
    async fn claim(&self, slot: &str) -> Result<watch::Receiver<bool>> {
        let start = Instant::now();
        loop {
            {
                let mut s = lock(&self.0.state);
                match s.receiving.get(slot) {
                    Some(old) => {
                        let _ = old.send(true);
                    }
                    None => {
                        let (tx, rx) = watch::channel(false);
                        s.receiving.insert(slot.to_owned(), tx);
                        return Ok(rx);
                    }
                }
            }
            if start.elapsed() > HANDSHAKE {
                return Err(Error::Disconnected);
            }
            sleep(Duration::from_millis(20)).await;
        }
    }

    async fn serve_abandon(&self, slot: &str) {
        if self.claim(slot).await.is_err() {
            return;
        }
        let parked = lock(&self.0.state).parked.remove(slot);
        if let Some(p) = parked {
            self.give_up(p, Error::PeerCancelled).await;
        }
        let (e, dir) = (self.clone(), slot.to_owned());
        let _ = spawn_blocking(move || e.0.inbox.discard(&dir)).await;
        lock(&self.0.state).receiving.remove(slot);
    }

    async fn receive(&self, r: &mut Reader, w: &mut Writer, from: &Device, offer: Offer) -> Result<()> {
        let slot = slot(from, &offer.key);
        let mut kicked = self.claim(&slot).await?;
        let result = self.receive_claimed(r, w, from, offer, &slot, &mut kicked).await;
        lock(&self.0.state).receiving.remove(&slot);
        result
    }

    /// Réserve la piste pour une réception. Un appareil n'envoie qu'une chose à
    /// la fois : s'il propose autre chose, ce qu'il avait laissé en plan ne
    /// reprendra pas, et n'a plus à garder la place.
    async fn clear_runway(&self, from: &Device) -> Result<Hold> {
        if let Some(h) = self.0.runway.try_hold(&from.id, &from.name) {
            return Ok(h);
        }
        let stale = {
            let mut s = lock(&self.0.state);
            let slot = s.parked.iter().find(|(_, p)| p.transfer.device == from.id).map(|(k, _)| k.clone());
            slot.and_then(|k| s.parked.remove(&k))
        };
        if let Some(p) = stale {
            self.give_up(p, Error::Interrupted).await;
        }
        self.0.runway.try_hold(&from.id, &from.name).ok_or_else(|| {
            Error::Busy(self.0.runway.holder().map_or_else(|| from.name.clone(), |h| h.name))
        })
    }

    /// Termine une réception qui attendait de reprendre.
    async fn give_up(&self, p: Parked, why: Error) {
        let Parked { transfer, incoming, hold, .. } = p;
        let keep = why == Error::Interrupted;
        let _ = spawn_blocking(move || match incoming {
            Some(i) if keep => i.keep(),
            other => drop(other),
        })
        .await;
        drop(hold);
        self.close(transfer, Err(why));
    }

    async fn receive_claimed(
        &self,
        r: &mut Reader,
        w: &mut Writer,
        from: &Device,
        offer: Offer,
        slot: &str,
        kicked: &mut watch::Receiver<bool>,
    ) -> Result<()> {
        let (settled, parked) = {
            let mut s = lock(&self.0.state);
            (s.settled.remove(slot).filter(|_| offer.resume), s.parked.remove(slot))
        };
        match settled {
            Some(true) => {
                lock(&self.0.state).settled.insert(slot.to_owned(), true);
                return wire::send(w, &Reply::Done).await;
            }
            Some(false) => return Err(Error::Cancelled),
            None => {}
        }
        let known = parked.is_some();
        let (mut t, mut cancel, held, hold) = match parked {
            Some(p) => (p.transfer, p.cancel, p.incoming, p.hold),
            None => {
                let hold = self.clear_runway(from).await?;
                let (t, c) = self.new_transfer(from, Direction::Receive, clean_name(&offer.label), offer.items);
                (t, c, None, hold)
            }
        };
        t.total = offer.bytes;
        t.phase = Phase::Active;
        self.emit(&t);

        let (result, rest) = match self.open_parcel(w, offer, held, known).await {
            Ok(i) => {
                t.done = i.received();
                self.emit(&t);
                self.run_receive(r, w, i, &mut t, &mut cancel, kicked).await
            }
            Err(e) => (Err(e), None),
        };
        match (&result, rest) {
            (Err(Error::Disconnected), rest) => {
                t.done = rest.as_ref().map_or(0, Incoming::received);
                self.park(slot, t, cancel, rest, hold);
                return Ok(());
            }
            // L'autre côté va tout renvoyer : même transfert, depuis le début.
            (Err(Error::Corrupt), Some(i)) if i.resumed() => {
                let _ = spawn_blocking(move || drop(i)).await;
                t.done = 0;
                self.park(slot, t, cancel, None, hold);
                return Err(Error::Corrupt);
            }
            (_, rest) => {
                // Attend que tout soit effacé avant de l'annoncer.
                let _ = spawn_blocking(move || drop(rest)).await;
            }
        }
        match &result {
            Ok(_) => self.settle(slot, true),
            Err(Error::Cancelled) => self.settle(slot, false),
            Err(_) => {}
        }
        let reply = result.as_ref().map(|_| ()).map_err(Error::clone);
        // Tout est rangé avant de répondre : l'autre côté peut enchaîner aussitôt.
        drop(hold);
        self.close(t, result);
        reply?;
        // Le fichier est arrivé : que « Terminé » se perde en route n'y change rien.
        let _ = wire::send(w, &Reply::Done).await;
        Ok(())
    }

    fn settle(&self, slot: &str, arrived: bool) {
        let mut s = lock(&self.0.state);
        if s.settled.len() > 500 {
            s.settled.clear();
        }
        s.settled.insert(slot.to_owned(), arrived);
    }

    /// Prépare le dossier d'attente et dit à l'autre côté d'où reprendre.
    async fn open_parcel(
        &self,
        w: &mut Writer,
        offer: Offer,
        held: Option<Incoming>,
        known: bool,
    ) -> Result<Incoming> {
        let mut incoming = match held {
            Some(i) => i,
            None => {
                let e = self.clone();
                let mut open = spawn_blocking(move || e.0.inbox.begin(offer));
                let mut beat = interval(self.0.cfg.stall / 5);
                loop {
                    tokio::select! {
                        r = &mut open => break r.map_err(|_| Error::Protocol)??,
                        _ = beat.tick() => {
                            let _ = wire::write(w, &encode(Kind::Beat, &[])).await;
                        }
                    }
                }
            }
        };
        let (entries, offset) = incoming.resume();
        let known = known || entries > 0 || offset > 0;
        // Un échec se verra en lecture, avec de quoi reprendre plus tard.
        let _ = wire::send(w, &Reply::Ready { known, entries, offset }).await;
        Ok(incoming)
    }

    /// Met de côté une réception coupée, prête à reprendre.
    fn park(
        &self,
        slot: &str,
        mut t: Transfer,
        cancel: watch::Receiver<bool>,
        incoming: Option<Incoming>,
        hold: Hold,
    ) {
        t.phase = Phase::Waiting;
        t.speed = 0.0;
        self.emit(&t);
        let token = self.0.next_id.fetch_add(1, Relaxed);
        let from = t.device.clone();
        let parked = Parked { token, transfer: t, cancel: cancel.clone(), incoming, hold };
        lock(&self.0.state).parked.insert(slot.to_owned(), parked);
        tokio::spawn(self.clone().watch_parked(slot.to_owned(), from, token, cancel));
    }

    async fn watch_parked(self, slot: String, from: String, token: u64, mut cancel: watch::Receiver<bool>) {
        let grace = self.0.cfg.stall * 2;
        // L'autre ordinateur est revenu mais ne reprend pas : SkyDrop y a sans
        // doute été relancé. On cesse d'attendre, en gardant le début reçu.
        let ignored = async {
            let mut since = None;
            loop {
                sleep(grace / 8).await;
                match (self.is_online(&from), since) {
                    (false, _) => since = None,
                    (true, None) => since = Some(Instant::now()),
                    (true, Some(at)) if at.elapsed() > grace => return,
                    _ => {}
                }
            }
        };
        let why = tokio::select! {
            _ = cancelled(&mut cancel) => Error::Cancelled,
            _ = sleep(KEEP) => Error::Disconnected,
            _ = ignored => Error::Interrupted,
        };
        let parked = {
            let mut s = lock(&self.0.state);
            // Repris entre-temps : ce n'est plus notre affaire.
            if s.parked.get(&slot).is_none_or(|p| p.token != token) {
                return;
            }
            s.parked.remove(&slot)
        };
        let Some(parked) = parked else { return };
        if why == Error::Cancelled {
            self.settle(&slot, false);
        }
        self.give_up(parked, why).await;
    }

    /// En cas d'échec, rend aussi ce qui a été reçu.
    async fn run_receive(
        &self,
        r: &mut Reader,
        w: &mut Writer,
        mut incoming: Incoming,
        t: &mut Transfer,
        cancel: &mut watch::Receiver<bool>,
        kicked: &mut watch::Receiver<bool>,
    ) -> (Result<Vec<PathBuf>>, Option<Incoming>) {
        let written = Arc::new(AtomicU64::new(t.done));
        let sealing = Arc::new(AtomicBool::new(false));
        let (tx, mut rx) = mpsc::channel::<Result<wire::Frame>>(PIPELINE);
        let (count, seal) = (written.clone(), sealing.clone());
        let mut disk = spawn_blocking(move || {
            let mut fill = || {
                loop {
                    let (kind, body) = rx.blocking_recv().unwrap_or(Err(Error::Cancelled))?;
                    match kind {
                        Kind::Entry => incoming.entry(wire::parse(&body)?)?,
                        Kind::Data => {
                            incoming.data(&body)?;
                            count.fetch_add(body.len() as u64, Relaxed);
                        }
                        Kind::FileEnd => incoming.file_end(&body)?,
                        Kind::End => return Ok(()),
                        Kind::Beat => {}
                        Kind::Fault => return Err(wire::remote_fault(&body)),
                        _ => return Err(Error::Protocol),
                    }
                }
            };
            match fill() {
                Ok(()) => {
                    seal.store(true, Relaxed);
                    (incoming.finish(), None)
                }
                Err(e) => (Err(e), Some(incoming)),
            }
        });

        let stall = self.0.cfg.stall;
        let mut network = Box::pin(async {
            loop {
                let frame = timeout(stall, wire::read(r, MAX_FRAME)).await.unwrap_or(Err(Error::Disconnected));
                let last = !matches!(&frame, Ok((k, _)) if *k != Kind::End);
                if tx.send(frame).await.is_err() || last {
                    break;
                }
            }
            pending::<()>().await
        });
        let mut ticker = interval(TICK);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut meter = Meter::new(t.done);
        let mut last_word = Instant::now();
        let mut said = t.done;
        let why = loop {
            tokio::select! {
                done = &mut disk => return done.unwrap_or((Err(Error::Protocol), None)),
                _ = &mut network => {}
                _ = cancelled(cancel) => break Error::Cancelled,
                _ = cancelled(kicked) => break Error::Disconnected,
                _ = ticker.tick() => {
                    let n = written.load(Relaxed);
                    let sealing = sealing.load(Relaxed);
                    let phase = if sealing { Phase::Verifying } else { Phase::Active };
                    if n != said || phase != t.phase {
                        (said, t.phase, t.done, t.speed) = (n, phase, n, meter.update(n));
                        self.emit(t);
                    } else if last_word.elapsed() < stall / 5 {
                        continue;
                    }
                    last_word = Instant::now();
                    // Un échec ici se verra aussi en lecture, qui sait l'expliquer.
                    let _ = timeout(LINGER, wire::write(w, &encode(Kind::Progress, &n.to_be_bytes()))).await;
                }
            }
        };
        // Arrêté ici : on ferme le robinet et on attend la fin des écritures.
        drop(network);
        drop(tx);
        match disk.await {
            Ok((Err(_), rest)) => (Err(why), rest),
            Ok(done) => done,
            Err(_) => (Err(Error::Protocol), None),
        }
    }

    // ---- Texte ------------------------------------------------------------

    /// Envoie un texte. Il ne touche jamais le disque.
    pub async fn send_text(&self, text: &str) -> Result<()> {
        if text.trim().is_empty() {
            return Err(Error::NoText);
        }
        if text.len() > MAX_TEXT {
            return Err(Error::TextTooLong);
        }
        let device = self.selected()?;
        self.check_text(&device)?;
        if device.is_phone() {
            return self.text_to_phone(&device, text);
        }
        let (conn, _) = self.dial_peer(&device.id).await?;
        let (mut r, mut w) = tokio::io::split(conn);
        let exchange = async {
            wire::send(&mut w, &Request::Text { bytes: text.len() as u32 }).await?;
            for part in text.as_bytes().chunks(CHUNK) {
                wire::write(&mut w, &encode(Kind::Data, part)).await?;
            }
            match wire::expect(&mut r, MAX_HELLO).await? {
                Reply::Done => Ok(()),
                _ => Err(Error::Protocol),
            }
        };
        timeout(HANDSHAKE, exchange).await.map_err(|_| Error::Offline)?
    }

    /// Un texte peut accompagner un transfert, mais seulement avec le même appareil.
    fn check_text(&self, with: &Device) -> Result<()> {
        match self.0.runway.holder().filter(|h| h.device != with.id) {
            Some(h) => Err(Error::Busy(h.name)),
            None => Ok(()),
        }
    }

    async fn serve_text(&self, r: &mut Reader, w: &mut Writer, from: &Device, bytes: usize) -> Result<()> {
        self.check_text(from)?;
        if bytes > MAX_TEXT {
            return Err(Error::TextTooLong);
        }
        let mut text = Vec::with_capacity(bytes);
        while text.len() < bytes {
            match wire::read(r, MAX_FRAME).await? {
                (Kind::Data, part) if !part.is_empty() && text.len() + part.len() <= bytes => text.extend(part),
                _ => return Err(Error::Protocol),
            }
        }
        let text = String::from_utf8(text).map_err(|_| Error::Protocol)?;
        self.keep_note(from, text);
        wire::send(w, &Reply::Done).await
    }

    fn keep_note(&self, from: &Device, text: String) {
        let id = self.0.next_id.fetch_add(1, Relaxed);
        lock(&self.0.state).note = Some(Text { id, device: from.id.clone(), text });
        let _ = self.0.events.send(Event::Note(Note { id, peer: from.name.clone() }));
    }

    /// Le dernier texte reçu, tant qu'il n'a été ni copié ni jeté.
    pub fn note(&self) -> Option<Note> {
        {
            let s = lock(&self.0.state);
            let n = s.note.as_ref()?;
            Some(Note { id: n.id, peer: s.book.get(&n.device)?.name.clone() })
        }
    }

    pub fn note_text(&self, id: u64) -> Option<String> {
        lock(&self.0.state).note.as_ref().filter(|n| n.id == id).map(|n| n.text.clone())
    }

    pub fn drop_note(&self, id: u64) {
        let mut s = lock(&self.0.state);
        if s.note.as_ref().is_some_and(|n| n.id == id) {
            s.note = None;
        }
    }
}

/// Le début d'un envoi n'appartient qu'à l'appareil qui l'a commencé.
fn slot(from: &Device, key: &str) -> String {
    inbox::slot(&format!("{} {key}", from.id))
}

/// Entre 0,3 et 1 s.
fn jitter() -> Duration {
    let mut b = [0; 2];
    let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b);
    Duration::from_millis(300 + u64::from(u16::from_be_bytes(b)) % 700)
}

/// Où en est un envoi d'une connexion à l'autre.
struct Progress {
    /// Le transfert a commencé : une coupure n'est plus un échec.
    started: bool,
    /// Tout avait été envoyé quand la connexion est tombée.
    ended: bool,
    resumed: bool,
}

/// Explique l'erreur à l'autre côté puis vide la connexion, sans quoi le
/// système pourrait jeter le message avant qu'il soit lu.
async fn fault(r: &mut Reader, w: &mut Writer, e: &Error) {
    let bye = async {
        if wire::write(w, &encode_json(Kind::Fault, e)).await.is_ok() {
            while wire::read(r, MAX_FRAME).await.is_ok() {}
        }
    };
    let _ = timeout(LINGER, bye).await;
}

async fn cancelled(rx: &mut watch::Receiver<bool>) {
    if rx.wait_for(|c| *c).await.is_err() {
        pending().await
    }
}

/// Empreintes des deux côtés et valeur propre à cette session TLS.
fn channel(conn: &Conn, me: &Identity, is_client: bool) -> Option<Channel> {
    let (theirs, exporter) = {
        let (_, tls) = conn.get_ref();
        let mut out = [0u8; 32];
        match conn {
            TlsStream::Client(c) => c.get_ref().1.export_keying_material(&mut out, b"EXPORTER-skydrop", None),
            TlsStream::Server(s) => s.get_ref().1.export_keying_material(&mut out, b"EXPORTER-skydrop", None),
        }
        .ok()?;
        (fingerprint(tls.peer_certificates()?.first()?), out)
    };
    let mine = me.fingerprint;
    let (client, server) = if is_client { (mine, theirs) } else { (theirs, mine) };
    Some(Channel { client, server, exporter })
}

/// Vitesse lissée, pour un affichage stable.
struct Meter {
    at: Instant,
    bytes: u64,
    speed: f64,
}

impl Meter {
    fn new(bytes: u64) -> Self {
        Meter { at: Instant::now(), bytes, speed: 0.0 }
    }

    fn update(&mut self, bytes: u64) -> f64 {
        let dt = self.at.elapsed().as_secs_f64();
        if dt >= 0.05 {
            let now = bytes.saturating_sub(self.bytes) as f64 / dt;
            let k = 1.0 - (-dt / 0.8).exp();
            self.speed = if self.speed == 0.0 { now } else { self.speed + (now - self.speed) * k };
            (self.at, self.bytes) = (Instant::now(), bytes);
        }
        self.speed
    }
}
