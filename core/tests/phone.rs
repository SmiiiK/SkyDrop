//! Le téléphone, vu du réseau : de vraies demandes HTTPS, comme un navigateur.

mod common;
use bytes::Bytes;
use common::*;
use http_body_util::{BodyExt, Full};
use hyper::{Request, Response, StatusCode, body::Incoming};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use skydrop_core::{Direction, Error, Lang, Phase};
use std::{fs, io};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, ready};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::time::sleep;

const MO: usize = 1024 * 1024;

#[derive(Debug)]
struct Trusting;

/// Comme quelqu'un qui accepte l'avertissement du navigateur.
#[allow(deprecated)]
mod trusting {
    use super::Trusting;
    use rustls::client::danger::*;
    use rustls::pki_types::*;
    use rustls::*;
    impl ServerCertVerifier for Trusting {
        fn verify_server_cert(&self, _: &CertificateDer, _: &[CertificateDer], _: &ServerName, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, Error> {
            Ok(ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
            unreachable!()
        }
        fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
            crypto::verify_tls13_signature(m, c, d, &crypto::ring::default_provider().signature_verification_algorithms)
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            crypto::ring::default_provider().signature_verification_algorithms.supported_schemes()
        }
    }
    pub fn config() -> ClientConfig {
        ClientConfig::builder_with_provider(crypto::ring::default_provider().into())
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(std::sync::Arc::new(Trusting))
            .with_no_client_auth()
    }
}

#[derive(Clone)]
struct Phone {
    port: u16,
    pass: Arc<Mutex<String>>,
}

type Reply = (StatusCode, Vec<u8>);

impl Phone {
    fn new(c: &Computer) -> Phone {
        Phone { port: c.engine.web_port().unwrap(), pass: Arc::default() }
    }

    async fn paired(c: &Computer) -> Phone {
        let p = Phone::new(c);
        c.engine.show_code(true);
        let code = c.engine.snapshot().code.unwrap();
        assert_eq!(p.pair(&code).await.0, StatusCode::OK);
        p
    }

    async fn connect(&self) -> tokio_rustls::client::TlsStream<TcpStream> {
        let tcp = TcpStream::connect(("127.0.0.1", self.port)).await.unwrap();
        let tls = tokio_rustls::TlsConnector::from(Arc::new(trusting::config()));
        tls.connect("skydrop.local".try_into().unwrap(), tcp).await.unwrap()
    }

    async fn open(&self, r: Request<Full<Bytes>>) -> Response<Incoming> {
        let tls = self.connect().await;
        let (mut send, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls)).await.unwrap();
        tokio::spawn(conn);
        send.send_request(r).await.unwrap()
    }

    fn request(&self, method: &str, path: &str, body: impl Into<Bytes>) -> Request<Full<Bytes>> {
        Request::builder()
            .method(method)
            .uri(path)
            .header("host", "skydrop.local")
            .header("x-skydrop", "fr")
            .header("cookie", format!("autre=1; skydrop={}", self.pass.lock().unwrap()))
            .body(Full::new(body.into()))
            .unwrap()
    }

    async fn call(&self, method: &str, path: &str, body: impl Into<Bytes>) -> Reply {
        let r = self.open(self.request(method, path, body)).await;
        let status = r.status();
        (status, r.into_body().collect().await.unwrap().to_bytes().to_vec())
    }

    async fn pair(&self, code: &str) -> Reply {
        let r = self.open(self.request("POST", "/api/relier", json!({"code": code, "kind": "iPhone"}).to_string())).await;
        if let Some(c) = r.headers().get("set-cookie") {
            let c = c.to_str().unwrap();
            assert!(c.contains("Secure; HttpOnly; SameSite=Strict"));
            *self.pass.lock().unwrap() = c.split(['=', ';']).nth(1).unwrap().to_owned();
        }
        let status = r.status();
        (status, r.into_body().collect().await.unwrap().to_bytes().to_vec())
    }

