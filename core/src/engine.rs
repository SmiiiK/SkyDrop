//! Le chef d'orchestre : écoute, présence, liaison et transferts.

use crate::discovery::{Change, Discovery, Found, clean_name};
use crate::error::{Error, Result};
use crate::identity::{Fingerprint, Identity, Peer, fingerprint};
use crate::inbox::Inbox;
use crate::outbox;
use crate::pairing::{CODE_LIFE, Channel, CodeSlot, Handshake};
use crate::tls;
use crate::wire::{self, Kind, MAX_FRAME, MAX_HELLO, Offer, Reply, Request, encode, encode_json};
use serde::Serialize;
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::{HashMap, HashSet};
use std::future::pending;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::io::{AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::sync::{Notify, Semaphore, mpsc, watch};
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
    Active,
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
    pub error: Option<String>,
    /// Vrai si quelqu'un a annulé, plutôt qu'une panne.
    pub cancelled: bool,
    pub skipped: u32,
    #[serde(skip)]
    pub paths: Vec<PathBuf>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PeerView {
    pub name: String,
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
    pub peer: Option<PeerView>,
    pub nearby: Vec<Nearby>,
    pub code: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Event {
    State,
    Transfer(Transfer),
}

pub type Events = mpsc::UnboundedReceiver<Event>;

type Conn = TlsStream<TcpStream>;
type Reader = ReadHalf<Conn>;
type Writer = WriteHalf<Conn>;

#[derive(Default)]
struct State {
    peer: Option<Peer>,
    online: bool,
    refused: bool,
    found: HashMap<String, Found>,
    code: CodeSlot,
    code_timer: Option<AbortHandle>,
    cancels: HashMap<u64, watch::Sender<bool>>,
    route: Option<SocketAddr>,
}

struct Job {
    transfer: Transfer,
    paths: Vec<PathBuf>,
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
    /// Change dès que l'ordinateur relié change.
    epoch: watch::Sender<u64>,
    /// Une adresse vient d'apparaître : inutile d'attendre pour réessayer.
    wake: Notify,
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
        let state = State { peer: Peer::load(&cfg.data_dir), ..State::default() };
        let engine = Engine(Arc::new(Inner {
            port,
            identity,
            inbox,
            state: Mutex::new(state),
            events,
            jobs,
            next_id: AtomicU64::new(1),
            epoch: watch::Sender::new(0),
            wake: Notify::new(),
            discovery: Mutex::new(None),
            handle: Handle::current(),
            cfg,
        }));
        let e = engine.clone();
        spawn_blocking(move || e.0.inbox.clean()).await.map_err(std::io::Error::other)?;
        tokio::spawn(engine.clone().accept_loop(listener, acceptor));
        tokio::spawn(engine.clone().presence_loop());
        tokio::spawn(engine.clone().send_loop(jobs_rx));
        engine.start_discovery();
        Ok((engine, events_rx))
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
                e.0.wake.notify_one();
                e.changed();
            })
            .ok();
    }

    pub fn stop(&self) {
        if let Some(d) = lock(&self.0.discovery).take() {
            d.stop();
        }
    }

    pub fn port(&self) -> u16 {
        self.0.port
    }

    fn changed(&self) {
        let _ = self.0.events.send(Event::State);
    }

    fn emit(&self, t: &Transfer) {
        let _ = self.0.events.send(Event::Transfer(t.clone()));
    }

    pub fn snapshot(&self) -> Snapshot {
        let addresses = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|i| match i.ip() {
                IpAddr::V4(ip) if ip.is_private() => Some(match self.0.port {
                    DEFAULT_PORT => ip.to_string(),
                    p => format!("{ip}:{p}"),
                }),
                _ => None,
            })
            .collect();
        let s = lock(&self.0.state);
        let mut nearby: Vec<_> =
            s.found.values().map(|f| Nearby { id: f.id.clone(), name: f.name.clone() }).collect();
        nearby.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        Snapshot {
            name: self.0.cfg.name.clone(),
            addresses,
            peer: s.peer.as_ref().map(|p| PeerView {
                name: p.name.clone(),
                online: s.online,
                refused: s.refused,
            }),
            nearby,
            code: s.code.visible().map(str::to_owned),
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

    async fn dial_peer(&self) -> Result<(Conn, SocketAddr)> {
        let (addrs, fp) = {
            let s = lock(&self.0.state);
            let p = s.peer.as_ref().ok_or(Error::NotPaired)?;
            let mut addrs: Vec<_> = p.last_addr.into_iter().chain(p.manual).collect();
            addrs.extend(s.found.get(&p.id()).into_iter().flat_map(|f| f.addrs.iter().copied()));
            if let Some(route) = s.route {
                addrs = vec![route];
            }
            (addrs, p.fingerprint)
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
        lock(&self.0.state).peer.as_ref().is_some_and(|p| p.fingerprint == *fp)
    }

    async fn serve(&self, conn: Conn, from: IpAddr) {
        let Some(channel) = channel(&conn, &self.0.identity, false) else { return };
        let (mut r, mut w) = tokio::io::split(conn);
        let Ok(Ok(request)) = timeout(HANDSHAKE, wire::expect::<_, Request>(&mut r, MAX_HELLO)).await
        else {
            return;
        };
        let theirs = channel.client;
        let result = match request {
            Request::Pair { name, port, message } => {
                let addr = SocketAddr::new(from, port);
                let job = self.serve_pair(&mut r, &mut w, channel, clean_name(&name), addr, message);
                timeout(HANDSHAKE, job).await.unwrap_or(Err(Error::Disconnected))
            }
            // Au-delà de cette ligne, uniquement l'ordinateur relié.
            _ if !self.is_peer(&theirs) => Err(Error::NotPaired),
            Request::Presence { name, port } => {
                self.serve_presence(&mut r, &mut w, theirs, clean_name(&name), SocketAddr::new(from, port)).await
            }
            Request::Send(offer) => self.receive(&mut r, &mut w, offer).await,
        };
        if let Err(e) = result {
            fault(&mut r, &mut w, &e).await;
        }
        let _ = timeout(LINGER, w.shutdown()).await;
    }

    // ---- Présence -------------------------------------------------------

    /// Garde une petite connexion ouverte vers l'autre ordinateur : c'est elle
    /// qui allume le point vert, et sa coupure se voit tout de suite.
    async fn presence_loop(self) {
        let mut epoch = self.0.epoch.subscribe();
        let mut pause = Duration::from_secs(2);
        loop {
            epoch.borrow_and_update();
            if lock(&self.0.state).peer.is_none() {
                if epoch.changed().await.is_err() {
                    return;
                }
                continue;
            }
            let outcome = tokio::select! {
                r = self.hold_presence() => r,
                _ = epoch.changed() => {
                    self.set_online(false, false);
                    continue;
                }
            };
            let was_online = lock(&self.0.state).online;
            self.set_online(false, outcome == Err(Error::NotPaired));
            pause = if was_online { Duration::from_secs(1) } else { (pause * 2).min(Duration::from_secs(20)) };
            tokio::select! {
                _ = sleep(pause) => {}
                _ = self.0.wake.notified() => sleep(Duration::from_millis(200)).await,
                _ = epoch.changed() => pause = Duration::from_secs(2),
            }
        }
    }

    fn set_online(&self, online: bool, refused: bool) {
        let mut s = lock(&self.0.state);
        if (s.online, s.refused) != (online, refused) {
            (s.online, s.refused) = (online, refused);
            drop(s);
            self.changed();
        }
    }

    async fn hold_presence(&self) -> Result<()> {
        let (conn, addr) = self.dial_peer().await?;
        let (mut r, mut w) = tokio::io::split(conn);
        let hello = Request::Presence { name: self.0.cfg.name.clone(), port: self.0.port };
        wire::send(&mut w, &hello).await?;
        let Reply::Welcome { name } =
            timeout(HANDSHAKE, wire::expect(&mut r, MAX_HELLO)).await.map_err(|_| Error::Offline)??
        else {
            return Err(Error::Protocol);
        };
        self.remember(clean_name(&name), Some(addr));
        self.set_online(true, false);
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
        name: String,
        addr: SocketAddr,
    ) -> Result<()> {
        // L'autre nous a trouvés : on connaît donc aussi son adresse.
        self.remember(name, Some(addr));
        self.0.wake.notify_one();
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

    /// Met à jour le nom et l'adresse de l'ordinateur relié s'ils ont changé.
    fn remember(&self, name: String, addr: Option<SocketAddr>) {
        let mut s = lock(&self.0.state);
        let Some(p) = s.peer.as_mut() else { return };
        let renamed = p.name != name;
        if !renamed && p.last_addr == addr {
            return;
        }
        p.name = name;
        p.last_addr = addr;
        let _ = p.save(&self.0.cfg.data_dir);
        drop(s);
        if renamed {
            self.changed();
        }
    }

    pub fn set_address(&self, text: &str) -> Result<()> {
        let addr = parse_address(text)?;
        {
            let mut s = lock(&self.0.state);
            let p = s.peer.as_mut().ok_or(Error::NotPaired)?;
            p.manual = Some(addr);
            p.save(&self.0.cfg.data_dir).map_err(Error::write)?;
        }
        self.0.wake.notify_one();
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
        if visible && s.peer.is_none() {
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
            if s.peer.is_some() {
                return Err(Error::NoCode);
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
        self.link(Peer { name, fingerprint: theirs, last_addr: Some(addr), manual: None })?;
        wire::send(w, &Reply::PairConfirm { tag: confirm.tag(false), name: self.0.cfg.name.clone() }).await
    }

    fn link(&self, peer: Peer) -> Result<()> {
        {
            let mut s = lock(&self.0.state);
            if s.peer.is_some() {
                return Err(Error::NoCode);
            }
            peer.save(&self.0.cfg.data_dir).map_err(Error::write)?;
            s.peer = Some(peer);
            s.code.clear();
            if let Some(t) = s.code_timer.take() {
                t.abort();
            }
        }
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
        self.link(Peer { name, fingerprint: theirs, last_addr: Some(addr), manual })
    }

    /// Oublie l'ordinateur relié. Lui ne pourra plus rien envoyer ici.
    pub fn forget(&self) {
        {
            let mut s = lock(&self.0.state);
            s.peer = None;
            Peer::delete(&self.0.cfg.data_dir);
            for c in s.cancels.values() {
                let _ = c.send(true);
            }
        }
        self.0.epoch.send_modify(|n| *n += 1);
        self.changed();
    }

    // ---- Transferts -----------------------------------------------------

    fn new_transfer(&self, direction: Direction, label: String, items: u32) -> (Transfer, watch::Receiver<bool>) {
        let id = self.0.next_id.fetch_add(1, Relaxed);
        let (tx, rx) = watch::channel(false);
        lock(&self.0.state).cancels.insert(id, tx);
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
            skipped: 0,
            paths: vec![],
        };
        (t, rx)
    }

    fn close(&self, mut t: Transfer, result: Result<Vec<PathBuf>>) {
        lock(&self.0.state).cancels.remove(&t.id);
        match result {
            Ok(paths) => {
                t.phase = Phase::Done;
                t.done = t.total;
                t.paths = paths;
            }
            Err(e) => {
                t.phase = Phase::Failed;
                t.cancelled = matches!(e, Error::Cancelled | Error::PeerCancelled);
                t.error = Some(e.to_string());
            }
        }
        self.emit(&t);
    }

    pub fn send(&self, paths: Vec<PathBuf>) -> Option<u64> {
        if paths.is_empty() {
            return None;
        }
        let (transfer, cancel) =
            self.new_transfer(Direction::Send, outbox::label(&paths), paths.len() as u32);
        let id = transfer.id;
        self.emit(&transfer);
        let _ = self.0.jobs.send(Job { transfer, paths, cancel });
        Some(id)
    }

    pub fn cancel(&self, id: u64) {
        if let Some(c) = lock(&self.0.state).cancels.get(&id) {
            let _ = c.send(true);
        }
    }

    async fn send_loop(self, mut jobs: mpsc::UnboundedReceiver<Job>) {
        while let Some(mut job) = jobs.recv().await {
            let result = self.run_send(&mut job).await;
            self.close(job.transfer, result.map(|()| vec![]));
        }
    }

    async fn run_send(&self, job: &mut Job) -> Result<()> {
        let t = &mut job.transfer;
        t.phase = Phase::Preparing;
        self.emit(t);
        let mut cancel = job.cancel.clone();
        let paths = std::mem::take(&mut job.paths);
        let prepare = async {
            let (parcel, conn) =
                tokio::join!(spawn_blocking(move || outbox::pack(&paths)), self.dial_peer());
            Ok::<_, Error>((parcel.map_err(|_| Error::Protocol)??, conn?.0))
        };
        let (parcel, conn) = tokio::select! {
            r = prepare => r?,
            _ = cancelled(&mut cancel) => return Err(Error::Cancelled),
        };
        t.total = parcel.offer.bytes;
        t.skipped = parcel.skipped;
        let (mut r, mut w) = tokio::io::split(conn);
        wire::send(&mut w, &Request::Send(parcel.offer.clone())).await?;
        let Reply::Ready =
            timeout(HANDSHAKE, wire::expect(&mut r, MAX_HELLO)).await.map_err(|_| Error::Disconnected)??
        else {
            return Err(Error::Protocol);
        };
        t.phase = Phase::Active;
        self.emit(t);

        // Le disque et le hachage travaillent sur leur propre fil d'exécution.
        let (tx, mut rx) = mpsc::channel::<Result<Vec<u8>>>(PIPELINE);
        spawn_blocking(move || {
            if let Err(e) = parcel.stream(|f| tx.blocking_send(Ok(f)).is_ok()) {
                let _ = tx.blocking_send(Err(e));
            }
        });
        let ended = AtomicBool::new(false);
        let stall = self.0.cfg.stall;
        let stop = job.cancel.clone();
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
        let mut meter = Meter::new();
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
        tokio::select! {
            r = &mut reader => match r {
                Err(Error::Disconnected) if ended.load(Relaxed) => Err(Error::DisconnectedAtEnd),
                r => r,
            },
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
        }
    }

    async fn receive(&self, r: &mut Reader, w: &mut Writer, offer: Offer) -> Result<()> {
        let label = clean_name(&offer.label);
        let (mut t, mut cancel) = self.new_transfer(Direction::Receive, label, offer.items);
        t.total = offer.bytes;
        t.phase = Phase::Active;
        self.emit(&t);
        let result = self.run_receive(r, w, offer, &mut t, &mut cancel).await;
        let reply = match &result {
            Ok(_) => wire::send(w, &Reply::Done).await,
            Err(e) => Err(e.clone()),
        };
        self.close(t, result);
        // Le fichier est arrivé : que « Terminé » se perde en route n'y change rien.
        match reply {
            Err(Error::Disconnected) => Ok(()),
            r => r,
        }
    }

    async fn run_receive(
        &self,
        r: &mut Reader,
        w: &mut Writer,
        offer: Offer,
        t: &mut Transfer,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<Vec<PathBuf>> {
        let e = self.clone();
        let mut incoming =
            spawn_blocking(move || e.0.inbox.begin(offer)).await.map_err(|_| Error::Protocol)??;
        wire::send(w, &Reply::Ready).await?;

        let written = Arc::new(AtomicU64::new(0));
        let sealing = Arc::new(AtomicBool::new(false));
        let (tx, mut rx) = mpsc::channel::<Result<wire::Frame>>(PIPELINE);
        let (count, seal) = (written.clone(), sealing.clone());
        let mut disk = spawn_blocking(move || {
            loop {
                let (kind, body) = rx.blocking_recv().unwrap_or(Err(Error::Cancelled))?;
                match kind {
                    Kind::Entry => incoming.entry(wire::parse(&body)?)?,
                    Kind::Data => {
                        incoming.data(&body)?;
                        count.fetch_add(body.len() as u64, Relaxed);
                    }
                    Kind::FileEnd => incoming.file_end(&body)?,
                    Kind::End => {
                        seal.store(true, Relaxed);
                        return incoming.finish();
                    }
                    Kind::Beat => {}
                    Kind::Fault => return Err(wire::remote_fault(&body)),
                    _ => return Err(Error::Protocol),
                }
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
        let mut meter = Meter::new();
        let mut last_word = Instant::now();
        let mut said = 0;
        loop {
            tokio::select! {
                done = &mut disk => return done.map_err(|_| Error::Protocol)?,
                _ = &mut network => {}
                _ = cancelled(cancel) => break,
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
        }
        // Annulé ici : on ferme le robinet et on attend que tout soit effacé.
        drop(network);
        drop(tx);
        disk.await.map_err(|_| Error::Protocol)?.map_err(|_| Error::Cancelled)
    }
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
    fn new() -> Self {
        Meter { at: Instant::now(), bytes: 0, speed: 0.0 }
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
