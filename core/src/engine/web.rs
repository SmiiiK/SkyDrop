//! La page du téléphone, servie par cet ordinateur en HTTPS.
//!
//! Le certificat n'est signé par personne : le navigateur avertit la première
//! fois, puis s'en souvient. Rien ne passe par Internet.

use super::phone::{Announce, Pull};
use super::*;
use crate::lang::Lang;
use crate::web_tls;
use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full, Limited, StreamBody};
use hyper::body::{Body, Frame, Incoming as Received};
use hyper::header::{self, HeaderValue};
use hyper::service::service_fn;
use hyper::{Method, Request as HttpRequest, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::convert::Infallible;
use std::io;

pub const WEB_PORT: u16 = 47821;
const COOKIE: &str = "skydrop";
/// Le temps laissé au navigateur pour raccrocher de lui-même après un colis.
const FAREWELL: Duration = Duration::from_secs(3);
/// La page redemande son état sans arrêt ; sans nouvelle, on la fait patienter.
const HOLD_POLL: Duration = Duration::from_secs(10);
const MAX_LIST: usize = 4 * 1024 * 1024;

/// Donne les fichiers de la page, avec leur type.
pub type Assets = Arc<dyn Fn(&str) -> Option<(Vec<u8>, String)> + Send + Sync>;

type Answer = Response<BoxBody<Bytes, io::Error>>;

/// Attend que l'autre côté raccroche. Faux si la connexion a été coupée.
async fn hung_up(io: &mut (impl tokio::io::AsyncRead + Unpin)) -> bool {
    let mut rest = [0; 64];
    loop {
        match tokio::io::AsyncReadExt::read(io, &mut rest).await {
            Ok(0) => return true,
            Ok(_) => {}
            // Raccrocher sans la formule de politesse de TLS est courant.
            Err(e) => return e.kind() == io::ErrorKind::UnexpectedEof,
        }
    }
}

fn full(status: StatusCode, kind: &str, body: impl Into<Bytes>) -> Answer {
    let mut r = Response::new(Full::new(body.into()).map_err(|e: Infallible| match e {}).boxed());
    *r.status_mut() = status;
    let kind = HeaderValue::from_str(kind).unwrap_or(HeaderValue::from_static("application/octet-stream"));
    r.headers_mut().insert(header::CONTENT_TYPE, kind);
    r
}

fn json(value: &impl Serialize) -> Answer {
    full(StatusCode::OK, "application/json", serde_json::to_vec(value).expect("sérialisable"))
}

fn failure(e: &Error, lang: Lang) -> Answer {
    let status = match e {
        Error::NotPaired => StatusCode::UNAUTHORIZED,
        Error::Busy(_) => StatusCode::CONFLICT,
        Error::Cancelled | Error::PeerCancelled => StatusCode::GONE,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    full(status, "text/plain; charset=utf-8", e.text(lang))
}

fn answer(result: Result<Answer>, lang: Lang) -> Answer {
    result.unwrap_or_else(|e| failure(&e, lang))
}

/// Ce que la page affiche.
#[derive(Serialize)]
struct View {
    version: u64,
    computer: String,
    /// Autre appareil avec qui un transfert est en cours.
    busy: Option<String>,
    transfer: Option<Transfer>,
    /// Pourquoi il a échoué, vu du téléphone et dans sa langue.
    error: Option<String>,
    /// Adresse du colis à prendre.
    parcel: Option<String>,
    note: Option<u64>,
}

#[derive(serde::Deserialize)]
struct PairForm {
    code: String,
    kind: String,
}

#[derive(serde::Deserialize)]
struct Id {
    id: u64,
}

impl Engine {
    /// Ouvre la page. Sans port libre, SkyDrop marche quand même entre ordinateurs.
    pub(super) fn start_web(&self) -> Option<u16> {
        let web = self.0.cfg.web.as_ref()?;
        let listener = (0..4)
            .find_map(|n| listen(self.0.cfg.bind, web.port.checked_add(n).filter(|_| web.port > 0)?).ok())
            .or_else(|| listen(self.0.cfg.bind, 0).ok())?;
        let port = listener.local_addr().ok()?.port();
        let acceptor = TlsAcceptor::from(web_tls::server(&self.0.cfg.data_dir).ok()?);
        tokio::spawn(self.clone().web_loop(listener, acceptor));
        Some(port)
    }

    async fn web_loop(self, listener: TcpListener, acceptor: TlsAcceptor) {
        let slots = Arc::new(Semaphore::new(64));
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                sleep(Duration::from_millis(200)).await;
                continue;
            };
            let Ok(slot) = slots.clone().try_acquire_owned() else { continue };
            let (e, acceptor) = (self.clone(), acceptor.clone());
            tokio::spawn(async move {
                let _slot = slot;
                let _ = tcp.set_nodelay(true);
                let mut first = [0];
                match timeout(HANDSHAKE, tcp.peek(&mut first)).await {
                    // Une connexion chiffrée commence toujours par cet octet.
                    Ok(Ok(1)) if first[0] == 0x16 => {
                        if let Ok(Ok(conn)) = timeout(HANDSHAKE, acceptor.accept(tcp)).await {
                            e.web_connection(conn).await;
                        }
                    }
                    // Adresse tapée sans « https » : on y renvoie, sans rien servir d'autre.
                    Ok(Ok(1)) => {
                        let http = service_fn(|r| async move { Ok::<_, Infallible>(to_https(&r)) });
                        let serve = server().serve_connection(TokioIo::new(tcp), http);
                        let _ = timeout(HANDSHAKE, serve).await;
                    }
                    _ => {}
                }
            });
        }
    }

    async fn web_connection<S>(&self, conn: S)
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    {
        let pull: Arc<Mutex<Option<Pull>>> = Arc::default();
        let service = service_fn(|request| {
            let (e, pull) = (self.clone(), pull.clone());
            async move { Ok::<_, Infallible>(secured(e.route(request, &pull).await)) }
        });
        let parts = server().serve_connection(TokioIo::new(conn), service).without_shutdown().await;
        let pull = lock(&pull).take();
        let Ok(parts) = parts else { return };
        let mut io = parts.io.into_inner();
        // Le navigateur ne raccroche qu'une fois tout reçu : c'est le seul accusé
        // de réception qu'un simple téléchargement peut donner. On le laisse faire
        // le premier : un au revoir resté non lu passerait pour une coupure.
        let mut end = None;
        if pull.is_some() {
            end = timeout(FAREWELL, hung_up(&mut io)).await.ok();
        }
        if end.is_none() && let Ok(Ok(())) = timeout(HANDSHAKE, io.shutdown()).await && pull.is_some() {
            end = timeout(Duration::from_secs(30), hung_up(&mut io)).await.ok();
        }
        if let (Some(pull), Some(true)) = (pull, end) {
            pull.closed_cleanly().await;
        }
    }

    async fn route(&self, request: HttpRequest<Received>, pull: &Mutex<Option<Pull>>) -> Answer {
        let path = request.uri().path().to_owned();
        let method = request.method().clone();
        if method == Method::GET
            && let Some(rest) = path.strip_prefix("/colis/")
        {
            return self.serve_parcel(&request, rest, pull);
        }
        let device = cookie(&request).and_then(|c| self.phone_by_pass(&fingerprint(c.as_bytes())));
        let Some(api) = path.strip_prefix("/api/") else {
            return if method == Method::GET { self.serve_page(&path, &request, device.is_some()) } else { missing() };
        };
        // Un autre site ne peut pas ajouter cet en-tête : il ne peut donc rien demander.
        // Il dit aussi la langue du téléphone.
        let Some(lang) = request.headers().get("x-skydrop").map(|v| Lang::of(v.to_str().unwrap_or_default())) else {
            return missing();
        };
        let api = api.to_owned();
        match (method, api.as_str(), device) {
            (Method::POST, "relier", _) => answer(self.web_pair(request).await, lang),
            (_, _, None) => failure(&Error::NotPaired, lang),
            (Method::GET, "etat", Some(d)) => self.web_state(&request, &d, lang).await,
            (method, api, Some(d)) => answer(self.web_api(request, method, api, &d).await, lang),
        }
    }

    async fn web_api(&self, request: HttpRequest<Received>, method: Method, api: &str, d: &Device) -> Result<Answer> {
        match (method, api) {
            (Method::POST, "envoi") => {
                let list: Announce = body(request, MAX_LIST).await?;
                Ok(json(&self.begin_upload(d, list).await?))
            }
            (Method::PUT, "envoi") => {
                let number = |name| query(&request, name).and_then(|v| v.parse::<u64>().ok()).ok_or(Error::Protocol);
                let (id, file, offset) = (number("id")?, number("fichier")? as usize, number("position")?);
                let (tx, rx) = mpsc::channel(PIPELINE);
                let mut incoming = request.into_body();
                let pump = async move {
                    while let Some(Ok(frame)) = incoming.frame().await {
                        // Même refusé, le morceau est lu jusqu'au bout : sinon le
                        // navigateur verrait une coupure au lieu de la réponse.
                        if let Ok(data) = frame.into_data() {
                            let _ = tx.send(data).await;
                        }
                    }
                    drop(tx);
                    pending::<()>().await
                };
                tokio::select! {
                    r = self.upload(d, id, file, offset, rx) => Ok(json(&r?)),
                    _ = pump => Err(Error::Disconnected),
                }
            }
            (Method::POST, "annuler") => {
                let Id { id } = body(request, MAX_HELLO).await?;
                self.stop_upload(d, id).await;
                Ok(json(&()))
            }
            (Method::POST, "refuser") => {
                self.refuse(d);
                Ok(json(&()))
            }
            (Method::POST, "encore") => {
                self.offer_again(d)?;
                Ok(json(&()))
            }
            (Method::POST, "texte") => {
                let limited = Limited::new(request.into_body(), MAX_TEXT).collect().await;
                let text = limited.map_err(|_| Error::TextTooLong)?.to_bytes();
                self.text_from_phone(d, String::from_utf8(text.into()).map_err(|_| Error::Protocol)?)?;
                Ok(json(&()))
            }
            (Method::GET, "texte") => {
                let id = query(&request, "id").and_then(|v| v.parse().ok());
                let s = lock(&self.0.state);
                let text = s.phones.get(&d.id).and_then(|p| p.note.as_ref()).filter(|n| Some(n.0) == id);
                Ok(text.map_or_else(missing, |n| full(StatusCode::OK, "text/plain; charset=utf-8", n.1.clone())))
            }
            (Method::POST, "jeter") => {
                let Id { id } = body(request, MAX_HELLO).await?;
                if let Some(p) = lock(&self.0.state).phones.get_mut(&d.id) {
                    p.note.take_if(|n| n.0 == id);
                }
                self.changed();
                Ok(json(&()))
            }
            _ => Ok(missing()),
        }
    }

    async fn web_pair(&self, request: HttpRequest<Received>) -> Result<Answer> {
        let form: PairForm = body(request, MAX_HELLO).await?;
        let pass = self.pair_phone(&form.code, &form.kind)?;
        let mut r = json(&());
        r.headers_mut().insert(header::SET_COOKIE, remember_me(&pass));
        Ok(r)
    }

    async fn web_state(&self, request: &HttpRequest<Received>, d: &Device, lang: Lang) -> Answer {
        let _poll = self.poll(d);
        let known = query(request, "version").and_then(|v| v.parse::<u64>().ok());
        let mut pulse = self.0.pulse.subscribe();
        let _ = timeout(HOLD_POLL, async {
            while Some(*pulse.borrow_and_update()) == known {
                if pulse.changed().await.is_err() {
                    break;
                }
            }
        })
        .await;
        // Relu ici : l'appareil a pu être retiré de la liste entre-temps.
        if self.device(&d.id).is_err() {
            return failure(&Error::NotPaired, lang);
        }
        let version = *pulse.borrow();
        let s = lock(&self.0.state);
        let phone = s.phones.get(&d.id);
        let last = phone.and_then(|p| p.last.as_ref());
        json(&View {
            version,
            computer: self.0.cfg.name.clone(),
            busy: self.0.runway.holder().filter(|h| h.device != d.id).map(|h| h.name),
            transfer: last.cloned(),
            error: last.and_then(|t| t.error.clone()).map(|e| e.mirrored().text(lang)),
            parcel: s.shelf.as_ref().filter(|p| p.device == d.id).map(|p| format!("/colis/{}", p.token)),
            note: phone.and_then(|p| p.note.as_ref()).map(|n| n.0),
        })
    }

    fn serve_page(&self, path: &str, request: &HttpRequest<Received>, known: bool) -> Answer {
        let name = match path {
            "/" => "telephone.html",
            p => p.trim_start_matches('/'),
        };
        let allowed = path == "/" || name.starts_with("assets/") || name.starts_with("telephone-");
        let found = self.0.cfg.web.as_ref().filter(|_| allowed).and_then(|w| (w.assets)(name));
        let Some((bytes, kind)) = found else { return missing() };
        let mut r = full(StatusCode::OK, &kind, bytes);
        let h = r.headers_mut();
        if path == "/" {
            h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(
                "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
            ));
            // Chaque visite repousse l'oubli : le code n'est demandé qu'une fois.
            if let Some(pass) = cookie(request).filter(|_| known) {
                h.insert(header::SET_COOKIE, remember_me(&pass));
            }
        }
        r
    }

    /// L'adresse, imprévisible, n'est donnée qu'au téléphone concerné.
    fn serve_parcel(&self, request: &HttpRequest<Received>, token: &str, slot: &Mutex<Option<Pull>>) -> Answer {
        let from = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok());
        let from = from.and_then(|r| r.strip_prefix("bytes=")?.strip_suffix('-')?.parse::<u64>().ok());
        let Some(d) = self.download(token, from) else { return missing() };
        *lock(slot) = Some(d.pull);
        let mut body = d.body;
        let stream = futures_core::stream(move |cx| body.poll_recv(cx).map(|o| o.map(|r| r.map(Frame::data))));
        let mut r = Response::new(BodyExt::boxed(StreamBody::new(stream)));
        let h = r.headers_mut();
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
        h.insert(header::CONNECTION, HeaderValue::from_static("close"));
        if let Ok(v) = HeaderValue::from_str(&disposition(&d.name)) {
            h.insert(header::CONTENT_DISPOSITION, v);
        }
        if let Some(size) = d.size {
            h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            h.insert(header::CONTENT_LENGTH, HeaderValue::from(size - d.from));
            if let Ok(v) = HeaderValue::from_str(&format!("\"{token}\"")) {
                h.insert(header::ETAG, v);
            }
            if d.from > 0 {
                let range = format!("bytes {}-{}/{size}", d.from, size - 1);
                h.insert(header::CONTENT_RANGE, HeaderValue::from_str(&range).expect("chiffres"));
                *r.status_mut() = StatusCode::PARTIAL_CONTENT;
            }
        }
        r
    }
}