    async fn state(&self, version: Option<u64>) -> Value {
        let q = version.map_or(String::new(), |v| format!("?version={v}"));
        let (status, body) = self.call("GET", &format!("/api/etat{q}"), "").await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_slice(&body).unwrap()
    }

    /// Garde la page ouverte, comme le vrai téléphone.
    fn stay(&self) -> tokio::task::JoinHandle<()> {
        let me = self.clone();
        tokio::spawn(async move {
            let mut version = None;
            loop {
                version = me.state(version).await["version"].as_u64();
                sleep(Duration::from_millis(50)).await;
            }
        })
    }

    /// Attend que l'état convienne.
    async fn until(&self, ok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..400 {
            let v = self.state(None).await;
            if ok(&v) {
                return v;
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("{}", self.state(None).await)
    }

    async fn announce(&self, key: &str, files: &[(&str, usize)]) -> Reply {
        let files: Vec<_> = files.iter().map(|(n, s)| json!({"name": n, "size": s, "modified": 1_500_000_000_123u64})).collect();
        self.call("POST", "/api/envoi", json!({"key": key, "files": files}).to_string()).await
    }

    async fn put(&self, id: u64, file: u64, offset: u64, data: &[u8]) -> Reply {
        self.call("PUT", &format!("/api/envoi?id={id}&fichier={file}&position={offset}"), data.to_vec()).await
    }

    /// Envoie tout, morceau par morceau, comme la page.
    async fn send_all(&self, key: &str, files: &[(&str, Vec<u8>)]) -> Value {
        let sizes: Vec<_> = files.iter().map(|(n, d)| (*n, d.len())).collect();
        let mut spot = value(self.announce(key, &sizes).await);
        while spot["done"] == false {
            let (f, o) = (spot["file"].as_u64().unwrap(), spot["offset"].as_u64().unwrap());
            let rest = &files[f as usize].1[o as usize..];
            spot = value(self.put(spot["id"].as_u64().unwrap(), f, o, &rest[..rest.len().min(3 * MO)]).await);
        }
        spot
    }
}

fn value((status, body): Reply) -> Value {
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    serde_json::from_slice(&body).unwrap()
}

fn text(r: &Reply) -> String {
    String::from_utf8(r.1.clone()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn relier_un_telephone() {
    let mac = computer("Mac").await;
    let phone = Phone::new(&mac);
    assert_eq!(phone.call("GET", "/", "").await, (StatusCode::OK, b"<!doctype html>".to_vec()));
    assert_eq!(phone.call("GET", "/api/etat", "").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(phone.call("GET", "/index.html", "").await.0, StatusCode::NOT_FOUND);
    // Aucun code affiché : rien à deviner. Trois erreurs : il est détruit.
    assert_eq!(text(&phone.pair("123456").await), Error::NoCode.to_string());
    mac.engine.show_code(true);
    let good = mac.engine.snapshot().code.unwrap();
    let bad = if good == "123456" { "654321" } else { "123456" };
    for _ in 0..3 {
        assert_eq!(text(&phone.pair(bad).await), Error::BadCode.to_string());
    }
    assert_eq!(text(&phone.pair(&good).await), Error::NoCode.to_string());

    let (one, two) = (Phone::paired(&mac).await, Phone::paired(&mac).await);
    assert_ne!(*one.pass.lock().unwrap(), *two.pass.lock().unwrap());
    let s = mac.engine.snapshot();
    let names: Vec<_> = s.devices.iter().map(|d| (d.name.as_str(), d.phone)).collect();
    assert_eq!(names, [("iPhone", true), ("iPhone 2", true)]);
    assert_eq!((s.code, s.pairing), (None, false));
    assert_eq!(one.state(None).await["computer"], "Mac");

    // Un site qui voudrait se faire passer pour la page n'a pas cet en-tête.
    let mut r = one.request("POST", "/api/texte", "x");
    r.headers_mut().remove("x-skydrop");
    assert_eq!(one.open(r).await.status(), StatusCode::NOT_FOUND);

    // Retiré de la liste : la porte se referme aussitôt.
    mac.engine.forget(&mac.id_of("iPhone")).unwrap();
    assert_eq!(one.call("GET", "/api/etat", "").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(one.announce("k", &[("a", 1)]).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(two.state(None).await["computer"], "Mac");
}

#[tokio::test(flavor = "multi_thread")]
async fn adresse_sans_https() {
    let mac = computer("Mac").await;
    let port = mac.engine.web_port().unwrap();
    let mut tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    tcp.write_all(b"GET / HTTP/1.1\r\nHost: skydrop.local:47821\r\n\r\n").await.unwrap();
    let mut answer = String::new();
    tcp.read_to_string(&mut answer).await.unwrap();
    assert!(answer.contains("location: https://skydrop.local:47821/"), "{answer}");
}

#[tokio::test(flavor = "multi_thread")]
async fn presence_du_telephone() {
    let mac = computer("Mac").await;
    let phone = Phone::paired(&mac).await;
    let page = phone.stay();
    mac.online(true).await;
    sleep(Duration::from_secs(5)).await;
    assert!(mac.peer().unwrap().online, "reste allumé tant que la page est ouverte");
    page.abort();
    mac.online(false).await;
    // Page fermée : on le dit, au lieu d'attendre pour rien.
    let mut mac = mac;
    mac.send(vec![mac.file("x", b"x")]);
    assert_eq!(mac.finished().await.error, Some(Error::PageClosed("iPhone".into())));
    assert_eq!(mac.engine.send_text("x").await, Err(Error::PageClosed("iPhone".into())));
}

#[tokio::test(flavor = "multi_thread")]
async fn du_telephone_vers_l_ordinateur() {
    let mut mac = computer("Mac").await;
    let phone = Phone::paired(&mac).await;
    let big = noise(8 * MO + 77);
    let files = [("IMG_1.heic", big.clone()), ("vide.txt", vec![]), ("IMG_1.heic", b"autre".to_vec()), ("../fin?.txt", vec![])];
    phone.send_all("k1", &files).await;
    let t = mac.finished().await;
    assert_eq!((t.phase, t.direction, t.peer.as_str(), t.items), (Phase::Done, Direction::Receive, "iPhone", 4));
    let name = if cfg!(target_os = "macos") { ".._fin?.txt" } else { ".._fin_.txt" };
    assert_eq!(mac.received(), [name, "IMG_1 (1).heic", "IMG_1.heic", "vide.txt"]);
    assert!(fs::read(mac.downloads().join("IMG_1.heic")).unwrap() == big);
    assert_eq!(t.paths.len(), 4);
    let when = fs::metadata(&t.paths[0]).unwrap().modified().unwrap();
    assert_eq!(when.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(), 1_500_000_000);
    mac.assert_staging_empty();
    assert_eq!(phone.state(None).await["transfer"]["phase"], "done");
    assert_eq!(mac.engine.snapshot().busy, None);
    // Un seul fichier vide.
    phone.send_all("k2", &[("rien", vec![])]).await;
    assert_eq!(mac.finished().await.paths.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn envoi_du_telephone_coupe_puis_repris() {
    let mut mac = computer("Mac").await;
    let phone = Phone::paired(&mac).await;
    let data = noise(6 * MO);
    let spot = value(phone.announce("k", &[("film.mov", data.len())]).await);
    let id = spot["id"].as_u64().unwrap();
    value(phone.put(id, 0, 0, &data[..2 * MO]).await);

    // Une demande coupée au milieu : ce qui est arrivé compte quand même.
    {
        let mut tls = phone.connect().await;
        let head = format!(
            "PUT /api/envoi?id={id}&fichier=0&position={} HTTP/1.1\r\nhost: x\r\nx-skydrop: fr\r\ncookie: skydrop={}\r\ncontent-length: {}\r\n\r\n",
            2 * MO, phone.pass.lock().unwrap(), 4 * MO
        );
        tls.write_all(head.as_bytes()).await.unwrap();
        tls.write_all(&data[2 * MO..3 * MO]).await.unwrap();
        tls.flush().await.unwrap();
        mac.until(|t| t.done > 2 * MO as u64).await;
    }
    let t = mac.until(|t| t.phase == Phase::Waiting).await;
    assert!(t.done > 2 * MO as u64);
    assert!(mac.engine.snapshot().busy.is_some(), "la place reste réservée");
    assert_eq!(mac.received(), Vec::<String>::new());

    // La page redemande où elle en est, et finit.
    let done = phone.send_all("k", &[("film.mov", data.clone())]).await;
    assert_eq!(done["id"], id, "même transfert");
    assert_eq!(mac.finished().await.id, id);
    assert!(fs::read(mac.downloads().join("film.mov")).unwrap() == data);

    // Une position fausse n'abîme rien : la bonne est rappelée.
    // Dernière réponse perdue : la page redemande, et rien n'est reçu deux fois.
    assert_eq!(value(phone.announce("k", &[("film.mov", data.len())]).await)["done"], true);
    assert_eq!((mac.received().len(), mac.engine.snapshot().busy), (1, None));

    let id = value(phone.announce("k3", &[("a", 10)]).await)["id"].as_u64().unwrap();
    assert_eq!(value(phone.put(id, 0, 5, b"12345").await)["offset"], 0);
    assert_eq!(phone.put(id, 0, 0, b"beaucoup trop long").await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(mac.finished().await.phase, Phase::Failed);
    mac.assert_staging_empty();
}

#[tokio::test(flavor = "multi_thread")]
async fn annuler_un_envoi_du_telephone() {
    let mut mac = computer("Mac").await;
    let phone = Phone::paired(&mac).await;
    for from_phone in [true, false] {
        let key = format!("k{from_phone}");
        let id = value(phone.announce(&key, &[("a", 100)]).await)["id"].as_u64().unwrap();
        value(phone.put(id, 0, 0, &[7; 50]).await);
        if from_phone {
            phone.call("POST", "/api/annuler", json!({"id": id}).to_string()).await;
        } else {
            mac.engine.cancel(id);
        }
        let t = mac.finished().await;
        assert!(t.cancelled);
        assert_eq!(phone.put(id, 0, 50, &[7; 50]).await.0, StatusCode::GONE);
        // Annulé pour de bon : la page ne peut pas le relancer sans le vouloir.
        assert_eq!(phone.announce(&key, &[("a", 100)]).await.0, StatusCode::GONE);
        let state = phone.state(None).await;
        assert_eq!(state["transfer"]["phase"], "failed");
        // Raconté du point de vue du téléphone, et dans sa langue.
        let why = if from_phone { Error::Cancelled } else { Error::PeerCancelled };
        assert_eq!(state["error"], why.text(Lang::Fr));
        let mut r = phone.request("GET", "/api/etat", "");
        r.headers_mut().insert("x-skydrop", "de-CH".parse().unwrap());
        let r = phone.open(r).await.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(serde_json::from_slice::<Value>(&r).unwrap()["error"], why.text(Lang::En));
        assert_eq!(mac.engine.snapshot().busy, None);
    }
    mac.assert_nothing_left();
}

#[tokio::test(flavor = "multi_thread")]
async fn page_rechargee_pendant_un_envoi() {
    // Les anciens fichiers ne viendront plus : ils ne bloquent pas les suivants.
    let mut mac = computer("Mac").await;
    let phone = Phone::paired(&mac).await;
    value(phone.announce("ancienne", &[("a", 100)]).await);
    assert_eq!(phone.announce("nouvelle", &[("b", 1)]).await.0, StatusCode::CONFLICT);
    mac.until(|t| t.phase == Phase::Waiting).await;
    phone.send_all("nouvelle", &[("b", vec![1])]).await;
    assert_eq!(mac.finished().await.phase, Phase::Failed);
    assert_eq!(mac.finished().await.phase, Phase::Done);
    assert_eq!(mac.received(), ["b"]);
}

/// Télécharge le colis proposé ; rend aussi les en-têtes utiles.
async fn take(phone: &Phone, path: &str, range: Option<&str>) -> (StatusCode, String, Vec<u8>) {
    let mut r = phone.request("GET", path, "");
    // Le gestionnaire de téléchargement n'est pas la page : ni cookie, ni en-tête.
    r.headers_mut().clear();
    r.headers_mut().insert("host", "skydrop.local".parse().unwrap());
    if let Some(range) = range {
        r.headers_mut().insert("range", range.parse().unwrap());
    }
    let r = phone.open(r).await;
    let name = r.headers().get("content-disposition").map(|v| v.to_str().unwrap().to_owned()).unwrap_or_default();
    (r.status(), name, r.into_body().collect().await.map(|b| b.to_bytes().to_vec()).unwrap_or_default())
}

#[tokio::test(flavor = "multi_thread")]
async fn de_l_ordinateur_vers_le_telephone() {
    let mut mac = computer("Mac").await;
    let phone = Phone::paired(&mac).await;
    let _page = phone.stay();
    mac.online(true).await;
    let data = noise(20 * MO);
    mac.send(vec![mac.file("Été.mov", &data)]);
    mac.until(|t| t.phase == Phase::Offered).await;
    let v = phone.until(|v| v["parcel"].is_string()).await;
    let path = v["parcel"].as_str().unwrap().to_owned();
    assert_eq!((&v["transfer"]["phase"], &v["transfer"]["label"]), (&json!("offered"), &json!("Été.mov")));

    // Interrompu : le colis est de nouveau proposé, et peut reprendre au milieu.
    let mut half = phone.open(phone.request("GET", &path, "")).await;
    let _ = half.body_mut().frame().await;
    mac.until(|t| t.phase == Phase::Active).await;
    drop(half);
    mac.until(|t| t.phase == Phase::Offered).await;
    let (status, _, rest) = take(&phone, &path, Some("bytes=1000000-")).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert!(rest == data[1_000_000..]);
    assert_eq!(mac.finished().await.phase, Phase::Done);
    assert_eq!(take(&phone, &path, None).await.0, StatusCode::NOT_FOUND, "l'adresse ne sert plus");

    // Reproposé à la demande du téléphone, sans rien refaire sur l'ordinateur.
    value(phone.call("POST", "/api/encore", "").await);
    let path = phone.until(|v| v["parcel"].is_string()).await["parcel"].as_str().unwrap().to_owned();
    let (_, name, all) = take(&phone, &path, None).await;
    assert!(name.ends_with("filename*=UTF-8''%C3%89t%C3%A9.mov"), "{name}");
    assert!(all == data);
    assert_eq!(mac.finished().await.phase, Phase::Done);

    // Refusé, puis annulé côté ordinateur.
    mac.send(vec![mac.file("non.txt", b"non")]);
    phone.until(|v| v["parcel"].is_string()).await;
    phone.call("POST", "/api/refuser", "").await;
    assert!(mac.finished().await.cancelled);
    let id = mac.send(vec![mac.file("non.txt", b"non")]);
    phone.until(|v| v["parcel"].is_string()).await;
    mac.engine.cancel(id);
    assert!(mac.finished().await.cancelled);
    assert!(phone.state(None).await["parcel"].is_null());
}

#[tokio::test(flavor = "multi_thread")]
async fn plusieurs_fichiers_font_un_zip() {
    let mut mac = computer("Mac").await;
    let phone = Phone::paired(&mac).await;
    let _page = phone.stay();
    mac.online(true).await;
    mac.file("Projet/é/a.txt", b"dedans");
    let big = noise(3 * MO);
    let paths = vec![mac.dir.path().join("Projet"), mac.file("1/x.bin", &big), mac.file("2/x.bin", b"deux")];
    mac.send(paths);
    let v = phone.until(|v| v["parcel"].is_string()).await;
    let (_, name, bytes) = take(&phone, v["parcel"].as_str().unwrap(), None).await;
    assert!(name.contains("3%20%C3%A9l%C3%A9ments.zip"), "{name}");
    assert_eq!(mac.finished().await.phase, Phase::Done);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let mut read = |name: &str| {
        let mut v = vec![];
        std::io::Read::read_to_end(&mut zip.by_name(name).expect(name), &mut v).unwrap();
        v
    };
    assert_eq!(read("Projet/é/a.txt"), b"dedans");
    assert!(read("x.bin") == big);
    assert_eq!(read("x (1).bin"), b"deux");
    // Le système sait aussi l'ouvrir (même outil que l'app Fichiers).
    #[cfg(target_os = "macos")]
    {
        let (file, out) = (mac.file("test.zip", &bytes), mac.dir.path().join("ouvert"));
        let ok = std::process::Command::new("ditto").args(["-x", "-k"]).arg(file).arg(&out).status().unwrap();
        assert!(ok.success());
        assert_eq!(fs::read(out.join("Projet/é/a.txt")).unwrap(), b"dedans");
        assert!(fs::read(out.join("x.bin")).unwrap() == big);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn textes_avec_le_telephone() {
    let mac = computer("Mac").await;
    let phone = Phone::paired(&mac).await;
    let _page = phone.stay();
    mac.online(true).await;
    value(phone.call("POST", "/api/texte", "mot de passe é").await);
    let note = mac.engine.note().unwrap();
    assert_eq!((note.peer.as_str(), mac.engine.note_text(note.id).unwrap().as_str()), ("iPhone", "mot de passe é"));
    assert_eq!(text(&phone.call("POST", "/api/texte", "  ").await), Error::NoText.to_string());
    assert_eq!(text(&phone.call("POST", "/api/texte", vec![b'a'; MO + 1]).await), Error::TextTooLong.to_string());

    mac.engine.send_text("secret").await.unwrap();
    let v = phone.until(|v| v["note"].is_u64()).await;
    // L'état dit seulement qu'il y a un texte, jamais lequel.
    assert!(!v.to_string().contains("secret"));
    let id = v["note"].as_u64().unwrap();
    assert_eq!(phone.call("GET", &format!("/api/texte?id={id}"), "").await.1, b"secret");
    phone.call("POST", "/api/jeter", json!({"id": id}).to_string()).await;
    assert_eq!(phone.call("GET", &format!("/api/texte?id={id}"), "").await.0, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn le_telephone_attend_aussi_son_tour() {
    let (mut mac, pc) = couple().await;
    let phone = Phone::paired(&mac).await;
    let other = Phone::paired(&mac).await;
    let _page = phone.stay();
    let id = value(phone.announce("k", &[("a", 100)]).await)["id"].as_u64().unwrap();
    // Occupé avec un téléphone : ni le PC, ni un autre téléphone ne passent.
    let refused = other.announce("k", &[("b", 1)]).await;
    assert_eq!((refused.0, text(&refused)), (StatusCode::CONFLICT, Error::Busy("iPhone".into()).to_string()));
    assert_eq!(other.state(None).await["busy"], "iPhone");
    assert!(phone.state(None).await["busy"].is_null());
    assert_eq!(other.call("POST", "/api/texte", "x").await.0, StatusCode::CONFLICT);
    let mut pc = pc;
    pc.send(vec![pc.file("pc.txt", b"pc")]);
    assert_eq!(pc.until(|t| t.behind.is_some()).await.behind.as_deref(), Some("iPhone"));
    value(phone.put(id, 0, 0, &[1; 100]).await);
    assert_eq!(mac.finished().await.peer, "iPhone");
    assert_eq!(mac.finished().await.peer, "PC");
    assert_eq!(pc.finished().await.phase, Phase::Done);
    assert_eq!(mac.received(), ["a", "pc.txt"]);
}

/// Suit les paquets TLS un à un et, si on le veut, cesse de lire devant l'au revoir :
/// le seul paquet de 19 octets.
struct Sip {
    tcp: TcpStream,
    header: Vec<u8>,
    left: usize,
    goodbye: bool,
    deaf: bool,
}

impl AsyncRead for Sip {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        if self.deaf && self.goodbye {
            return Poll::Pending;
        }
        let mut one = [0];
        let mut small = ReadBuf::new(&mut one);
        ready!(Pin::new(&mut self.tcp).poll_read(cx, &mut small))?;
        buf.put_slice(small.filled());
        if let [byte] = *small.filled() {
            if self.left > 0 {
                self.left -= 1;
            } else {
                self.header.push(byte);
                if let [_, _, _, high, low] = self.header[..] {
                    self.left = u16::from_be_bytes([high, low]) as usize;
                    self.goodbye = self.left == 19;
                    self.header.clear();
                }
            }
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Sip {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.tcp).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.tcp).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.tcp).poll_shutdown(cx)
    }
}

/// Un navigateur raccroche dès le dernier octet, ou attend que l'ordinateur le
/// fasse. Dans les deux cas il a tout : le colis ne doit pas être reproposé.
#[tokio::test(flavor = "multi_thread")]
async fn raccrocher_apres_le_dernier_octet() {
    let mut mac = computer("Mac").await;
    let phone = Phone::paired(&mac).await;
    let _page = phone.stay();
    mac.online(true).await;
    for wait_for_the_end in [false, true] {
        mac.send(vec![mac.file("a.bin", &[7; 5000])]);
        let path = phone.until(|v| v["parcel"].is_string()).await["parcel"].as_str().unwrap().to_owned();
        let tcp = TcpStream::connect(("127.0.0.1", phone.port)).await.unwrap();
        let tcp = Sip { tcp, header: vec![], left: 0, goodbye: false, deaf: !wait_for_the_end };
        let tls = tokio_rustls::TlsConnector::from(Arc::new(trusting::config()));
        let mut io = tls.connect("skydrop.local".try_into().unwrap(), tcp).await.unwrap();
        io.write_all(format!("GET {path} HTTP/1.1\r\nhost: x\r\n\r\n").as_bytes()).await.unwrap();
        let mut got = vec![];
        while !got.ends_with(&[7; 5000]) {
            assert!(io.read_buf(&mut got).await.unwrap() > 0);
        }
        if wait_for_the_end {
            assert_eq!(io.read_buf(&mut got).await.unwrap(), 0);
        } else {
            // Le temps que tout ce que l'ordinateur ajouterait soit déjà là, sans être lu.
            sleep(Duration::from_millis(300)).await;
        }
        // Sans formule de politesse. S'il reste des octets non lus, Windows et
        // Linux annoncent une coupure ; macOS non, alors on l'imite.
        let tcp = io.into_inner().0.tcp;
        if tcp.try_read(&mut [0; 64]).is_ok_and(|n| n > 0) {
            tcp.set_zero_linger().unwrap();
        }
        drop(tcp);
        mac.until(|t| t.phase == Phase::Active).await;
        let t = mac.until(|t| matches!(t.phase, Phase::Done | Phase::Failed | Phase::Offered)).await;
        assert_eq!(t.phase, Phase::Done, "attendre la fin : {wait_for_the_end}");
    }
}
