mod common;
use common::*;
use skydrop_core::{Error, Lent, Phase, Source};
use std::fs;
use std::sync::Arc;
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
    a.send(vec![f]);
    let (s, r) = tokio::join!(a.finished(), b.finished());
    assert_eq!((s.phase, r.phase), (Phase::Done, Phase::Done), "{s:?} {r:?}");
    let got = b.downloads().join("Été à la plage.bin");
    assert_eq!(r.paths, [got.clone()]);
    assert!(fs::read(&got).unwrap() == data);
    assert_eq!(fs::metadata(&got).unwrap().modified().unwrap(), old);
    b.assert_staging_empty();

    let f = b.file("vide.txt", b"");
    b.send(vec![f]);
    assert_eq!((b.finished().await.phase, a.finished().await.phase), (Phase::Done, Phase::Done));
    assert_eq!(a.received(), ["vide.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn les_deux_en_meme_temps() {
    let (mut a, mut b) = couple().await;
    let (fa, fb) = (a.file("a.bin", &noise(20 * MO)), b.file("b.bin", &noise(20 * MO)));
    a.send(vec![fa]);
    b.send(vec![fb]);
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
    // Le stockage d'Android ne connaît pas les raccourcis.
    #[cfg(target_os = "macos")]
    std::os::unix::fs::symlink("/etc/passwd", a.dir.path().join("Projet/lien")).unwrap();
    let paths = vec![a.dir.path().join("Projet"), a.file("1/même.txt", b"1"), a.file("2/même.txt", b"2")];
    a.send(paths);
    let (s, r) = tokio::join!(a.finished(), b.finished());
    assert_eq!((s.phase, r.phase), (Phase::Done, Phase::Done), "{s:?}");
    assert_eq!((r.items, r.label.as_str()), (3, "3 éléments"));
    assert_eq!(s.skipped, cfg!(target_os = "macos") as u32);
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
    a.send(vec![a.dir.path().join("tas")]);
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
        a.send(vec![f.clone()]);
        assert_eq!(b.finished().await.phase, Phase::Done);
        a.finished().await;
    }
    assert_eq!(b.received(), ["photo (1).jpg", "photo (2).jpg", "photo.jpg"]);
    assert_eq!(fs::read(b.downloads().join("photo.jpg")).unwrap(), b"ancien");
}

const FILM: usize = 40 * MO;

/// Un envoi en cours, coupé après 8 Mo.
async fn cut_short(fault: u8) -> (Computer, Computer, Cable, Vec<u8>) {
    let (mut a, mut b) = couple().await;
    let c = cable(b.addr()).await;
    a.engine.force_route(Some(c.addr));
    c.after.store(8 * MO as u64, SeqCst);
    c.fault.store(fault, SeqCst);
    let data = noise(FILM);
    a.send(vec![a.file("film.mov", &data)]);
    let waiting = |t: &skydrop_core::Transfer| t.phase == Phase::Waiting;
    let (s, r) = tokio::join!(a.until(waiting), b.until(waiting));
    assert!(s.error.is_none() && r.done > 0 && r.done < FILM as u64, "{s:?} {r:?}");
    // Rien d'incomplet n'est jamais visible.
    assert_eq!(b.received(), Vec::<String>::new());
    (a, b, c, data)
}

async fn broken_network(fault: u8) {
    // Le réseau recoupe tous les 8 Mo : il faut reprendre plusieurs fois.
    let (mut a, mut b, c, data) = cut_short(fault).await;
    let resumed = |t: &skydrop_core::Transfer| t.phase == Phase::Active;
    let t = b.until(resumed).await;
    assert!(t.done >= 4 * MO as u64, "reparti de zéro : {t:?}");
    let (s, r) = tokio::join!(a.finished(), b.finished());
    assert_eq!((s.phase, r.phase), (Phase::Done, Phase::Done), "{s:?} {r:?}");
    assert_eq!((s.id, r.id), (1, 1), "un seul et même transfert des deux côtés");
    assert_eq!(b.received(), ["film.mov"]);
    assert!(fs::read(b.downloads().join("film.mov")).unwrap() == data);
    b.assert_staging_empty();
    drop(c);
}

