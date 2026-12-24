//! Les transferts avec un téléphone, qui n'a qu'un navigateur.
//!
//! Mêmes règles qu'entre ordinateurs : la même piste, le même dossier d'attente,
//! les mêmes noms sans écrasement. Seul le transport change.

use super::*;
use crate::lang::Lang;
use crate::names;
use crate::wire::{Entry, EntryKind};
use bytes::Bytes;
use std::io::{self, Write};
use tokio::sync::oneshot;

/// Entre deux signes de vie de la page, avant de la dire fermée.
const GRACE: Duration = Duration::from_secs(4);
/// Un fichier que personne ne prend, ou un envoi abandonné, finit par rendre la place.
const PATIENCE: Duration = Duration::from_secs(600);
const MAX_FILES: usize = 10_000;

/// Ce que le moteur retient d'un téléphone relié tant que l'app tourne.
#[derive(Default)]
pub(super) struct Phone {
    /// Demandes en cours : la page en garde toujours une ouverte.
    polls: usize,
    seen: u64,
    pub(super) note: Option<(u64, String)>,
    pub(super) last: Option<Transfer>,
    /// De quoi reproposer le dernier colis, si le téléchargement a été refusé.
    again: Option<(Instant, Vec<Source>)>,
    /// Comment s'est fini son dernier envoi. Si la réponse s'est perdue, la page
    /// la redemande au lieu de tout renvoyer.
    outcome: Option<(String, Result<Spot>)>,
}

/// Le colis que le téléphone peut venir chercher.
pub(super) struct Shelf {
    pub(super) device: String,
    /// Imprévisible : connaître l'adresse suffit pour télécharger.
    pub(super) token: String,
    pub(super) name: String,
    parcel: Arc<Parcel>,
    /// Taille exacte, connue seulement pour un fichier seul.
    size: Option<u64>,
    flow: Arc<Flow>,
    news: mpsc::UnboundedSender<News>,
}

/// Où en est le téléchargement. Safari en ouvre parfois deux : seul le dernier compte.
#[derive(Default)]
struct Flow {
    turn: AtomicU64,
    bytes: AtomicU64,
}

enum News {
    Started,
    Broken(u64),
    Taken,
    Refused,
}

/// Un téléchargement en cours. Le laisser tomber avant `taken` le dit interrompu.
pub(super) struct Pull {
    turn: u64,
    /// Répond quand tout a été lu et confié à la connexion ; muet si ça a raté.
    ended: oneshot::Receiver<()>,
    news: mpsc::UnboundedSender<News>,
}

impl Pull {
    /// La connexion s'est bien refermée. Si tout était parti, le fichier est arrivé.
    pub(super) async fn closed_cleanly(mut self) {
        // Le téléphone peut raccrocher avant que la lecture ait fini de le dire.
        if (&mut self.ended).await.is_ok() {
            let _ = self.news.send(News::Taken);
        }
    }
}

impl Drop for Pull {
    fn drop(&mut self) {
        let _ = self.news.send(News::Broken(self.turn));
    }
}

pub(super) struct Download {
    pub pull: Pull,
    pub name: String,
    pub size: Option<u64>,
    pub from: u64,
    pub body: mpsc::Receiver<io::Result<Bytes>>,
}

#[derive(serde::Deserialize)]
pub(super) struct Announce {
    /// Tirée au hasard par la page : une reprise n'est possible que par elle,
    /// donc avec exactement les mêmes fichiers.
    key: String,
    files: Vec<Announced>,
}

#[derive(serde::Deserialize)]
struct Announced {
    name: String,
    size: u64,
    /// Millisecondes depuis 1970.
    modified: Option<u64>,
}

/// Prochain octet attendu.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub(super) struct Spot {
    id: u64,
    file: usize,
    offset: u64,
    done: bool,
}

pub(super) struct Upload {
    id: u64,
    key: String,
    device: String,
    orders: mpsc::Sender<Order>,
}

enum Order {
    Where(oneshot::Sender<Spot>),
    Chunk { file: usize, offset: u64, body: mpsc::Receiver<Bytes>, reply: oneshot::Sender<Result<Spot>> },
    Stop(Error),
}

/// Signe de vie d'une page, tant qu'il existe.
pub(super) struct Poll {
    engine: Engine,
    id: String,
}

