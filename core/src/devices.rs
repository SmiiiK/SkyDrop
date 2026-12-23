//! La liste des appareils reliés, gardée sur le disque.

use crate::error::{Error, Result};
use crate::fsx::write_private;
use crate::identity::{Fingerprint, hex};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::{fs, path::Path};

/// Au-delà, on ne vise plus le bon appareil d'un coup d'œil.
pub const MAX_DEVICES: usize = 4;

const FILE: &str = "devices.json";
/// Jusqu'à la version 0.2, un seul ordinateur était retenu, dans ce fichier.
const OLD_FILE: &str = "peer.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Link {
    Computer {
        fingerprint: Fingerprint,
        /// Dernière adresse qui a fonctionné.
        last_addr: Option<SocketAddr>,
        /// Adresse saisie à la main.
        manual: Option<SocketAddr>,
    },
    /// Empreinte du laissez-passer remis à son navigateur.
    Phone { pass: Fingerprint },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub link: Link,
}

impl Device {
    pub fn computer(name: String, fingerprint: Fingerprint, last_addr: Option<SocketAddr>, manual: Option<SocketAddr>) -> Self {
        Device { id: hex(&fingerprint[..8]), name, link: Link::Computer { fingerprint, last_addr, manual } }
    }

    pub fn is_phone(&self) -> bool {
        matches!(self.link, Link::Phone { .. })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Book {
    /// L'appareil à qui on envoie. Ne change que sur un geste de l'utilisateur.
    pub selected: Option<String>,
    pub devices: Vec<Device>,
}

#[derive(Deserialize)]
struct OldPeer {
    name: String,
    fingerprint: Fingerprint,
    last_addr: Option<SocketAddr>,
    manual: Option<SocketAddr>,
}

impl Book {
    pub fn load(dir: &Path) -> Self {
        if let Some(book) = fs::read(dir.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
            return book;
        }
        let mut book = Book::default();
        let old = fs::read(dir.join(OLD_FILE)).ok().and_then(|b| serde_json::from_slice::<OldPeer>(&b).ok());
        if let Some(p) = old {
            let device = Device::computer(p.name, p.fingerprint, p.last_addr, p.manual);
            book.selected = Some(device.id.clone());
            book.devices.push(device);
            if book.save(dir).is_ok() {
                let _ = fs::remove_file(dir.join(OLD_FILE));
            }
        }
        book
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let json = serde_json::to_vec(self).expect("sérialisable");
        write_private(&dir.join(FILE), &json).map_err(Error::write)
    }

    pub fn get(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Device> {
        self.devices.iter_mut().find(|d| d.id == id)
    }

    pub fn by_fingerprint(&self, wanted: &Fingerprint) -> Option<&Device> {
        self.devices.iter().find(|d| matches!(&d.link, Link::Computer { fingerprint, .. } if fingerprint == wanted))
    }

    pub fn by_pass(&self, wanted: &Fingerprint) -> Option<&Device> {
        self.devices.iter().find(|d| matches!(&d.link, Link::Phone { pass } if pass == wanted))
    }

    pub fn is_full(&self) -> bool {
        self.devices.len() >= MAX_DEVICES
    }

    /// Ajoute un appareil, ou remplace celui qu'on relie à nouveau.
    pub fn add(&mut self, device: Device) -> Result<()> {
        match self.devices.iter().position(|d| d.id == device.id) {
            Some(i) => self.devices[i] = device,
            None if self.is_full() => return Err(Error::ListFull),
            None => self.devices.push(device),
        }
        Ok(())
    }

    /// Retire un appareil. S'il était choisi, le premier restant le devient.
    pub fn remove(&mut self, id: &str) {
        self.devices.retain(|d| d.id != id);
        if self.selected.as_deref() == Some(id) {
            self.selected = self.devices.first().map(|d| d.id.clone());
        }
    }

    /// Deux iPhone ne peuvent pas porter le même nom dans la liste.
    pub fn free_name(&self, wanted: &str) -> String {
        let taken = |name: &str| self.devices.iter().any(|d| d.name == name);
        (1..)
            .map(|n| if n == 1 { wanted.to_owned() } else { format!("{wanted} {n}") })
            .find(|name| !taken(name))
            .expect("il reste toujours un nom")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn computer(n: u8) -> Device {
        Device::computer(format!("PC {n}"), [n; 32], None, None)
    }

    #[test]
    fn l_ancienne_liaison_est_reprise() {
        let dir = tempfile::tempdir().unwrap();
        let old = serde_json::json!({
            "name": "PC du bureau", "fingerprint": vec![7u8; 32], "last_addr": "192.168.1.20:47820", "manual": null
        });
        fs::write(dir.path().join(OLD_FILE), old.to_string()).unwrap();
        let book = Book::load(dir.path());
        assert_eq!(book.devices.len(), 1);
        assert_eq!(book.selected, Some(book.devices[0].id.clone()));
        let Link::Computer { fingerprint, last_addr, .. } = &book.devices[0].link else { panic!() };
        assert_eq!((*fingerprint, last_addr.unwrap().to_string()), ([7; 32], "192.168.1.20:47820".into()));
        // Et une seule fois : un appareil retiré ne revient pas.
        assert!(!dir.path().join(OLD_FILE).exists());
        assert_eq!(Book::load(dir.path()), book);
        let mut empty = book;
        empty.remove(&empty.devices[0].id.clone());
        empty.save(dir.path()).unwrap();
        assert_eq!(Book::load(dir.path()), Book::default());
    }

    #[test]
    fn quatre_au_plus() {
        let mut book = Book::default();
        for n in 1..=4 {
            book.add(computer(n)).unwrap();
        }
        assert_eq!(book.add(computer(5)), Err(Error::ListFull));
        // Relier à nouveau un appareil connu reste possible.
        book.add(Device { name: "Renommé".into(), ..computer(2) }).unwrap();
        assert_eq!((book.devices.len(), book.devices[1].name.as_str()), (4, "Renommé"));
        book.selected = Some(book.devices[1].id.clone());
        book.remove(&computer(2).id);
        assert_eq!(book.selected, Some(computer(1).id));
    }

    #[test]
    fn noms_distincts() {
        let mut book = Book::default();
        for n in 1..=2 {
            let name = book.free_name("iPhone");
            book.add(Device { id: n.to_string(), name, link: Link::Phone { pass: [n; 32] } }).unwrap();
        }
        assert_eq!(book.devices[1].name, "iPhone 2");
    }
}