#[tokio::test(flavor = "multi_thread")]
async fn coupure_nette() {
    broken_network(CUT).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cable_debranche() {
    broken_network(FREEZE).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn dossier_coupe_plusieurs_fois() {
    let (mut a, mut b) = couple().await;
    let c = cable(b.addr()).await;
    a.engine.force_route(Some(c.addr));
    c.after.store(3 * MO as u64, SeqCst);
    c.fault.store(CUT, SeqCst);
    for i in 0..40 {
        a.file(&format!("Projet/{}/{i}.bin", i % 5), &noise(MO / 2 + i * 1000));
    }
    a.send(vec![a.dir.path().join("Projet")]);
    let (s, r) = tokio::join!(a.finished(), b.finished());
    assert_eq!((s.phase, r.phase), (Phase::Done, Phase::Done), "{s:?} {r:?}");
    for i in 0..40 {
        let got = fs::read(b.downloads().join(format!("Projet/{}/{i}.bin", i % 5))).unwrap();
        assert!(got == noise(MO / 2 + i * 1000), "{i}");
    }
    assert_eq!(list(&b.downloads().join("Projet/0")).len(), 8, "aucun fichier en trop");
    b.assert_staging_empty();
}

#[tokio::test(flavor = "multi_thread")]
async fn annuler_pendant_l_attente() {
    for sender in [true, false] {
        let (mut a, mut b, c, _) = cut_short(CUT).await;
        // Toute connexion est coupée dès ses premiers octets, puis on annule.
        c.after.store(0, SeqCst);
        if sender { a.engine.cancel(1) } else { b.engine.cancel(1) }
        let first = if sender { a.finished().await } else { b.finished().await };
        assert!(first.cancelled, "{first:?}");
        // Le réseau revient : l'autre côté l'apprend, et tout est effacé.
        c.fault.store(0, SeqCst);
        let second = if sender { b.finished().await } else { a.finished().await };
        assert_eq!(second.error, Some(Error::PeerCancelled), "envoi annulé : {sender}");
        b.assert_nothing_left();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn renvoyer_apres_avoir_relance_l_expediteur() {
    let (old, mut b, c, data) = cut_short(CUT).await;
    // SkyDrop est relancé sur l'expéditeur : la file est perdue, pas le début reçu.
    old.engine.force_route(Some("127.0.0.1:1".parse().unwrap()));
    let a = start("Mac", old.dir.clone()).await;
    a.engine.force_route(Some(c.addr));
    b.engine.force_route(Some(a.addr().parse().unwrap()));
    let r = b.finished().await;
    assert_eq!(r.error, Some(Error::Interrupted));
    assert!(b.received().is_empty());

    c.fault.store(0, SeqCst);
    a.send(vec![a.dir.path().join("film.mov")]);
    let r = b.until(|t| t.done > 0).await;
    assert!(r.done >= 4 * MO as u64, "reparti de zéro : {r:?}");
    let r = b.finished().await;
    assert_eq!(r.phase, Phase::Done, "{r:?}");
    assert!(fs::read(b.downloads().join("film.mov")).unwrap() == data);
}

#[tokio::test(flavor = "multi_thread")]
async fn fichier_modifie_pendant_la_coupure() {
    let (mut a, mut b, c, _) = cut_short(CUT).await;
    c.fault.store(0, SeqCst);
    fs::write(a.dir.path().join("film.mov"), noise(FILM / 2)).unwrap();
    let (s, r) = tokio::join!(a.finished(), b.finished());
    assert_eq!((s.phase, r.phase), (Phase::Failed, Phase::Failed), "{s:?} {r:?}");
    assert_eq!(s.error, Some(Error::SourceChanged("film.mov".into())));
    b.assert_nothing_left();
}

#[tokio::test(flavor = "multi_thread")]
async fn texte() {
    let (a, mut b) = couple().await;
    let text = "  Bonjour 👋\nune adresse : https://exemple.fr/é\n";
    a.engine.send_text(text).await.unwrap();
    let note = b.engine.note().unwrap();
    assert!(!format!("{note:?}").contains("Bonjour"), "le contenu reste dans le moteur");
    assert_eq!(b.engine.note_text(note.id).as_deref(), Some(text), "le texte arrive à l'identique");
    loop {
        if let skydrop_core::Event::Note(n) = b.events.recv().await.unwrap() {
            break assert_eq!(n.id, note.id);
        }
    }
    // Le suivant remplace le précédent, même s'il est long.
    let long = "é".repeat(400_000);
    a.engine.send_text(&long).await.unwrap();
    assert_eq!(b.engine.note_text(note.id), None);
    let note = b.engine.note().unwrap();
    assert!(b.engine.note_text(note.id).unwrap() == long);
    b.engine.drop_note(note.id);
    assert!(b.engine.note().is_none());
    b.assert_nothing_left();

    assert_eq!(a.engine.send_text(" \n").await, Err(Error::NoText));
    assert_eq!(a.engine.send_text(&"a".repeat(2 * MO)).await, Err(Error::TextTooLong));
    a.engine.force_route(Some("127.0.0.1:1".parse().unwrap()));
    assert_eq!(a.engine.send_text("x").await, Err(Error::Offline));
}

async fn cancelled_by(sender: bool) {
    let (mut a, mut b) = couple().await;
    let c = cable(b.addr()).await;
    a.engine.force_route(Some(c.addr));
    c.slow_ms.store(5, SeqCst);
    a.send(vec![a.file("gros.bin", &noise(60 * MO))]);
    let moving = |t: &skydrop_core::Transfer| t.done > 0;
    let (s, r) = tokio::join!(a.until(moving), b.until(moving));
    if sender { a.engine.cancel(s.id) } else { b.engine.cancel(r.id) }
    let (s, r) = tokio::join!(a.finished(), b.finished());
    assert!(s.cancelled && r.cancelled, "{s:?} {r:?}");
    let (here, there) = (Error::Cancelled, Error::PeerCancelled);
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
    a.send(vec![a.file("1.bin", &noise(10 * MO))]);
    let second = a.send(vec![a.file("2.bin", b"2")]);
    a.engine.cancel(second);
    assert_eq!(a.finished().await.phase, Phase::Done);
    let t = a.finished().await;
    assert!(t.id == second && t.cancelled);
    b.finished().await;
    assert_eq!(b.received(), ["1.bin"]);
}

/// Android ne donne pas de chemin, seulement de quoi ouvrir le fichier, autant
/// de fois qu'il le faut : une reprise doit marcher aussi.
#[tokio::test(flavor = "multi_thread")]
async fn un_fichier_prete_par_le_systeme_reprend_aussi() {
    let (mut a, mut b) = couple().await;
    let data = noise(20 * 1024 * 1024);
    let path = a.file("1234", &data);
    let opened = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let count = opened.clone();
    let open = Arc::new(move || {
        count.fetch_add(1, SeqCst);
        std::fs::File::open(&path)
    });
    let wire = cable(b.addr()).await;
    wire.after.store(5 * 1024 * 1024, SeqCst);
    wire.fault.store(CUT, SeqCst);
    a.engine.force_route(Some(wire.addr));
    let lent = Lent { id: "content://photos/1234".into(), name: "Été.jpg".into(), open };
    a.engine.send_sources(None, vec![Source::Lent(lent)]).unwrap();
    a.until(|t| t.phase == Phase::Waiting).await;
    wire.fault.store(0, SeqCst);
    let sent = a.finished().await;
    assert_eq!((sent.phase, sent.label.as_str()), (Phase::Done, "Été.jpg"));
    b.finished().await;
    assert_eq!(std::fs::read(b.downloads().join("Été.jpg")).unwrap(), data);
    assert!(opened.load(SeqCst) >= 3, "une fois pour l'inventaire, puis une par connexion");
}