impl Drop for Poll {
    fn drop(&mut self) {
        let mut s = lock(&self.engine.0.state);
        let Some(p) = s.phones.get_mut(&self.id) else { return };
        p.polls -= 1;
        p.seen += 1;
        let (e, id, seen) = (self.engine.clone(), self.id.clone(), p.seen);
        drop(s);
        self.engine.0.handle.spawn(async move {
            sleep(GRACE).await;
            let gone = lock(&e.0.state).phones.get(&id).is_some_and(|p| p.polls == 0 && p.seen == seen);
            if gone {
                e.set_online(&id, false, false);
            }
        });
    }
}

impl Engine {
    pub(super) fn poll(&self, d: &Device) -> Poll {
        {
            let mut s = lock(&self.0.state);
            let p = s.phones.entry(d.id.clone()).or_default();
            p.polls += 1;
            p.seen += 1;
        }
        self.set_online(&d.id, true, false);
        Poll { engine: self.clone(), id: d.id.clone() }
    }

    pub(super) fn phone_by_pass(&self, pass: &Fingerprint) -> Option<Device> {
        lock(&self.0.state).book.by_pass(pass).cloned()
    }

    /// Relie un téléphone. Le code suit les mêmes règles qu'entre ordinateurs :
    /// visible seulement si on l'a demandé, et détruit après trois essais.
    pub(super) fn pair_phone(&self, code: &str, kind: &str) -> Result<String> {
        let name = {
            let mut s = lock(&self.0.state);
            if s.book.is_full() {
                return Err(Error::ListFull);
            }
            if s.code.take_try()? != code {
                drop(s);
                self.changed();
                return Err(Error::BadCode);
            }
            s.book.free_name(&clean_name(kind))
        };
        let pass = random_hex::<32>();
        self.link(Device { id: random_hex::<8>(), name, link: Link::Phone { pass: fingerprint(pass.as_bytes()) } })?;
        Ok(pass)
    }

    // ---- De l'ordinateur au téléphone -------------------------------------

    pub(super) async fn offer(&self, job: &mut Job) -> Result<()> {
        let (device, t) = (&job.device, &mut job.transfer);
        t.phase = Phase::Preparing;
        self.emit(t);
        let mut cancel = job.cancel.clone();
        if !self.is_online(&device.id) {
            return Err(Error::PageClosed(device.name.clone()));
        }
        let sources = job.sources.clone();
        let parcel = tokio::select! {
            r = spawn_blocking(move || outbox::pack(&sources)) => r.map_err(|_| Error::Protocol)??,
            _ = cancelled(&mut cancel) => return Err(Error::Cancelled),
        };
        (t.total, t.skipped) = (parcel.offer.bytes, parcel.skipped);
        let _hold = self.take_runway(device, t, &mut cancel).await?;

        let (news, mut events) = mpsc::unbounded_channel();
        let flow = Arc::new(Flow::default());
        let size = parcel.single_file();
        let name = if size.is_some() { t.label.clone() } else { format!("{}.zip", t.label) };
        let shelf = Shelf {
            device: device.id.clone(),
            token: random_hex::<16>(),
            name,
            parcel: Arc::new(parcel),
            size,
            flow: flow.clone(),
            news,
        };
        lock(&self.0.state).shelf = Some(shelf);
        let result = self.watch_shelf(device, t, &flow, &mut events, &mut cancel).await;
        // Arrête aussi un téléchargement en cours : son tour est passé.
        flow.turn.fetch_add(1, Relaxed);
        {
            let mut s = lock(&self.0.state);
            s.shelf = None;
            if result.is_ok() && let Some(p) = s.phones.get_mut(&device.id) {
                p.again = Some((Instant::now(), std::mem::take(&mut job.sources)));
            }
        }
        result
    }

