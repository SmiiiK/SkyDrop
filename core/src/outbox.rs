//! Côté envoi : inventaire puis lecture des fichiers, morceau par morceau.

use crate::error::{Error, Result};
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
        many => format!("{} éléments", many.len()),
    }
}

/// Parcourt ce qui a été déposé. Ne lit aucun contenu.
pub fn pack(paths: &[PathBuf]) -> Result<Parcel> {
    let mut p = Parcel {
        offer: Offer { label: label(paths), items: paths.len() as u32, entries: 0, bytes: 0 },
        skipped: 0,
        entries: vec![],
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
    Ok(p)
}

impl Parcel {
    fn add(&mut self, item: u32, name: Vec<String>, path: PathBuf, meta: &Metadata) -> Result<()> {
        if meta.is_file() {
            self.offer.bytes += meta.len();
            let kind = EntryKind::File { size: meta.len(), modified: modified(meta) };
            self.entries.push((Entry { item, path: name, kind }, path));
        } else if meta.is_dir() {
            let unreadable = |_| Error::SourceRead(display(&path));
            let children = fs::read_dir(&path).map_err(unreadable)?;
            self.entries.push((Entry { item, path: name.clone(), kind: EntryKind::Dir }, path.clone()));
            for child in children {
                let child = child.map_err(unreadable)?;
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

    /// Produit tout le flux à envoyer. `emit` renvoie faux pour arrêter.
    pub fn stream(&self, mut emit: impl FnMut(Vec<u8>) -> bool) -> Result<()> {
        for (entry, path) in &self.entries {
            if !emit(encode_json(Kind::Entry, entry)) {
                return Ok(());
            }
            let EntryKind::File { size, modified: before } = entry.kind else { continue };
            let read_error = |_| Error::SourceRead(display(path));
            let mut file = File::open(path).map_err(read_error)?;
            let mut hash = blake3::Hasher::new();
            let mut left = size;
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
            let r = parcel.stream(|_| {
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
