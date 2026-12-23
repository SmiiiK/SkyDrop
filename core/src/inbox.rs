//! Côté réception : tout est écrit dans un dossier d'attente caché, vérifié,
//! puis déplacé d'un coup dans Téléchargements.

use crate::error::{Error, Result};
use crate::wire::{Entry, EntryKind, Offer};
use serde::{Deserialize, Serialize};
use crate::{fsx, names};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const HIDDEN_PREFIX: &str = ".skydrop-";
const HIDDEN_SUFFIX: &str = ".partial";

/// Durée pendant laquelle un début de transfert peut encore reprendre.
pub const KEEP: Duration = Duration::from_secs(24 * 3600);
const JOURNAL: &str = "journal";

pub struct Inbox {
    downloads: PathBuf,
    staging: PathBuf,
}

/// Nom du dossier d'attente d'un envoi. Haché : ce qui vient du réseau ne sert
/// jamais directement de nom de fichier.
pub fn slot(key: &str) -> String {
    blake3::hash(key.as_bytes()).to_hex()[..32].to_owned()
}

/// Ce qui a été reçu, noté au fur et à mesure pour pouvoir reprendre même si
/// l'app a été fermée. `Open` : élément créé, `Hash` : fichier complet.
#[derive(Serialize, Deserialize)]
enum Note {
    Open { entry: Entry, n: u32 },
    Hash(String),
}

impl Inbox {
    pub fn new(downloads: PathBuf, data_dir: &Path) -> Self {
        Inbox { downloads, staging: data_dir.join("incoming") }
    }