    async fn watch_shelf(
        &self,
        device: &Device,
        t: &mut Transfer,
        flow: &Flow,
        events: &mut mpsc::UnboundedReceiver<News>,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<()> {
        let propose = |t: &mut Transfer| {
            (t.phase, t.done, t.speed, t.behind) = (Phase::Offered, 0, 0.0, None);
            self.emit(t);
        };
        propose(t);
        let mut meter = Meter::new(0);
        let mut moved = Instant::now();
        let mut ticker = interval(TICK);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = cancelled(cancel) => return Err(Error::Cancelled),
                news = events.recv() => match news {
                    Some(News::Started) => {
                        t.done = flow.bytes.load(Relaxed).min(t.total);
                        t.phase = Phase::Active;
                        (meter, moved) = (Meter::new(t.done), Instant::now());
                        self.emit(t);
                    }
                    Some(News::Broken(turn)) if turn == flow.turn.load(Relaxed) && t.phase != Phase::Offered => {
                        moved = Instant::now();
                        propose(t);
                    }
                    Some(News::Broken(_)) => {}
                    Some(News::Taken) => return Ok(()),
                    Some(News::Refused) | None => return Err(Error::PeerCancelled),
                },
                _ = ticker.tick() => {
                    let n = flow.bytes.load(Relaxed).min(t.total);
                    if t.phase != Phase::Offered && n != t.done {
                        (t.done, t.speed, moved) = (n, meter.update(n), Instant::now());
                        t.phase = if n == t.total { Phase::Verifying } else { Phase::Active };
                        self.emit(t);
                    } else if moved.elapsed() > PATIENCE {
                        return Err(Error::NotTaken(device.name.clone()));
                    } else if t.phase != Phase::Offered
                        && moved.elapsed() > self.0.cfg.stall
                        && !self.is_online(&device.id)
                    {
                        // Plus un octet et plus de page : le téléphone est parti.
                        flow.turn.fetch_add(1, Relaxed);
                        propose(t);
                    }
                }
            }
        }
    }

    /// Le téléphone vient chercher le colis, au besoin à partir d'un octet précis.
    pub(super) fn download(&self, token: &str, from: Option<u64>) -> Option<Download> {
        let s = lock(&self.0.state);
        let shelf = s.shelf.as_ref().filter(|p| p.token == token)?;
        let from = from.filter(|n| shelf.size.is_some_and(|size| *n < size)).unwrap_or(0);
        let turn = shelf.flow.turn.fetch_add(1, Relaxed) + 1;
        shelf.flow.bytes.store(from, Relaxed);
        let _ = shelf.news.send(News::Started);
        let (tx, body) = mpsc::channel(PIPELINE);
        let (end, ended) = oneshot::channel();
        let out = Out { tx, turn, flow: shelf.flow.clone() };
        let (parcel, single) = (shelf.parcel.clone(), shelf.size.is_some());
        self.0.handle.spawn_blocking(move || {
            let sent = if single { copy(&parcel, from, &out) } else { zip(&parcel, &out) };
            match sent {
                Ok(()) => {
                    let _ = end.send(());
                }
                // Coupe la connexion : le navigateur doit voir que ce n'est pas complet.
                Err(e) => drop(out.tx.blocking_send(Err(e))),
            }
        });
        let pull = Pull { turn, ended, news: shelf.news.clone() };
        Some(Download { pull, name: shelf.name.clone(), size: shelf.size, from, body })
    }

    /// Le téléphone ne veut pas de ce colis.
    pub(super) fn refuse(&self, d: &Device) {
        if let Some(p) = lock(&self.0.state).shelf.as_ref().filter(|p| p.device == d.id) {
            let _ = p.news.send(News::Refused);
        }
    }

    /// Repropose le dernier colis, par exemple si le téléchargement a été refusé.
    pub(super) fn offer_again(&self, d: &Device) -> Result<()> {
        let sources = {
            let mut s = lock(&self.0.state);
            self.check_idle(&s)?;
            let kept = s.phones.get_mut(&d.id).and_then(|p| p.again.take());
            kept.filter(|(at, _)| at.elapsed() < PATIENCE).map(|k| k.1).ok_or(Error::Nothing)?
        };
        self.queue(d.clone(), sources);
        Ok(())
    }

    // ---- Du téléphone à l'ordinateur --------------------------------------

    /// Commence un envoi, ou dit où reprendre celui de cette page.
    pub(super) async fn begin_upload(&self, from: &Device, a: Announce) -> Result<Spot> {
        let current = {
            let s = lock(&self.0.state);
            if let Some((_, end)) = s.phones.get(&from.id).and_then(|p| p.outcome.as_ref()).filter(|o| o.0 == a.key) {
                return end.clone();
            }
            s.upload.as_ref().filter(|u| u.device == from.id).map(|u| (u.key == a.key, u.orders.clone()))
        };
        if let Some((same, orders)) = current {
            if same {
                let (tx, rx) = oneshot::channel();
                let _ = orders.send(Order::Where(tx)).await;
                return rx.await.map_err(|_| Error::Disconnected);
            }
            // La page a été rouverte : ses anciens fichiers ne viendront plus.
            let waiting = lock(&self.0.state)
                .phones
                .get(&from.id)
                .and_then(|p| p.last.as_ref())
                .is_some_and(|t| t.phase == Phase::Waiting);
            if waiting {
                let _ = orders.send(Order::Stop(Error::Disconnected)).await;
                orders.closed().await;
            }
        }
        if a.files.is_empty() || a.files.len() > MAX_FILES || a.key.len() > 100 {
            return Err(Error::Nothing);
        }
        let bytes = a.files.iter().try_fold(0u64, |n, f| n.checked_add(f.size)).ok_or(Error::Protocol)?;
        let entries: Vec<_> = a
            .files
            .into_iter()
            .enumerate()
            .map(|(i, f)| Entry {
                item: i as u32,
                // Un navigateur ne donne qu'un nom, jamais un chemin.
                path: vec![f.name.replace(['/', '\0'], "_")],
                kind: EntryKind::File { size: f.size, modified: f.modified.map(|ms| ms / 1000) },
            })
            .collect();
        let label = match &entries[..] {
            [one] => one.path[0].clone(),
            many => Lang::current().items(many.len()),
        };
        let offer = Offer {
            label: clean_name(&label),
            items: entries.len() as u32,
            entries: entries.len() as u64,
            bytes,
            key: format!("{} {}", from.id, a.key),
            resume: false,
        };
        let hold = self.clear_runway(from).await?;
        let (mut t, cancel) = self.new_transfer(from, Direction::Receive, offer.label.clone(), offer.items);
        (t.total, t.phase) = (bytes, Phase::Active);
        self.emit(&t);
        let e = self.clone();
        let opened = spawn_blocking(move || {
            let mut incoming = e.0.inbox.begin(offer)?;
            incoming.entry(entries[0].clone())?;
            let mut cursor = Cursor { entries, file: 0, offset: 0 };
            cursor.settle(&mut incoming)?;
            Ok((incoming, cursor))
        })
        .await
        .unwrap_or(Err(Error::Protocol));
        let (incoming, cursor) = match opened {
            Ok(o) => o,
            Err(e) => {
                drop(hold);
                self.close(t, Err(e.clone()));
                return Err(e);
            }
        };
        let (orders, inbox) = mpsc::channel(4);
        let id = t.id;
        lock(&self.0.state).upload = Some(Upload { id, key: a.key, device: from.id.clone(), orders });
        let mut work = Landing { engine: self.clone(), t, cancel, cursor, hold: Some(hold), orders: inbox };
        if work.cursor.finished() {
            // Uniquement des fichiers vides : tout est déjà là.
            let spot = work.spot();
            let result = work.publish(incoming).await;
            let paths = std::mem::take(&mut work.t.paths);
            work.finish(result.clone().map(|()| paths));
            return result.map(|()| spot);
        }
        let spot = work.spot();
        tokio::spawn(work.run(incoming));
        Ok(spot)
    }

    pub(super) async fn upload(&self, d: &Device, id: u64, file: usize, offset: u64, body: mpsc::Receiver<Bytes>) -> Result<Spot> {
        let orders = lock(&self.0.state)
            .upload
            .as_ref()
            .filter(|u| u.id == id && u.device == d.id)
            .map(|u| u.orders.clone())
            .ok_or(Error::Cancelled)?;
        let (reply, answer) = oneshot::channel();
        let _ = orders.send(Order::Chunk { file, offset, body, reply }).await;
        answer.await.map_err(|_| Error::Cancelled)?
    }

    /// Annulé sur le téléphone, ou page fermée.
    pub(super) async fn stop_upload(&self, d: &Device, id: u64) {
        let orders =
            lock(&self.0.state).upload.as_ref().filter(|u| u.id == id && u.device == d.id).map(|u| u.orders.clone());
        if let Some(o) = orders {
            let _ = o.send(Order::Stop(Error::PeerCancelled)).await;
        }
    }

    // ---- Texte ------------------------------------------------------------

    pub(super) fn text_to_phone(&self, d: &Device, text: &str) -> Result<()> {
        if !self.is_online(&d.id) {
            return Err(Error::PageClosed(d.name.clone()));
        }
        let id = self.0.next_id.fetch_add(1, Relaxed);
        if let Some(p) = lock(&self.0.state).phones.get_mut(&d.id) {
            p.note = Some((id, text.to_owned()));
        }
        self.changed();
        Ok(())
    }

    pub(super) fn text_from_phone(&self, d: &Device, text: String) -> Result<()> {
        self.check_text(d)?;
        if text.trim().is_empty() {
            return Err(Error::NoText);
        }
        self.keep_note(d, text);
        Ok(())
    }
}

