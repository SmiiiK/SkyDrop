//! Identité de cet ordinateur (certificat auto-signé) et ordinateur relié.

use crate::fsx::write_private;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

pub type Fingerprint = [u8; 32];

pub fn fingerprint(cert_der: &[u8]) -> Fingerprint {
    let d = ring::digest::digest(&ring::digest::SHA256, cert_der);
    d.as_ref().try_into().expect("SHA-256 fait 32 octets")
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Serialize, Deserialize)]
struct Stored {
    cert: Vec<u8>,
    key: Vec<u8>,
}

pub struct Identity {
    pub cert: Vec<u8>,
    pub key: Vec<u8>,
    pub fingerprint: Fingerprint,
}

impl Identity {
    pub fn load_or_create(dir: &Path) -> io::Result<Self> {
        let path = dir.join("identity.json");
        let stored = fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Stored>(&b).ok());
        let s = match stored {
            Some(s) => s,
            None => {
                let made = rcgen::generate_simple_self_signed(vec!["skydrop".to_owned()])
                    .map_err(io::Error::other)?;
                let s = Stored { cert: made.cert.der().to_vec(), key: made.signing_key.serialize_der() };
                write_private(&path, &serde_json::to_vec(&s)?)?;
                s
            }
        };
        Ok(Identity { fingerprint: fingerprint(&s.cert), cert: s.cert, key: s.key })
    }

    pub fn id(&self) -> String {
        hex(&self.fingerprint[..8])
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Peer {
    pub name: String,
    pub fingerprint: Fingerprint,
    /// Dernière adresse qui a fonctionné.
    pub last_addr: Option<std::net::SocketAddr>,
    /// Adresse saisie à la main.
    pub manual: Option<std::net::SocketAddr>,
}

impl Peer {
    pub fn load(dir: &Path) -> Option<Self> {
        serde_json::from_slice(&fs::read(dir.join("peer.json")).ok()?).ok()
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        write_private(&dir.join("peer.json"), &serde_json::to_vec(self)?)
    }

    pub fn delete(dir: &Path) {
        let _ = fs::remove_file(dir.join("peer.json"));
    }

    pub fn id(&self) -> String {
        hex(&self.fingerprint[..8])
    }
}