    /// Efface les restes. Un début de transfert récent est gardé pour la reprise.
    pub fn clean(&self, starting: bool) {
        let ours = |e: &fs::DirEntry| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with(HIDDEN_PREFIX) && name.ends_with(HIDDEN_SUFFIX)
        };
        let list = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten();
        for e in list(&self.staging).chain(list(&self.downloads).filter(ours)) {
            let age = fs::metadata(e.path().join(JOURNAL)).and_then(|m| m.modified()).map(|t| t.elapsed());
            let stale = match age {
                Ok(age) => age.unwrap_or_default() > KEEP,
                Err(_) => starting,
            };
            if stale {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }

    fn places(&self, slot: &str) -> [PathBuf; 2] {
        [self.staging.join(slot), self.downloads.join(format!("{HIDDEN_PREFIX}{slot}{HIDDEN_SUFFIX}"))]
    }

    /// Oublie le début d'un envoi qui ne reprendra pas.
    pub fn discard(&self, slot: &str) {
        for p in self.places(slot) {
            let _ = fs::remove_dir_all(p);
        }
    }

    /// Commence une réception, ou retrouve son début sur le disque.
    pub fn begin(&self, offer: Offer) -> Result<Incoming> {
        fs::create_dir_all(&self.downloads).map_err(Error::write)?;
        fs::create_dir_all(&self.staging).map_err(Error::write)?;
        let slot = slot(&offer.key);
        let [near, hidden] = self.places(&slot);
        let root = if fsx::same_volume(&self.staging, &self.downloads) { near } else { hidden };
        if root.exists() {
            if let Some(found) = self.restore(&root, &offer) {
                return Ok(found);
            }
            fs::remove_dir_all(&root).map_err(Error::write)?;
        }
        // Sur Mac, l'espace « libre » annoncé oublie ce que le système peut
        // purger : on y laisse l'écriture elle-même signaler un disque plein.
        #[cfg(windows)]
        if fs4::available_space(&self.downloads).is_ok_and(|free| free < offer.bytes) {
            return Err(Error::DiskFull);
        }
        fs::create_dir(&root).map_err(Error::write)?;
        fsx::hide(&root);
        let journal = File::create_new(root.join(JOURNAL)).map_err(Error::write)?;
        self.open(&root, offer, journal)
    }

    fn open(&self, root: &Path, offer: Offer, journal: File) -> Result<Incoming> {
        // Chemin complet : lève aussi la limite de 260 caractères de Windows.
        let path = fs::canonicalize(root).map_err(Error::write)?;
        Ok(Incoming {
            root: Staging { path, keep: false },
            downloads: self.downloads.clone(),
            offer,
            seen: 0,
            received: 0,
            dirs: HashMap::new(),
            tops: vec![],
            files: vec![],
            current: None,
            again: false,
            resumed: false,
            journal,
            touched: Instant::now(),
        })
    }

    /// Rejoue le journal en revérifiant chaque fichier. Au moindre doute, rien
    /// n'est repris.
    fn restore(&self, root: &Path, offer: &Offer) -> Option<Incoming> {
        let notes = fs::read_to_string(root.join(JOURNAL)).ok()?;
        let journal = OpenOptions::new().append(true).open(root.join(JOURNAL)).ok()?;
        let mut i = self.open(root, offer.clone(), journal).ok()?;
        // Tant que tout n'est pas relu, c'est l'appelant qui décide d'effacer.
        i.root.keep = true;
        for line in notes.lines() {
            match serde_json::from_str(line).ok()? {
                Note::Open { entry, n } => i.place(entry, Some(n)).ok()?,
                Note::Hash(h) => {
                    let mut c = i.current.take()?;
                    i.received += c.read_back()?;
                    if c.left != 0 || c.hash.finalize().to_hex().as_str() != h {
                        return None;
                    }
                }
            }
        }
        if let Some(c) = i.current.as_mut() {
            i.received += c.read_back()?;
        }
        if i.received > offer.bytes {
            return None;
        }
        i.root.keep = false;
        Some(i)
    }
}

/// Dossier d'attente, effacé quoi qu'il arrive, sauf s'il doit servir à reprendre.
struct Staging {
    path: PathBuf,
    keep: bool,
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

struct Top {
    path: PathBuf,
    name: String,
    is_dir: bool,
}

struct Current {
    entry: Entry,
    file: File,
    hash: blake3::Hasher,
    left: u64,
    size: u64,
    modified: Option<u64>,
}

impl Current {
    /// Relit ce qui est déjà sur le disque et se place à la suite.
    fn read_back(&mut self) -> Option<u64> {
        let mut buf = vec![0; 1024 * 1024];
        let mut total = 0;
        loop {
            match self.file.read(&mut buf).ok()? {
                0 => break,
                n => {
                    self.hash.update(&buf[..n]);
                    total += n as u64;
                }
            }
        }
        self.left = self.size.checked_sub(total)?;
        Some(total)
    }
}

pub struct Incoming {
    // `current` et `journal` avant `root` : fermés avant l'effacement.
    current: Option<Current>,
    journal: File,
    root: Staging,
    downloads: PathBuf,
    offer: Offer,
    seen: u64,
    received: u64,
    dirs: HashMap<(u32, Vec<String>), PathBuf>,
    tops: Vec<Top>,
    files: Vec<PathBuf>,
    /// Le prochain élément annoncé doit être celui resté en plan.
    again: bool,
    resumed: bool,
    touched: Instant,
}

impl Incoming {
    /// Où reprendre : éléments complets, puis octets du suivant.
    pub fn resume(&mut self) -> (u64, u64) {
        self.again = self.current.is_some();
        self.resumed = self.received > 0;
        (self.seen - self.again as u64, self.current.as_ref().map_or(0, |c| c.size - c.left))
    }

    pub fn received(&self) -> u64 {
        self.received
    }

    pub fn resumed(&self) -> bool {
        self.resumed
    }

    /// Ferme tout, mais laisse le début sur le disque pour plus tard.
    pub fn keep(mut self) {
        self.root.keep = true;
    }

    fn note(&mut self, note: &Note) -> Result<()> {
        let mut line = serde_json::to_vec(note).expect("sérialisable");
        line.push(b'\n');
        self.journal.write_all(&line).map_err(Error::write)
    }

    pub fn entry(&mut self, e: Entry) -> Result<()> {
        if std::mem::take(&mut self.again) {
            return match &self.current {
                Some(c) if c.entry == e => Ok(()),
                _ => Err(Error::Protocol),
            };
        }
        self.place(e, None)
    }