/// Où en est la réception de fichiers envoyés morceau par morceau.
struct Cursor {
    entries: Vec<Entry>,
    file: usize,
    offset: u64,
}

impl Cursor {
    fn finished(&self) -> bool {
        self.file == self.entries.len()
    }

    fn left(&self) -> u64 {
        match self.entries.get(self.file).map(|e| &e.kind) {
            Some(EntryKind::File { size, .. }) => size - self.offset,
            _ => 0,
        }
    }

    /// Ferme le fichier complet et ouvre le suivant, en sautant ceux qui sont vides.
    fn settle(&mut self, i: &mut Incoming) -> Result<()> {
        while !self.finished() && self.left() == 0 {
            i.file_done()?;
            (self.file, self.offset) = (self.file + 1, 0);
            if let Some(next) = self.entries.get(self.file) {
                i.entry(next.clone())?;
            }
        }
        Ok(())
    }

    fn write(&mut self, i: &mut Incoming, bytes: &[u8]) -> Result<()> {
        // Un morceau ne déborde jamais sur le fichier suivant.
        if bytes.len() as u64 > self.left() {
            return Err(Error::Protocol);
        }
        i.data(bytes)?;
        self.offset += bytes.len() as u64;
        Ok(())
    }
}

/// Une réception depuis un téléphone. Une seule tâche la possède en entier :
/// les demandes du navigateur ne font que lui passer des ordres.
struct Landing {
    engine: Engine,
    t: Transfer,
    cancel: watch::Receiver<bool>,
    cursor: Cursor,
    hold: Option<Hold>,
    orders: mpsc::Receiver<Order>,
}

