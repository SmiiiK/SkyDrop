//! Côté envoi : inventaire puis lecture des fichiers, morceau par morceau.

use crate::error::{Error, Result};
use crate::lang::Lang;
use crate::wire::{CHUNK, Entry, EntryKind, Kind, Offer, encode, encode_json};
use std::fs::{self, File, Metadata};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub struct Parcel {
    pub offer: Offer,
    /// Raccourcis présents dans les dossiers, qui ne sont pas envoyés.
    pub skipped: u32,
    entries: Vec<(Entry, PathBuf)>,
    print: blake3::Hasher,
}

/// Endroit où reprendre : éléments déjà complets, puis octets du suivant.
#[derive(Clone, Copy, Default)]
pub struct Start {
    pub entries: u64,
    pub offset: u64,
}

fn modified(m: &Metadata) -> Option<u64> {
    Some(m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

fn display(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

pub fn label(paths: &[PathBuf]) -> String {
    match paths {
        [one] => display(one),
        many => Lang::current().items(many.len()),
    }
}

/// Parcourt ce qui a été déposé. Ne lit aucun contenu.
pub fn pack(paths: &[PathBuf]) -> Result<Parcel> {
    let mut p = Parcel {
        offer: Offer { label: label(paths), items: paths.len() as u32, entries: 0, bytes: 0, key: String::new(), resume: false },
        skipped: 0,
        entries: vec![],
        print: blake3::Hasher::new(),
    };
    for (item, path) in paths.iter().enumerate() {
        // Un raccourci déposé directement est suivi : c'est ce qu'on a voulu envoyer.
        let meta = fs::metadata(path).map_err(|_| Error::SourceRead(display(path)))?;
        p.add(item as u32, vec![display(path)], path.clone(), &meta)?;
    }
    if p.entries.is_empty() {
        return Err(Error::Nothing);
    }
    p.offer.entries = p.entries.len() as u64;
    p.offer.key = p.print.finalize().to_hex().to_string();
    Ok(p)
}

impl Parcel {
    fn add(&mut self, item: u32, name: Vec<String>, path: PathBuf, meta: &Metadata) -> Result<()> {
        // Même fichier, même taille, même date à la nanoseconde : même envoi.
        let date = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        let print = format!("{item}\0{name:?}\0{path:?}\0{}\0{}\0{date}\n", meta.is_dir(), meta.len());
        if meta.is_file() {
            self.print.update(print.as_bytes());
            self.offer.bytes += meta.len();
            let kind = EntryKind::File { size: meta.len(), modified: modified(meta) };
            self.entries.push((Entry { item, path: name, kind }, path));
        } else if meta.is_dir() {
            let unreadable = |_| Error::SourceRead(display(&path));
            self.print.update(format!("{item}\0{name:?}\0{path:?}\n").as_bytes());
            let children: std::io::Result<Vec<_>> = fs::read_dir(&path).map_err(unreadable)?.collect();
            let mut children = children.map_err(unreadable)?;
            // Toujours le même ordre, sans quoi une reprise serait impossible.
            children.sort_by_key(|c| c.file_name());
            self.entries.push((Entry { item, path: name.clone(), kind: EntryKind::Dir }, path.clone()));
            for child in children {
                let file_name = child.file_name().to_string_lossy().into_owned();
                if file_name == ".DS_Store" {
                    continue;
                }
                let meta = child.metadata().map_err(|_| Error::SourceRead(file_name.clone()))?;
                let mut name = name.clone();
                name.push(file_name);
                self.add(item, name, child.path(), &meta)?;
            }
        } else {
            self.skipped += 1;
        }
        Ok(())
    }

    /// Taille du fichier, si le colis n'en contient qu'un.
    pub fn single_file(&self) -> Option<u64> {
        match &self.entries[..] {
            [(Entry { kind: EntryKind::File { size, .. }, .. }, _)] => Some(*size),
            _ => None,
        }
    }

    /// Octets déjà arrivés quand on reprend à `start`.
    pub fn bytes_before(&self, start: Start) -> u64 {
        let size = |(e, _): &(Entry, PathBuf)| match e.kind {
            EntryKind::File { size, .. } => size,
            EntryKind::Dir => 0,
        };
        self.entries.iter().take(start.entries as usize).map(size).sum::<u64>() + start.offset
    }

    /// Produit le flux à envoyer depuis `start`. `emit` renvoie faux pour arrêter.
    pub fn stream(&self, start: Start, mut emit: impl FnMut(Vec<u8>) -> bool) -> Result<()> {
        let mut offset = start.offset;
        for (entry, path) in self.entries.iter().skip(start.entries as usize) {
            if !emit(encode_json(Kind::Entry, entry)) {
                return Ok(());
            }
            let EntryKind::File { size, modified: before } = entry.kind else { continue };
            let read_error = |_| Error::SourceRead(display(path));
            let mut file = File::open(path).map_err(read_error)?;
            let mut hash = blake3::Hasher::new();
            // Reprise : le début est relu sans être renvoyé, pour que l'empreinte
            // finale couvre toujours le fichier entier.
            let mut known = std::mem::take(&mut offset).min(size);
            let mut left = size - known;
            let mut buf = vec![0; if known > 0 { 1024 * 1024 } else { 0 }];
            let mut turn = 0;
            while known > 0 {
                let n = known.min(buf.len() as u64) as usize;
                file.read_exact(&mut buf[..n]).map_err(|_| Error::SourceChanged(display(path)))?;
                hash.update(&buf[..n]);
                known -= n as u64;
                turn += 1;
                // Signale qu'on est là, et s'arrête si plus personne n'écoute.
                if turn % 64 == 0 && !emit(encode(Kind::Beat, &[])) {
                    return Ok(());
                }
            }
            drop(buf);
            while left > 0 {
                let n = left.min(CHUNK as u64) as usize;
                // L'en-tête est écrit directement devant les données : aucune copie.
                let mut frame = vec![0; 5 + n];
                frame[0] = Kind::Data as u8;
                frame[1..5].copy_from_slice(&(n as u32).to_be_bytes());
                file.read_exact(&mut frame[5..]).map_err(|e| match e.kind() {
                    std::io::ErrorKind::UnexpectedEof => Error::SourceChanged(display(path)),
                    _ => Error::SourceRead(display(path)),
                })?;
                hash.update(&frame[5..]);
                left -= n as u64;
                if !emit(frame) {
                    return Ok(());
                }
            }
            let now = file.metadata().map_err(read_error)?;
            if now.len() != size || modified(&now) != before {
                return Err(Error::SourceChanged(display(path)));
            }
            if !emit(encode(Kind::FileEnd, hash.finalize().as_bytes())) {
                return Ok(());
            }
        }
        emit(encode(Kind::End, &[]));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_fichier_modifie_pendant_l_envoi_est_refuse() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("journal.log");
        for grow in [true, false] {
            fs::write(&path, vec![7; CHUNK * 3]).unwrap();
            let parcel = pack(std::slice::from_ref(&path)).unwrap();
            let mut n = 0;
            let r = parcel.stream(Start::default(), |_| {
                n += 1;
                if n == 2 {
                    let f = fs::OpenOptions::new().write(true).open(&path).unwrap();
                    f.set_len((CHUNK * if grow { 4 } else { 1 }) as u64).unwrap();
                }
                true
            });
            assert_eq!(r, Err(Error::SourceChanged("journal.log".into())));
        }
    }

    #[test]
    fn rien_ou_introuvable() {
        assert!(matches!(pack(&[]), Err(Error::Nothing)));
        assert!(matches!(pack(&["/nulle/part".into()]), Err(Error::SourceRead(_))));
    }
}