    /// Crée l'élément, ou le retrouve sous le numéro noté dans le journal.
    fn place(&mut self, e: Entry, known: Option<u32>) -> Result<()> {
        self.seen += 1;
        if self.current.is_some() || self.seen > self.offer.entries || e.item >= self.offer.items {
            return Err(Error::Protocol);
        }
        let (last, parents) = e.path.split_last().ok_or(Error::Protocol)?;
        let name = names::safe_name(last, names::LOCAL)?;
        let is_dir = e.kind == EntryKind::Dir;

        // Le parent doit être un dossier que nous avons créé nous-mêmes : aucun
        // chemin reçu n'est jamais utilisé tel quel.
        let parent = if parents.is_empty() {
            if self.tops.len() as u32 != e.item {
                return Err(Error::Protocol);
            }
            let dir = self.root.path.join(e.item.to_string());
            fs::create_dir_all(&dir).map_err(Error::write)?;
            dir
        } else {
            self.dirs.get(&(e.item, parents.to_vec())).ok_or(Error::Protocol)?.clone()
        };

        // Deux noms distincts là-bas peuvent se confondre ici (a.txt et A.txt).
        let mut n = known.unwrap_or(0);
        while known.is_none() && fs::symlink_metadata(parent.join(names::numbered(&name, n, is_dir))).is_ok() {
            n += 1;
        }
        // Noté avant d'être créé : un arrêt entre les deux ne laisse pas d'intrus.
        if known.is_none() {
            self.note(&Note::Open { entry: e.clone(), n })?;
        }
        let path = parent.join(names::numbered(&name, n, is_dir));
        let file = if is_dir {
            fs::create_dir_all(&path).map(|()| None)
        } else {
            let mut o = OpenOptions::new();
            o.read(true).write(true).create(known.is_some()).create_new(known.is_none()).open(&path).map(Some)
        }
        .map_err(Error::write)?;

        if parents.is_empty() {
            self.tops.push(Top { path: path.clone(), name, is_dir });
        }
        match (&e.kind, file) {
            (&EntryKind::File { size, modified }, Some(file)) => {
                self.files.push(path);
                self.current =
                    Some(Current { entry: e, file, hash: blake3::Hasher::new(), left: size, size, modified });
            }
            _ => {
                self.dirs.insert((e.item, e.path), path);
            }
        }
        Ok(())
    }

    pub fn data(&mut self, bytes: &[u8]) -> Result<()> {
        if self.again {
            return Err(Error::Protocol);
        }
        let c = self.current.as_mut().ok_or(Error::Protocol)?;
        self.received += bytes.len() as u64;
        c.left = c.left.checked_sub(bytes.len() as u64).ok_or(Error::Protocol)?;
        if self.received > self.offer.bytes {
            return Err(Error::Protocol);
        }
        c.hash.update(bytes);
        c.file.write_all(bytes).map_err(Error::write)?;
        // La date du journal dit quand ce transfert a bougé pour la dernière fois.
        if self.touched.elapsed() > Duration::from_secs(60) {
            self.touched = Instant::now();
            let _ = self.journal.set_modified(SystemTime::now());
        }
        Ok(())
    }

    pub fn file_end(&mut self, expected: &[u8]) -> Result<()> {
        let expected: [u8; 32] = expected.try_into().map_err(|_| Error::Protocol)?;
        self.close_file(Some(expected.into()))
    }

    /// Fin d'un fichier venu d'un navigateur, qui ne calcule pas d'empreinte :
    /// TLS garantit déjà les octets, et la taille qu'il n'en manque aucun.
    pub fn file_done(&mut self) -> Result<()> {
        self.close_file(None)
    }

    fn close_file(&mut self, expected: Option<blake3::Hash>) -> Result<()> {
        let c = self.current.take().ok_or(Error::Protocol)?;
        let found = c.hash.finalize();
        if self.again || c.left != 0 || expected.is_some_and(|e| e != found) {
            return Err(Error::Corrupt);
        }
        if let Some(t) = c.modified.and_then(|s| UNIX_EPOCH.checked_add(Duration::from_secs(s))) {
            let _ = c.file.set_modified(t);
        }
        self.note(&Note::Hash(found.to_hex().to_string()))
    }