/// Pourquoi un morceau s'est arrêté.
enum Pause {
    /// Terminé, ou coupé côté réseau : la suite viendra dans une autre demande.
    Over,
    Interrupted(Order),
    Failed(Error),
}

impl Landing {
    fn spot(&self) -> Spot {
        Spot { id: self.t.id, file: self.cursor.file, offset: self.cursor.offset, done: self.cursor.finished() }
    }

    fn finish(&mut self, result: Result<Vec<PathBuf>>) {
        {
            let mut s = lock(&self.engine.0.state);
            if s.upload.as_ref().is_some_and(|u| u.id == self.t.id) {
                let ended = s.upload.take();
                let end = result.as_ref().map(|_| self.spot()).map_err(Error::clone);
                if let Some((u, p)) = ended.and_then(|u| Some((u, s.phones.get_mut(&self.t.device)?))) {
                    p.outcome = Some((u.key, end));
                }
            }
        }
        self.orders.close();
        drop(self.hold.take());
        self.engine.close(self.t.clone(), result);
    }

    async fn publish(&mut self, incoming: Incoming) -> Result<()> {
        self.t.phase = Phase::Verifying;
        self.engine.emit(&self.t);
        let paths = spawn_blocking(move || incoming.finish()).await.unwrap_or(Err(Error::Protocol))?;
        self.t.paths = paths;
        Ok(())
    }

