//! Liaison par code à 6 chiffres avec SPAKE2.
//!
//! L'échange a lieu dans une connexion TLS dont les certificats ne sont pas
//! encore connus. SPAKE2 est lié aux deux empreintes et à cette session TLS
//! précise : un intermédiaire, qui aurait forcément d'autres certificats,
//! échoue même s'il relaie tout. Chaque essai ne permet de tester qu'un code.

use crate::error::{Error, Result};
use crate::identity::Fingerprint;
use ring::{hkdf, hmac};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use std::time::{Duration, Instant};

pub const CODE_LIFE: Duration = Duration::from_secs(300);
const MAX_TRIES: u8 = 3;

/// Ce que les deux côtés savent de la connexion en cours.
#[derive(Clone)]
pub struct Channel {
    pub client: Fingerprint,
    pub server: Fingerprint,
    pub exporter: [u8; 32],
}

pub struct Handshake {
    spake: Spake2<Ed25519Group>,
    pub message: Vec<u8>,
    channel: Channel,
    is_client: bool,
}

pub struct Confirm {
    client: hmac::Key,
    server: hmac::Key,
    transcript: Vec<u8>,
}

impl Handshake {
    pub fn start(code: &str, channel: Channel, is_client: bool) -> Self {
        let pw = Password::new(code.as_bytes());
        let a = Identity::new(&[b"skydrop client ".as_slice(), &channel.client].concat());
        let b = Identity::new(&[b"skydrop server ".as_slice(), &channel.server].concat());
        let (spake, message) = if is_client {
            Spake2::<Ed25519Group>::start_a(&pw, &a, &b)
        } else {
            Spake2::<Ed25519Group>::start_b(&pw, &a, &b)
        };
        Handshake { spake, message, channel, is_client }
    }

    /// Clés de confirmation, dérivées du secret commun avec HKDF.
    pub fn finish(self, theirs: &[u8]) -> Result<Confirm> {
        let (a, b) = if self.is_client { (&self.message[..], theirs) } else { (theirs, &self.message[..]) };
        let c = &self.channel;
        let transcript = [&c.client[..], &c.server, &c.exporter, a, b].concat();
        let secret = self.spake.finish(theirs).map_err(|_| Error::Protocol)?;
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &c.exporter).extract(&secret);
        let key = |info: &[u8]| -> Result<hmac::Key> {
            let info = [info];
            let okm = prk.expand(&info, hmac::HMAC_SHA256).map_err(|_| Error::Protocol)?;
            Ok(okm.into())
        };
        Ok(Confirm { client: key(b"skydrop confirm client")?, server: key(b"skydrop confirm server")?, transcript })
    }
}

impl Confirm {
    fn key(&self, client: bool) -> &hmac::Key {
        if client { &self.client } else { &self.server }
    }

    pub fn tag(&self, client: bool) -> Vec<u8> {
        hmac::sign(self.key(client), &self.transcript).as_ref().to_vec()
    }

    /// Comparaison en temps constant (assurée par ring).
    pub fn verify(&self, client: bool, tag: &[u8]) -> Result<()> {
        hmac::verify(self.key(client), &self.transcript, tag).map_err(|_| Error::BadCode)
    }
}

/// Le code affiché. Au bout de trois erreurs il est détruit, et seul un clic
/// sur cet ordinateur peut en créer un autre : impossible d'insister à distance.
#[derive(Default)]
pub struct CodeSlot {
    current: Option<(String, Instant, u8)>,
}

impl CodeSlot {
    pub fn renew(&mut self) {
        let rng = ring::rand::SystemRandom::new();
        // Rejet du haut de l'intervalle, pour que tous les codes soient équiprobables.
        let n = loop {
            let b: [u8; 4] = ring::rand::generate(&rng).expect("aléa du système").expose();
            let n = u32::from_be_bytes(b);
            if n < 4_294_000_000 {
                break n % 1_000_000;
            }
        };
        self.current = Some((format!("{n:06}"), Instant::now(), MAX_TRIES));
    }

    pub fn clear(&mut self) {
        self.current = None;
    }

    pub fn visible(&self) -> Option<&str> {
        self.current.as_ref().filter(|c| c.1.elapsed() < CODE_LIFE).map(|c| c.0.as_str())
    }

    /// Détruit après trois erreurs ?
    pub fn burned(&self) -> bool {
        self.current.is_none()
    }

    /// Consomme un essai avant l'échange, même si l'autre côté raccroche ensuite.
    pub fn take_try(&mut self) -> Result<String> {
        let code = self.visible().ok_or(Error::NoCode)?.to_owned();
        let left = &mut self.current.as_mut().expect("présent").2;
        *left -= 1;
        if *left == 0 {
            self.current = None;
        }
        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(code_a: &str, code_b: &str, ch_a: Channel, ch_b: Channel) -> bool {
        let a = Handshake::start(code_a, ch_a, true);
        let b = Handshake::start(code_b, ch_b, false);
        let (ma, mb) = (a.message.clone(), b.message.clone());
        let (a, b) = (a.finish(&mb).unwrap(), b.finish(&ma).unwrap());
        let one = b.verify(true, &a.tag(true)).is_ok();
        assert_eq!(one, a.verify(false, &b.tag(false)).is_ok());
        assert!(b.verify(false, &a.tag(true)).is_err(), "pas de réflexion possible");
        one
    }

    #[test]
    fn code_et_canal_doivent_correspondre() {
        let ch = Channel { client: [1; 32], server: [2; 32], exporter: [3; 32] };
        assert!(run("123456", "123456", ch.clone(), ch.clone()));
        assert!(!run("123456", "123457", ch.clone(), ch.clone()));
        // Intermédiaire : bon code, mais certificats ou session différents.
        assert!(!run("123456", "123456", ch.clone(), Channel { client: [9; 32], ..ch.clone() }));
        assert!(!run("123456", "123456", ch.clone(), Channel { exporter: [9; 32], ..ch }));
    }

    #[test]
    fn trois_essais_puis_plus_rien() {
        let mut s = CodeSlot::default();
        assert_eq!(s.take_try(), Err(Error::NoCode));
        s.renew();
        assert_eq!(s.visible().unwrap().len(), 6);
        for _ in 0..3 {
            assert!(s.take_try().is_ok());
        }
        assert_eq!(s.take_try(), Err(Error::NoCode));
    }
}
