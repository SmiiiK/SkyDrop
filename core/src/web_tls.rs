//! Le certificat de la page du téléphone. Distinct de l'identité de
//! l'ordinateur : le navigateur ne le voit que pour chiffrer.

use crate::fsx::write_private;
use rcgen::{CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, KeyPair, KeyUsagePurpose};
use rustls::ServerConfig;
use rustls::pki_types::PrivatePkcs8KeyDer;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use std::{fs, io, path::Path};

/// Les iPhone refusent tout certificat valable plus de 825 jours.
const LIFE: Duration = Duration::from_secs(800 * 24 * 3600);
const DAY: Duration = Duration::from_secs(24 * 3600);

#[derive(Serialize, Deserialize)]
struct Stored {
    cert: Vec<u8>,
    key: Vec<u8>,
    until: SystemTime,
}

fn make() -> Result<Stored, rcgen::Error> {
    // Un nom est obligatoire. On ouvre la page par son adresse, qui peut changer.
    let mut p = CertificateParams::new(vec!["skydrop.local".to_owned()])?;
    p.distinguished_name = DistinguishedName::new();
    p.distinguished_name.push(DnType::CommonName, "SkyDrop");
    p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let now = SystemTime::now();
    let until = now + LIFE;
    // Un téléphone dont l'horloge retarde un peu doit l'accepter aussi.
    (p.not_before, p.not_after) = ((now - DAY).into(), until.into());
    let key = KeyPair::generate()?;
    let cert = p.self_signed(&key)?;
    Ok(Stored { cert: cert.der().to_vec(), key: key.serialize_der(), until })
}

/// Gardé d'une fois sur l'autre, sinon le navigateur avertirait à chaque lancement.
fn load_or_make(dir: &Path) -> io::Result<Stored> {
    let path = dir.join("web.json");
    let kept = fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Stored>(&b).ok());
    if let Some(s) = kept.filter(|s| s.until > SystemTime::now() + 7 * DAY) {
        return Ok(s);
    }
    let s = make().map_err(io::Error::other)?;
    write_private(&path, &serde_json::to_vec(&s)?)?;
    Ok(s)
}

#[allow(deprecated)] // Même choix que dans `tls`.
pub fn server(dir: &Path) -> io::Result<Arc<ServerConfig>> {
    let s = load_or_make(dir)?;
    let mut c = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .with_no_client_auth()
        .with_single_cert(vec![s.cert.into()], PrivatePkcs8KeyDer::from(s.key).into())
        .map_err(io::Error::other)?;
    c.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_certificat_est_garde_puis_renouvele() {
        let dir = tempfile::tempdir().unwrap();
        let one = load_or_make(dir.path()).unwrap();
        assert_eq!(load_or_make(dir.path()).unwrap().cert, one.cert);
        let old = Stored { until: SystemTime::now(), ..one };
        write_private(&dir.path().join("web.json"), &serde_json::to_vec(&old).unwrap()).unwrap();
        assert_ne!(load_or_make(dir.path()).unwrap().cert, old.cert);
        server(dir.path()).unwrap();
    }
}
