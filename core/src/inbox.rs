//! Côté réception : tout est écrit dans un dossier d'attente caché, vérifié,
//! puis déplacé d'un coup dans Téléchargements.

use crate::error::{Error, Result};
use crate::wire::{Entry, EntryKind, Offer};
use crate::{fsx, names};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, UNIX_EPOCH};

const HIDDEN_PREFIX: &str = ".skydrop-";
const HIDDEN_SUFFIX: &str = ".partial";

pub struct Inbox {
    downloads: PathBuf,
    staging: PathBuf,
    next: AtomicU64,
}

impl Inbox {
    pub fn new(downloads: PathBuf, data_dir: &Path) -> Self {
        Inbox { downloads, staging: data_dir.join("incoming"), next: AtomicU64::new(0) }
    }

    /// Efface ce qu'une coupure de courant ou un arrêt brutal aurait laissé.
    pub fn clean(&self) {
        let _ = fs::remove_dir_all(&self.staging);
        for e in fs::read_dir(&self.downloads).into_iter().flatten().flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(HIDDEN_PREFIX) && name.ends_with(HIDDEN_SUFFIX) {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }

    pub fn begin(&self, offer: Offer) -> Result<Incoming> {
        fs::create_dir_all(&self.downloads).map_err(Error::write)?;
        // Sur Mac, l'espace « libre » annoncé oublie ce que le système peut
        // purger : on y laisse l'écriture elle-même signaler un disque plein.
        #[cfg(windows)]
        if fs4::available_space(&self.downloads).is_ok_and(|free| free < offer.bytes) {
            return Err(Error::DiskFull);
        }
        fs::create_dir_all(&self.staging).map_err(Error::write)?;
        let n = self.next.fetch_add(1, Relaxed);
        let root = if fsx::same_volume(&self.staging, &self.downloads) {
            self.staging.join(n.to_string())
        } else {
            self.downloads.join(format!("{HIDDEN_PREFIX}{n}{HIDDEN_SUFFIX}"))
        };
        fs::create_dir(&root).map_err(Error::write)?;
        fsx::hide(&root);
        // Chemin complet : lève aussi la limite de 260 caractères de Windows.
        let root = fs::canonicalize(&root).map_err(Error::write)?;
        Ok(Incoming {
            root: Staging(root),
            downloads: self.downloads.clone(),
            offer,
            seen: 0,
            received: 0,
            dirs: HashMap::new(),
            tops: vec![],
            files: vec![],
            current: None,
        })
    }
}

/// Dossier d'attente, effacé quoi qu'il arrive.
struct Staging(PathBuf);

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Top {
    path: PathBuf,
    name: String,
    is_dir: bool,
}

struct Current {
    file: File,
    hash: blake3::Hasher,
    left: u64,
    modified: Option<u64>,
}

pub struct Incoming {
    // `current` avant `root` : le fichier doit être fermé avant l'effacement.
    current: Option<Current>,
    root: Staging,
    downloads: PathBuf,
    offer: Offer,
    seen: u64,
    received: u64,
    dirs: HashMap<(u32, Vec<String>), PathBuf>,
    tops: Vec<Top>,
    files: Vec<PathBuf>,
}

impl Incoming {
    pub fn entry(&mut self, e: Entry) -> Result<()> {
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
            let dir = self.root.0.join(e.item.to_string());
            fs::create_dir(&dir).map_err(Error::write)?;
            dir
        } else {
            self.dirs.get(&(e.item, parents.to_vec())).ok_or(Error::Protocol)?.clone()
        };

        // Deux noms distincts là-bas peuvent se confondre ici (a.txt et A.txt).
        let mut n = 0;
        let (path, file) = loop {
            let path = parent.join(names::numbered(&name, n, is_dir));
            let made = if is_dir {
                fs::create_dir(&path).map(|()| None)
            } else {
                OpenOptions::new().write(true).create_new(true).open(&path).map(Some)
            };
            match made {
                Ok(f) => break (path, f),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(Error::write(e)),
            }
        };

        if parents.is_empty() {
            self.tops.push(Top { path: path.clone(), name, is_dir });
        }
        match (e.kind, file) {
            (EntryKind::File { size, modified }, Some(file)) => {
                self.files.push(path);
                self.current = Some(Current { file, hash: blake3::Hasher::new(), left: size, modified });
            }
            _ => {
                self.dirs.insert((e.item, e.path), path);
            }
        }
        Ok(())
    }

    pub fn data(&mut self, bytes: &[u8]) -> Result<()> {
        let c = self.current.as_mut().ok_or(Error::Protocol)?;
        self.received += bytes.len() as u64;
        c.left = c.left.checked_sub(bytes.len() as u64).ok_or(Error::Protocol)?;
        if self.received > self.offer.bytes {
            return Err(Error::Protocol);
        }
        c.hash.update(bytes);
        c.file.write_all(bytes).map_err(Error::write)
    }

    pub fn file_end(&mut self, expected: &[u8]) -> Result<()> {
        let c = self.current.take().ok_or(Error::Protocol)?;
        let expected: [u8; 32] = expected.try_into().map_err(|_| Error::Protocol)?;
        if c.left != 0 || c.hash.finalize() != blake3::Hash::from(expected) {
            return Err(Error::Corrupt);
        }
        if let Some(t) = c.modified.and_then(|s| UNIX_EPOCH.checked_add(Duration::from_secs(s))) {
            let _ = c.file.set_modified(t);
        }
        Ok(())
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
        Offer { label: "x".into(), items, entries, bytes }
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
        b.inbox.clean();
        assert!(!b.inbox.staging.exists());
        assert_eq!(names(&b.dl), ["à moi.partial"]);
    }
}
