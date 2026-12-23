//! TLS 1.3 mutuel avec rustls. Pas d'autorité de certification : chaque côté
//! présente son certificat et on compare son empreinte à celle retenue lors de
//! la liaison.

use crate::identity::{Fingerprint, Identity, fingerprint};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms, ring, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, DistinguishedName, Error, ServerConfig,
    SignatureScheme,
};
use std::sync::Arc;

const ALPN: &[u8] = b"skydrop/1";

/// Vérifie que l'autre côté possède bien la clé de son certificat et, si une
/// empreinte est attendue, que c'est exactement ce certificat.
///
/// Sans empreinte attendue, la connexion ne donne aucun droit : l'appelant doit
/// contrôler l'empreinte lui-même (serveur) ou passer par SPAKE2 (liaison).
#[derive(Debug)]
struct Pinned {
    expected: Option<Fingerprint>,
    algs: WebPkiSupportedAlgorithms,
}

impl Pinned {
    fn check(&self, cert: &CertificateDer) -> Result<(), Error> {
        match self.expected {
            Some(e) if e != fingerprint(cert) => {
                Err(CertificateError::ApplicationVerificationFailure.into())
            }
            _ => Ok(()),
        }
    }
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.check(cert).map(|()| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.3 obligatoire".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}

impl ClientCertVerifier for Pinned {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        self.check(cert).map(|()| ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.3 obligatoire".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}

// `ring` est déconseillé par rustls faute d'algorithmes post-quantiques. On le
// garde : il se compile sous Windows sans outil supplémentaire, et le reste de
// TLS 1.3 est identique.
#[allow(deprecated)]
fn parts(id: &Identity) -> (Arc<CryptoProvider>, CertificateDer<'static>, PrivatePkcs8KeyDer<'static>) {
    (Arc::new(ring::default_provider()), id.cert.clone().into(), id.key.clone().into())
}

fn pinned(p: &CryptoProvider, expected: Option<Fingerprint>) -> Arc<Pinned> {
    Arc::new(Pinned { expected, algs: p.signature_verification_algorithms })
}

pub fn server(id: &Identity) -> Result<Arc<ServerConfig>, Error> {
    let (provider, cert, key) = parts(id);
    let verifier = pinned(&provider, None);
    let mut c = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![cert], key.into())?;
    c.alpn_protocols = vec![ALPN.to_vec()];
    c.send_tls13_tickets = 0;
    Ok(Arc::new(c))
}

pub fn client(id: &Identity, expected: Option<Fingerprint>) -> Result<Arc<ClientConfig>, Error> {
    let (provider, cert, key) = parts(id);
    let verifier = pinned(&provider, expected);
    let mut c = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(vec![cert], key.into())?;
    c.alpn_protocols = vec![ALPN.to_vec()];
    c.resumption = rustls::client::Resumption::disabled();
    Ok(Arc::new(c))
}

pub fn server_name() -> ServerName<'static> {
    ServerName::try_from("skydrop").expect("nom valide")
}
