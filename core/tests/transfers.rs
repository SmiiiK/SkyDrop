mod common;
use common::*;
use skydrop_core::{Error, Phase};
use std::fs;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, SystemTime};

const MO: usize = 1024 * 1024;

#[tokio::test(flavor = "multi_thread")]
async fn un_fichier_dans_les_deux_sens() {
    let (mut a, mut b) = couple().await;
    let data = noise(5 * MO + 123);
    let f = a.file("Été à la plage.bin", &data);
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
    fs::File::options().write(true).open(&f).unwrap().set_modified(old).unwrap();
    a.engine.send(vec![f]);
    let (s, r) = tokio::join!(a.finished(), b.finished());
    assert_eq!((s.phase, r.phase), (Phase::Done, Phase::Done), "{s:?} {r:?}");
    let got = b.downloads().join("Été à la plage.bin");
    assert_eq!(r.paths, [got.clone()]);
    assert!(fs::read(&got).unwrap() == data);
    assert_eq!(fs::metadata(&got).unwrap().modified().unwrap(), old);
    b.assert_staging_empty();

    let f = b.file("vide.txt", b"");
    b.engine.send(vec![f]);
    assert_eq!((b.finished().await.phase, a.finished().await.phase), (Phase::Done, Phase::Done));
    assert_eq!(a.received(), ["vide.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn les_deux_en_meme_temps() {
    let (mut a, mut b) = couple().await;
    let (fa, fb) = (a.file("a.bin", &noise(20 * MO)), b.file("b.bin", &noise(20 * MO)));
    a.engine.send(vec![fa]);
    b.engine.send(vec![fb]);
    for c in [&mut a, &mut b] {
        for _ in 0..2 {
            let t = c.finished().await;
            assert_eq!(t.phase, Phase::Done, "{t:?}");
        }
    }
    assert_eq!((a.received(), b.received()), (vec!["b.bin".into()], vec!["a.bin".into()]));
}

#[tokio::test(flavor = "multi_thread")]
async fn dossiers_et_plusieurs_elements() {
    let (mut a, mut b) = couple().await;
    a.file("Projet/sous dossier/é.txt", "un".as_bytes());
    a.file("Projet/a.txt", b"deux");
    a.file("Projet/.DS_Store", b"x");
    fs::create_dir(a.dir.path().join("Projet/vide")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/passwd", a.dir.path().join("Projet/lien")).unwrap();
    let paths = vec![a.dir.path().join("Projet"), a.file("1/même.txt", b"1"), a.file("2/même.txt", b"2")];
    a.engine.send(paths);
    let (s, r) = tokio::join!(a.finished(), b.finished());
    assert_eq!((s.phase, r.phase), (Phase::Done, Phase::Done), "{s:?}");
    assert_eq!((r.items, r.label.as_str()), (3, "3 éléments"));
    assert_eq!(s.skipped, cfg!(unix) as u32);
    assert_eq!(b.received(), ["Projet", "même (1).txt", "même.txt"]);
    let p = b.downloads().join("Projet");
    assert_eq!(list(&p), ["a.txt", "sous dossier", "vide"]);
    assert_eq!(fs::read(p.join("sous dossier/é.txt")).unwrap(), b"un");
}

#[tokio::test(flavor = "multi_thread")]
async fn beaucoup_de_petits_fichiers() {
    let (mut a, mut b) = couple().await;
    for i in 0..3000 {
        a.file(&format!("tas/{}/{i}.txt", i % 20), i.to_string().as_bytes());
    }
    a.engine.send(vec![a.dir.path().join("tas")]);
    let (s, _) = tokio::join!(a.finished(), b.finished());
    assert_eq!(s.phase, Phase::Done, "{s:?}");
    assert_eq!(fs::read(b.downloads().join("tas/19/2999.txt")).unwrap(), b"2999");
}

#[tokio::test(flavor = "multi_thread")]
async fn doublons() {
    let (mut a, mut b) = couple().await;
    let f = a.file("photo.jpg", b"nouveau");
    fs::create_dir_all(b.downloads()).unwrap();
    fs::write(b.downloads().join("photo.jpg"), "ancien").unwrap();
    for _ in 0..2 {
        a.engine.send(vec![f.clone()]);
        assert_eq!(b.finished().await.phase, Phase::Done);
        a.finished().await;
    }
    assert_eq!(b.received(), ["photo (1).jpg", "photo (2).jpg", "photo.jpg"]);
    assert_eq!(fs::read(b.downloads().join("photo.jpg")).unwrap(), b"ancien");
}

async fn broken_network(fault: u8) {
    let (mut a, mut b) = couple().await;
    let c = cable(b.addr()).await;
    a.engine.force_route(Some(c.addr));
    c.after.store(8 * MO as u64, SeqCst);
    c.fault.store(fault, SeqCst);
    let f = a.file("film.mov", &noise(40 * MO));
    a.engine.send(vec![f.clone()]);
    let (s, r) = tokio::join!(a.finished(), b.finished());
    for t in [&s, &r] {
        assert_eq!(t.phase, Phase::Failed);
        assert_eq!(t.error, Some(Error::Disconnected.to_string()));
        assert!(!t.cancelled);
    }
    b.assert_nothing_left();

    // Le réseau revient : un nouvel envoi marche, sans reste ni numéro en trop.
    c.fault.store(0, SeqCst);
    a.engine.send(vec![f]);
    let (s, r) = tokio::join!(a.finished(), b.finished());
    assert_eq!((s.phase, r.phase), (Phase::Done, Phase::Done), "{s:?} {r:?}");
    assert_eq!(b.received(), ["film.mov"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn coupure_nette() {
    broken_network(CUT).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cable_debranche() {
    broken_network(FREEZE).await;
}

async fn cancelled_by(sender: bool) {
    let (mut a, mut b) = couple().await;
    let c = cable(b.addr()).await;
    a.engine.force_route(Some(c.addr));
    c.slow_ms.store(5, SeqCst);
    a.engine.send(vec![a.file("gros.bin", &noise(60 * MO))]);
    let moving = |t: &skydrop_core::Transfer| t.done > 0;
    let (s, r) = tokio::join!(a.until(moving), b.until(moving));
    if sender { a.engine.cancel(s.id) } else { b.engine.cancel(r.id) }
    let (s, r) = tokio::join!(a.finished(), b.finished());
    assert!(s.cancelled && r.cancelled, "{s:?} {r:?}");
    let (here, there) = (Error::Cancelled.to_string(), Error::PeerCancelled.to_string());
    let (es, er) = if sender { (here, there) } else { (there, here) };
    assert_eq!((s.error, r.error), (Some(es), Some(er)));
    b.assert_nothing_left();
}

#[tokio::test(flavor = "multi_thread")]
async fn annule_par_l_expediteur() {
    cancelled_by(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn annule_par_le_destinataire() {
    cancelled_by(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn annuler_un_envoi_en_attente() {
    let (mut a, mut b) = couple().await;
    let c = cable(b.addr()).await;
    a.engine.force_route(Some(c.addr));
    c.slow_ms.store(2, SeqCst);
    a.engine.send(vec![a.file("1.bin", &noise(10 * MO))]);
    let second = a.engine.send(vec![a.file("2.bin", b"2")]).unwrap();
    a.engine.cancel(second);
    assert_eq!(a.finished().await.phase, Phase::Done);
    let t = a.finished().await;
    assert!(t.id == second && t.cancelled);
    b.finished().await;
    assert_eq!(b.received(), ["1.bin"]);
}