    /// Tout est là et vérifié : on publie dans Téléchargements.
    pub fn finish(self) -> Result<Vec<PathBuf>> {
        if self.current.is_some() || self.seen != self.offer.entries || self.received != self.offer.bytes {
            return Err(Error::Protocol);
        }
        fsx::sync_files(&self.files).map_err(Error::write)?;
        self.tops.iter().map(|t| publish(t, &self.downloads)).collect()
    }
}

fn publish(top: &Top, downloads: &Path) -> Result<PathBuf> {
    let mut n = 0;
    loop {
        let to = downloads.join(names::numbered(&top.name, n, top.is_dir));
        match fsx::rename_new(&top.path, &to) {
            Ok(()) => return Ok(to),
            // Windows répond parfois « accès refusé » quand la cible est un dossier.
            Err(e) if e.kind() == ErrorKind::AlreadyExists || fs::symlink_metadata(&to).is_ok() => n += 1,
            Err(e) => return Err(Error::write(e)),
        }
        if n > 100_000 {
            return Err(Error::Write(top.name.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bench {
        _tmp: tempfile::TempDir,
        inbox: Inbox,
        dl: PathBuf,
    }

    fn bench() -> Bench {
        let tmp = tempfile::tempdir().unwrap();
        let dl = tmp.path().join("Téléchargements");
        fs::create_dir(&dl).unwrap();
        Bench { inbox: Inbox::new(dl.clone(), tmp.path()), dl, _tmp: tmp }
    }

    fn offer(items: u32, entries: u64, bytes: u64) -> Offer {
        Offer { label: "x".into(), items, entries, bytes, key: "clé".into(), resume: false }
    }

    fn file(item: u32, path: &[&str], size: u64) -> Entry {
        let path = path.iter().map(|s| s.to_string()).collect();
        Entry { item, path, kind: EntryKind::File { size, modified: Some(1_600_000_000) } }
    }

    fn dir(path: &[&str]) -> Entry {
        Entry { item: 0, path: path.iter().map(|s| s.to_string()).collect(), kind: EntryKind::Dir }
    }

    fn put(i: &mut Incoming, e: Entry, data: &[u8]) {
        i.entry(e).unwrap();
        i.data(data).unwrap();
        i.file_end(blake3::hash(data).as_bytes()).unwrap();
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<_> =
            fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    #[test]
    fn aucun_chemin_ne_sort() {
        let b = bench();
        for path in [
            &["..", "x"][..],
            &["../x"],
            &["/tmp/x"],
            &["d", "..", "x"],
            &["d", "../../x"],
            &["inconnu", "x"],
            &[],
        ] {
            let mut i = b.inbox.begin(offer(1, 9, 9)).unwrap();
            i.entry(dir(&["d"])).unwrap();
            assert!(i.entry(file(0, path, 1)).is_err(), "{path:?}");
        }
        assert!(names(&b.dl).is_empty());
        assert_eq!(names(&b.inbox.staging), Vec::<String>::new());
    }

    #[test]
    fn un_fichier_abime_ou_incomplet_n_apparait_jamais() {
        let b = bench();
        let mut i = b.inbox.begin(offer(1, 1, 3)).unwrap();
        i.entry(file(0, &["a"], 3)).unwrap();
        i.data(b"abX").unwrap();
        assert_eq!(i.file_end(blake3::hash(b"abc").as_bytes()), Err(Error::Corrupt));
        drop(i);

        let mut i = b.inbox.begin(offer(1, 1, 3)).unwrap();
        i.entry(file(0, &["a"], 3)).unwrap();
        i.data(b"ab").unwrap();
        assert_eq!(i.finish(), Err(Error::Protocol));

        let mut i = b.inbox.begin(offer(1, 1, 3)).unwrap();
        i.entry(file(0, &["a"], 3)).unwrap();
        assert_eq!(i.data(b"trop long"), Err(Error::Protocol));
        drop(i);
        assert!(names(&b.dl).is_empty() && names(&b.inbox.staging).is_empty());
    }

    #[test]
    fn doublons_numerotes_sans_ecraser() {
        let b = bench();
        fs::write(b.dl.join("a.txt"), "ancien").unwrap();
        for n in 1..=2 {
            let mut i = b.inbox.begin(offer(1, 1, 1)).unwrap();
            put(&mut i, file(0, &["a.txt"], 1), b"1");
            assert_eq!(i.finish().unwrap(), [b.dl.join(format!("a ({n}).txt"))]);
        }
        assert_eq!(fs::read_to_string(b.dl.join("a.txt")).unwrap(), "ancien");

        // Un dossier du même nom n'est ni fusionné ni remplacé.
        fs::create_dir(b.dl.join("Projet v1.2")).unwrap();
        let mut i = b.inbox.begin(offer(1, 1, 0)).unwrap();
        i.entry(dir(&["Projet v1.2"])).unwrap();
        assert_eq!(i.finish().unwrap(), [b.dl.join("Projet v1.2 (1)")]);
    }

    #[test]
    fn noms_confondus_dans_un_dossier() {
        // Ces noms sont distincts chez l'expéditeur, mais pas sur ce disque.
        let b = bench();
        let mut i = b.inbox.begin(offer(1, 3, 2)).unwrap();
        i.entry(dir(&["d"])).unwrap();
        put(&mut i, file(0, &["d", "Été.txt"], 1), b"1");
        put(&mut i, file(0, &["d", "E\u{301}te\u{301}.txt"], 1), b"2");
        i.finish().unwrap();
        assert_eq!(names(&b.dl.join("d")), ["Été (1).txt", "Été.txt"]);
    }

    #[test]
    fn restes_effaces_au_demarrage() {
        let b = bench();
        fs::create_dir_all(b.inbox.staging.join("7")).unwrap();
        fs::write(b.inbox.staging.join("7/x"), "moitié").unwrap();
        fs::create_dir(b.dl.join(".skydrop-3.partial")).unwrap();
        fs::write(b.dl.join("à moi.partial"), "garder").unwrap();
        b.inbox.clean(true);
        assert!(names(&b.inbox.staging).is_empty());
        assert_eq!(names(&b.dl), ["à moi.partial"]);
    }

    /// Reçoit un dossier jusqu'au milieu du second fichier.
    fn half(b: &Bench) -> Incoming {
        let mut i = b.inbox.begin(offer(1, 3, 9)).unwrap();
        i.entry(dir(&["d"])).unwrap();
        put(&mut i, file(0, &["d", "un"], 3), b"abc");
        i.entry(file(0, &["d", "deux"], 6)).unwrap();
        i.data(b"123").unwrap();
        i
    }

    #[test]
    fn reprise_apres_fermeture() {
        let b = bench();
        half(&b).keep();
        b.inbox.clean(true);
        let mut i = b.inbox.begin(offer(1, 3, 9)).unwrap();
        assert_eq!((i.resume(), i.received()), ((2, 3), 6));
        i.entry(file(0, &["d", "deux"], 6)).unwrap();
        i.data(b"456").unwrap();
        i.file_end(blake3::hash(b"123456").as_bytes()).unwrap();
        i.finish().unwrap();
        assert_eq!(fs::read(b.dl.join("d/deux")).unwrap(), b"123456");
        assert_eq!(names(&b.dl.join("d")), ["deux", "un"]);
        assert!(names(&b.inbox.staging).is_empty());
    }

    #[test]
    fn un_debut_abime_n_est_pas_repris() {
        let b = bench();
        half(&b).keep();
        let root = b.inbox.staging.join(slot("clé"));
        fs::write(root.join("0/d/un"), "abX").unwrap();
        assert_eq!(b.inbox.begin(offer(1, 3, 9)).unwrap().resume(), (0, 0));

        // Abîmé dans le fichier en cours : l'empreinte finale le voit.
        half(&b).keep();
        fs::write(root.join("0/d/deux"), "12X").unwrap();
        let mut i = b.inbox.begin(offer(1, 3, 9)).unwrap();
        assert_eq!(i.resume(), (2, 3));
        i.entry(file(0, &["d", "deux"], 6)).unwrap();
        i.data(b"456").unwrap();
        assert_eq!(i.file_end(blake3::hash(b"123456").as_bytes()), Err(Error::Corrupt));
        drop(i);
        assert!(names(&b.dl).is_empty() && names(&b.inbox.staging).is_empty());
    }

    #[test]
    fn un_debut_trop_vieux_est_efface() {
        let b = bench();
        half(&b).keep();
        let journal = b.inbox.staging.join(slot("clé")).join(JOURNAL);
        let old = SystemTime::now() - KEEP - Duration::from_secs(5);
        File::options().append(true).open(journal).unwrap().set_modified(old).unwrap();
        b.inbox.clean(false);
        assert!(names(&b.inbox.staging).is_empty());
    }
}