    async fn run(mut self, incoming: Incoming) {
        let mut held = Some(incoming);
        let mut next: Option<Order> = None;
        let mut idle = Instant::now();
        let failure = loop {
            let order = match next.take() {
                Some(o) => o,
                None => {
                    let limit = if self.t.phase == Phase::Waiting { PATIENCE } else { self.engine.0.cfg.stall };
                    tokio::select! {
                        _ = cancelled(&mut self.cancel) => break Error::Cancelled,
                        o = timeout(limit.saturating_sub(idle.elapsed()), self.orders.recv()) => match o {
                            Ok(Some(o)) => o,
                            Ok(None) => break Error::Disconnected,
                            Err(_) if self.t.phase == Phase::Waiting => break Error::Disconnected,
                            Err(_) => {
                                (self.t.phase, self.t.speed) = (Phase::Waiting, 0.0);
                                self.engine.emit(&self.t);
                                continue;
                            }
                        }
                    }
                }
            };
            match order {
                Order::Where(reply) => drop(reply.send(self.spot())),
                Order::Stop(why) => break why,
                Order::Chunk { file, offset, body, reply } => {
                    if (file, offset) != (self.cursor.file, self.cursor.offset) {
                        // La page s'est trompée d'endroit : on le lui redit.
                        let _ = reply.send(Ok(self.spot()));
                        continue;
                    }
                    let Some(incoming) = held.take() else { break Error::Protocol };
                    let (incoming, pause) = self.chunk(incoming, body).await;
                    idle = Instant::now();
                    match pause {
                        Pause::Failed(e) => {
                            held = incoming;
                            let _ = reply.send(Err(e.clone()));
                            break e;
                        }
                        Pause::Interrupted(o) => next = Some(o),
                        Pause::Over => {}
                    }
                    let Some(incoming) = incoming else { break Error::Protocol };
                    if self.cursor.finished() {
                        let spot = self.spot();
                        let result = self.publish(incoming).await;
                        let paths = std::mem::take(&mut self.t.paths);
                        // Tout est rangé avant de répondre, comme entre ordinateurs.
                        self.finish(result.clone().map(|()| paths));
                        let _ = reply.send(result.map(|()| spot));
                        return;
                    }
                    held = Some(incoming);
                    let _ = reply.send(Ok(self.spot()));
                }
            }
        };
        // Attend que tout soit effacé avant de l'annoncer.
        let _ = spawn_blocking(move || drop(held)).await;
        self.finish(Err(failure));
    }

    /// Écrit un morceau à mesure qu'il arrive.
    async fn chunk(&mut self, mut incoming: Incoming, mut body: mpsc::Receiver<Bytes>) -> (Option<Incoming>, Pause) {
        let (tx, mut rx) = mpsc::channel::<Bytes>(PIPELINE);
        let written = Arc::new(AtomicU64::new(incoming.received()));
        let count = written.clone();
        let mut cursor = Cursor { entries: std::mem::take(&mut self.cursor.entries), ..self.cursor };
        let disk = spawn_blocking(move || {
            let mut fill = || {
                while let Some(bytes) = rx.blocking_recv() {
                    cursor.write(&mut incoming, &bytes)?;
                    count.fetch_add(bytes.len() as u64, Relaxed);
                }
                cursor.settle(&mut incoming)
            };
            let result = fill();
            (incoming, cursor, result)
        });
        let mut meter = Meter { speed: self.t.speed, ..Meter::new(self.t.done) };
        let mut ticker = interval(TICK);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let stall = self.engine.0.cfg.stall;
        let mut heard = Instant::now();
        let mut pause = loop {
            tokio::select! {
                _ = cancelled(&mut self.cancel) => break Pause::Failed(Error::Cancelled),
                o = self.orders.recv() => break match o {
                    Some(Order::Stop(why)) => Pause::Failed(why),
                    // Une nouvelle demande remplace celle-ci, qui ne donne plus signe de vie.
                    Some(o) => Pause::Interrupted(o),
                    None => Pause::Failed(Error::Disconnected),
                },
                b = body.recv() => match b {
                    Some(b) => {
                        heard = Instant::now();
                        // Le disque a refusé : il dira pourquoi.
                        if tx.send(b).await.is_err() {
                            break Pause::Over;
                        }
                    }
                    None => break Pause::Over,
                },
                _ = ticker.tick() => {
                    let n = written.load(Relaxed);
                    if n != self.t.done {
                        (self.t.done, self.t.speed, self.t.phase) = (n, meter.update(n), Phase::Active);
                        self.engine.emit(&self.t);
                    } else if heard.elapsed() > stall {
                        break Pause::Over;
                    }
                }
            }
        };
        drop(tx);
        let Ok((incoming, cursor, result)) = disk.await else { return (None, Pause::Failed(Error::Protocol)) };
        self.cursor = cursor;
        self.t.done = incoming.received();
        if let Err(e) = result {
            pause = Pause::Failed(e);
        }
        (Some(incoming), pause)
    }
}

