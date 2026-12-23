//! Deux SkyDrop complets sur cette machine, et un réseau qu'on peut abîmer.
#![allow(dead_code)]

use skydrop_core::{Config, DeviceView, Engine, Event, Phase, Transfer, Web};
use std::fs;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering::SeqCst};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::{sleep, timeout};

pub struct Computer {
    pub engine: Engine,
    pub events: UnboundedReceiver<Event>,
    pub dir: Arc<tempfile::TempDir>,
}

pub async fn computer(name: &str) -> Computer {
    start(name, Arc::new(tempfile::tempdir().unwrap())).await
}

/// Démarre SkyDrop sur un dossier, neuf ou déjà utilisé par une autre session.
pub async fn start(name: &str, dir: Arc<tempfile::TempDir>) -> Computer {
    let (engine, events) = Engine::start(Config {
        data_dir: dir.path().join("données"),
        downloads: dir.path().join("Téléchargements"),
        name: name.into(),
        bind: Ipv4Addr::LOCALHOST,
        port: 0,
        discovery: false,
        stall: Duration::from_millis(1500),
        web: Some(Web {
            port: 0,
            assets: Arc::new(|name| (name == "telephone.html").then(|| (b"<!doctype html>".to_vec(), "text/html".into()))),
        }),
    })
    .await
    .unwrap();
    Computer { engine, events, dir }
}

impl Computer {
    /// L'appareil choisi.
    pub fn peer(&self) -> Option<DeviceView> {
        let s = self.engine.snapshot();
        s.devices.into_iter().find(|d| Some(&d.id) == s.selected.as_ref())
    }

    /// L'identifiant de cet appareil dans la liste de `self`.
    pub fn id_of(&self, name: &str) -> String {
        self.engine.snapshot().devices.into_iter().find(|d| d.name == name).expect(name).id
    }

    pub fn send(&self, paths: Vec<PathBuf>) -> u64 {
        self.engine.send(None, paths).unwrap()
    }

    pub fn forget(&self) {
        self.engine.forget(&self.peer().unwrap().id).unwrap();
    }

    pub fn addr(&self) -> String {
        format!("127.0.0.1:{}", self.engine.port())
    }

    pub fn downloads(&self) -> PathBuf {
        self.dir.path().join("Téléchargements")
    }

    /// Crée un fichier à envoyer.
    pub fn file(&self, name: &str, data: &[u8]) -> PathBuf {
        let p = self.dir.path().join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, data).unwrap();
        p
    }

    pub fn received(&self) -> Vec<String> {
        list(&self.downloads())
    }

    /// Aucun reste, ni visible ni caché.
    pub fn assert_nothing_left(&self) {
        assert_eq!(self.received(), Vec::<String>::new());
        self.assert_staging_empty();
    }

    pub fn assert_staging_empty(&self) {
        assert_eq!(list(&self.dir.path().join("données/incoming")), Vec::<String>::new());
    }

    pub async fn finished(&mut self) -> Transfer {
        self.until(|t| matches!(t.phase, Phase::Done | Phase::Failed)).await
    }

    /// Un disque lent a le droit de prendre son temps ; seul un transfert qui
    /// n'avance plus du tout est un échec.
    pub async fn until(&mut self, ok: impl Fn(&Transfer) -> bool) -> Transfer {
        let start = std::time::Instant::now();
        let mut last = None;
        loop {
            match timeout(Duration::from_secs(50), self.events.recv()).await {
                Ok(Some(Event::Transfer(t))) if ok(&t) => return t,
                Ok(Some(Event::Transfer(t))) => last = Some(t),
                Ok(Some(_)) => {}
                Ok(None) => panic!("moteur arrêté"),
                Err(_) => panic!("plus rien depuis 50 s (après {:?}) : {last:?}", start.elapsed()),
            }
        }
    }

    pub async fn online(&self, wanted: bool) {
        for _ in 0..400 {
            if self.peer().is_some_and(|p| p.online == wanted) {
                return;
            }
            sleep(Duration::from_millis(25)).await;
        }
        panic!("présence attendue : {wanted}");
    }
}

pub fn list(dir: &Path) -> Vec<String> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    v.sort();
    v
}

pub async fn pair(a: &Computer, b: &Computer) {
    b.engine.show_code(true);
    let code = b.engine.snapshot().code.unwrap();
    a.engine.pair(&b.addr(), &code).await.unwrap();
}

pub async fn couple() -> (Computer, Computer) {
    let (a, b) = (computer("Mac").await, computer("PC").await);
    pair(&a, &b).await;
    (a, b)
}

/// Données non répétitives, reproductibles.
pub fn noise(len: usize) -> Vec<u8> {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut v = Vec::with_capacity(len + 8);
    while v.len() < len {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.extend_from_slice(&x.to_le_bytes());
    }
    v.truncate(len);
    v
}

pub const CUT: u8 = 1;
pub const FREEZE: u8 = 2;

/// Relais réseau qui coupe ou fige après un certain nombre d'octets.
#[derive(Clone)]
pub struct Cable {
    pub addr: SocketAddr,
    pub fault: Arc<AtomicU8>,
    pub after: Arc<AtomicU64>,
    /// Pause entre deux paquets, pour ralentir.
    pub slow_ms: Arc<AtomicU64>,
}

pub async fn cable(to: String) -> Cable {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let c = Cable {
        addr: l.local_addr().unwrap(),
        fault: Default::default(),
        after: Default::default(),
        slow_ms: Default::default(),
    };
    let me = c.clone();
    tokio::spawn(async move {
        loop {
            let (left, _) = l.accept().await.unwrap();
            let Ok(right) = TcpStream::connect(&to).await else { continue };
            let me = me.clone();
            tokio::spawn(async move {
                let (mut lr, mut lw) = left.into_split();
                let (mut rr, mut rw) = right.into_split();
                let back = async { tokio::io::copy(&mut rr, &mut lw).await.ok() };
                let forth = async {
                    let mut buf = vec![0; 64 * 1024];
                    let mut total = 0;
                    loop {
                        let Ok(n @ 1..) = lr.read(&mut buf).await else { break };
                        total += n as u64;
                        if rw.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                        let slow = me.slow_ms.load(SeqCst);
                        if slow > 0 {
                            sleep(Duration::from_millis(slow)).await;
                        }
                        if total > me.after.load(SeqCst) {
                            match me.fault.load(SeqCst) {
                                CUT => return,
                                FREEZE => return,
                                _ => {}
                            }
                        }
                    }
                    let _ = rw.shutdown().await;
                    std::future::pending::<()>().await
                };
                tokio::select! { _ = back => {}, _ = forth => {} }
                if me.fault.load(SeqCst) == FREEZE {
                    // Câble débranché : personne n'est prévenu, plus rien ne passe.
                    let _keep = (&lr, &lw, &rr, &rw);
                    sleep(Duration::from_secs(60)).await;
                }
            });
        }
    });
    c
}