fn server() -> hyper::server::conn::http1::Builder {
    let mut b = hyper::server::conn::http1::Builder::new();
    b.timer(TokioTimer::new()).header_read_timeout(Duration::from_secs(60)).half_close(false);
    b
}

fn missing() -> Answer {
    full(StatusCode::NOT_FOUND, "text/plain; charset=utf-8", "Introuvable.")
}

fn to_https<B: Body>(r: &HttpRequest<B>) -> Answer {
    let host = r.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or_default();
    let plain = |c: char| c.is_ascii_alphanumeric() || ".:-[]".contains(c);
    if host.is_empty() || !host.chars().all(plain) {
        return missing();
    }
    let mut a = full(StatusCode::TEMPORARY_REDIRECT, "text/plain; charset=utf-8", "");
    a.headers_mut().insert(header::LOCATION, HeaderValue::from_str(&format!("https://{host}/")).expect("vérifié"));
    a.headers_mut().insert(header::CONNECTION, HeaderValue::from_static("close"));
    a
}

fn secured(mut r: Answer) -> Answer {
    let h = r.headers_mut();
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

fn cookie<B>(r: &HttpRequest<B>) -> Option<String> {
    let all = r.headers().get(header::COOKIE)?.to_str().ok()?;
    all.split("; ").find_map(|c| c.strip_prefix(COOKIE)?.strip_prefix('=')).map(str::to_owned)
}

fn remember_me(pass: &str) -> HeaderValue {
    // 400 jours : le maximum que les navigateurs acceptent.
    let c = format!("{COOKIE}={pass}; Path=/; Max-Age=34560000; Secure; HttpOnly; SameSite=Strict");
    HeaderValue::from_str(&c).expect("hexadécimal")
}

fn query<B>(r: &HttpRequest<B>, name: &str) -> Option<String> {
    let all = r.uri().query()?;
    all.split('&').find_map(|p| p.split_once('=').filter(|(k, _)| *k == name)).map(|(_, v)| v.to_owned())
}

async fn body<T: serde::de::DeserializeOwned>(r: HttpRequest<Received>, max: usize) -> Result<T> {
    let all = timeout(HANDSHAKE * 3, Limited::new(r.into_body(), max).collect()).await;
    let bytes = all.map_err(|_| Error::Disconnected)?.map_err(|_| Error::Protocol)?.to_bytes();
    wire::parse(&bytes)
}

/// Nom proposé pour l'enregistrement, accents compris (RFC 6266).
fn disposition(name: &str) -> String {
    let plain: String =
        name.chars().map(|c| if c.is_ascii_graphic() && !"\"\\%".contains(c) || c == ' ' { c } else { '_' }).collect();
    let encoded: String = name
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' => (b as char).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect();
    format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{encoded}")
}

/// Un flux fait d'une simple fonction, sans dépendance de plus.
mod futures_core {
    use std::pin::Pin;
    use std::task::{Context, Poll};

    pub struct FromFn<F>(F);

    pub fn stream<T, F: FnMut(&mut Context<'_>) -> Poll<Option<T>> + Unpin>(f: F) -> FromFn<F> {
        FromFn(f)
    }

    impl<T, F: FnMut(&mut Context<'_>) -> Poll<Option<T>> + Unpin> ::futures_core::Stream for FromFn<F> {
        type Item = T;
        fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<T>> {
            (self.0)(cx)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_proposes() {
        assert_eq!(
            disposition("Été \"2\".pdf"),
            "attachment; filename=\"_t_ _2_.pdf\"; filename*=UTF-8''%C3%89t%C3%A9%20%222%22.pdf"
        );
        assert!(!disposition("a\r\nSet-Cookie: x").contains(['\r', '\n']));
    }
}