/// Vers le navigateur, tant que ce téléchargement est le dernier demandé.
struct Out {
    tx: mpsc::Sender<io::Result<Bytes>>,
    turn: u64,
    flow: Arc<Flow>,
}

impl Out {
    fn send(&self, bytes: Vec<u8>) -> io::Result<()> {
        if self.flow.turn.load(Relaxed) != self.turn || self.tx.blocking_send(Ok(bytes.into())).is_err() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Ok(())
    }

    fn count(&self, n: usize) {
        if self.flow.turn.load(Relaxed) == self.turn {
            self.flow.bytes.fetch_add(n as u64, Relaxed);
        }
    }
}

/// Parcourt le colis avec le même code, et les mêmes vérifications, qu'entre
/// ordinateurs.
fn walk(parcel: &Parcel, from: u64, mut each: impl FnMut(Kind, Vec<u8>) -> io::Result<()>) -> io::Result<()> {
    let mut result = Ok(());
    parcel
        .stream(Start { entries: 0, offset: from }, |frame| {
            let kind = frame[0];
            let kind = [Kind::Entry, Kind::Data, Kind::FileEnd, Kind::End].into_iter().find(|k| *k as u8 == kind);
            result = kind.map_or(Ok(()), |k| each(k, frame));
            result.is_ok()
        })
        .map_err(io::Error::other)?;
    result
}

fn copy(parcel: &Parcel, from: u64, out: &Out) -> io::Result<()> {
    walk(parcel, from, |kind, mut frame| match kind {
        Kind::Data => {
            let n = frame.len() - 5;
            out.send(frame.split_off(5))?;
            out.count(n);
            Ok(())
        }
        _ => Ok(()),
    })
}

/// Regroupe de petites écritures avant de les envoyer.
struct Batch<'a> {
    out: &'a Out,
    buf: Vec<u8>,
}

impl Write for Batch<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(bytes);
        if self.buf.len() >= CHUNK / 4 {
            self.out.send(std::mem::take(&mut self.buf))?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Plusieurs fichiers ou un dossier : un navigateur ne sait en prendre qu'un.
fn zip(parcel: &Parcel, out: &Out) -> io::Result<()> {
    use zip::write::SimpleFileOptions;
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1));
    let mut zip = zip::ZipWriter::new_stream(Batch { out, buf: vec![] });
    let mut tops: HashMap<u32, String> = HashMap::new();
    walk(parcel, 0, |kind, frame| {
        match kind {
            Kind::Entry => {
                let entry: Entry = wire::parse(&frame[5..]).map_err(io::Error::other)?;
                let is_dir = entry.kind == EntryKind::Dir;
                if entry.path.len() == 1 {
                    // Deux fichiers déposés peuvent porter le même nom.
                    let name = (0..)
                        .map(|n| names::numbered(&entry.path[0], n, is_dir))
                        .find(|n| !tops.values().any(|t| t == n))
                        .expect("il reste toujours un nom");
                    tops.insert(entry.item, name);
                }
                let mut path = entry.path.clone();
                path[0].clone_from(&tops[&entry.item]);
                let path = path.join("/");
                match entry.kind {
                    EntryKind::Dir => zip.add_directory(path, options)?,
                    EntryKind::File { size, .. } => zip.start_file(path, options.large_file(size > 0xF000_0000))?,
                }
            }
            Kind::Data => {
                zip.write_all(&frame[5..])?;
                out.count(frame.len() - 5);
            }
            _ => {}
        }
        Ok(())
    })?;
    let rest = zip.finish()?.into_inner().buf;
    out.send(rest)
}

pub(super) fn random_hex<const N: usize>() -> String {
    let mut b = [0; N];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).expect("aléa du système");
    crate::identity::hex(&b)
}
