//! Plusieurs appareils reliés, mais jamais deux transferts à la fois.

mod common;
use common::*;
use skydrop_core::{Direction, Error, Phase, Transfer};
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;
use tokio::time::sleep;

const MO: usize = 1024 * 1024;

/// Un Mac relié à deux PC. Le dernier relié est celui choisi.
async fn trio() -> (Computer, Computer, Computer) {
    let (mac, one, two) = (computer("Mac").await, computer("PC 1").await, computer("PC 2").await);
    pair(&mac, &one).await;
    pair(&mac, &two).await;
    (mac, one, two)
}

fn waiting_in_line(t: &Transfer) -> bool {
    t.phase == Phase::Queued && t.behind.is_some()
}

#[tokio::test(flavor = "multi_thread")]
async fn choisir_puis_envoyer_au_bon() {
    let (mut mac, one, two) = trio().await;
    assert_eq!(mac.peer().unwrap().name, "PC 2", "on vient de le relier pour s'en servir");
    tokio::join!(mac.online(true), one.online(true), two.online(true));
    mac.engine.select(&mac.id_of("PC 1")).unwrap();
    mac.send(vec![mac.file("a.txt", b"a")]);
    assert_eq!(mac.finished().await.peer, "PC 1");
    // Lâché directement sur l'autre nom : il devient l'appareil choisi.
    mac.engine.send(Some(&mac.id_of("PC 2")), vec![mac.file("b.txt", b"b")]).unwrap();
    assert_eq!(mac.finished().await.peer, "PC 2");
    assert_eq!(mac.peer().unwrap().name, "PC 2");
    assert_eq!((one.received(), two.received()), (vec!["a.txt".into()], vec!["b.txt".into()]));
    assert_eq!(mac.engine.select("inconnu"), Err(Error::NotPaired));
}

#[tokio::test(flavor = "multi_thread")]
async fn le_choix_et_la_liste_survivent_au_redemarrage() {
    let (mac, one, _two) = trio().await;
    mac.engine.select(&mac.id_of("PC 1")).unwrap();
    // Recevoir d'un autre appareil ne change jamais le choix.
    drop(one);
    let dir = mac.dir.clone();
    drop(mac);
    let mac = start("Mac", dir).await;
    assert_eq!(mac.engine.snapshot().devices.len(), 2);
    assert_eq!(mac.peer().unwrap().name, "PC 1");
}

#[tokio::test(flavor = "multi_thread")]
async fn un_troisieme_appareil_attend_son_tour() {
    let (mut mac, one, mut two) = trio().await;
    let slow = cable(mac.addr()).await;
    slow.slow_ms.store(1, SeqCst);
    one.engine.force_route(Some(slow.addr));
    one.send(vec![one.file("gros.bin", &noise(30 * MO))]);
    let first = mac.until(|t| t.phase == Phase::Active && t.done > 0).await;
    assert_eq!((first.peer.as_str(), first.direction), ("PC 1", Direction::Receive));
    assert_eq!(mac.engine.snapshot().busy, Some(mac.id_of("PC 1")));

    // Le Mac, qui avait choisi PC 2, ne peut ni changer ni envoyer ailleurs.
    assert_eq!(mac.peer().unwrap().name, "PC 2");
    let busy = Error::Busy("PC 1".into());
    assert_eq!(mac.engine.select(&mac.id_of("PC 1")), Err(busy.clone()));
    assert_eq!(mac.engine.send(None, vec![mac.file("x", b"x")]), Err(busy.clone()));
    assert_eq!(mac.engine.send_text("secret").await, Err(busy.clone()));
    assert_eq!(two.engine.send_text("secret").await, Err(busy));
    assert!(mac.engine.note().is_none() && two.engine.note().is_none());

    two.send(vec![two.file("petit.txt", b"petit")]);
    assert_eq!(two.until(waiting_in_line).await.behind.as_deref(), Some("PC 1"));
    slow.slow_ms.store(0, SeqCst);
    // Il part tout seul ensuite, et rien n'a commencé avant la fin du premier.
    loop {
        let t = mac.until(|_| true).await;
        if t.phase == Phase::Done {
            assert_eq!(t.id, first.id);
            break;
        }
        assert_eq!(t.id, first.id, "deux transferts à la fois");
    }
    assert_eq!(mac.finished().await.peer, "PC 2");
    assert_eq!(two.finished().await.phase, Phase::Done);
    assert_eq!(mac.received(), ["gros.bin", "petit.txt"]);
    assert_eq!(mac.engine.snapshot().busy, None);
    assert_eq!(mac.peer().unwrap().name, "PC 2");
}

#[tokio::test(flavor = "multi_thread")]
async fn tout_le_monde_envoie_en_meme_temps() {
    // Chacun est relié aux deux autres et envoie en rond, plusieurs fois.
    let (mut mac, mut one, mut two) = trio().await;
    pair(&one, &two).await;
    mac.engine.select(&mac.id_of("PC 1")).unwrap();
    one.engine.select(&one.id_of("PC 2")).unwrap();
    two.engine.select(&two.id_of("Mac")).unwrap();
    for n in 0..3 {
        for c in [&mac, &one, &two] {
            let f = c.file(&format!("{n}.bin"), &noise(2 * MO));
            // Refusé tant qu'un autre appareil occupe la piste : on insiste.
            while c.engine.send(None, vec![f.clone()]).is_err() {
                sleep(Duration::from_millis(5)).await;
            }
        }
    }
    for c in [&mut mac, &mut one, &mut two] {
        for _ in 0..6 {
            let t = c.finished().await;
            assert_eq!(t.phase, Phase::Done, "{t:?}");
        }
        assert_eq!(c.received(), ["0.bin", "1.bin", "2.bin"]);
        c.assert_staging_empty();
        assert_eq!(c.engine.snapshot().busy, None);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn annuler_pendant_qu_on_attend_son_tour() {
    let (mut mac, one, mut two) = trio().await;
    let slow = cable(mac.addr()).await;
    slow.slow_ms.store(2, SeqCst);
    one.engine.force_route(Some(slow.addr));
    one.send(vec![one.file("gros.bin", &noise(20 * MO))]);
    mac.until(|t| t.phase == Phase::Active && t.done > 0).await;
    let id = two.send(vec![two.file("petit.txt", b"petit")]);
    two.until(waiting_in_line).await;
    // La liste reste bloquée tant que cet envoi attend.
    pair(&two, &one).await;
    assert_eq!(two.peer().unwrap().name, "Mac", "un envoi en attente garde sa destination");
    assert_eq!(two.engine.select(&two.id_of("PC 1")), Err(Error::Busy("Mac".into())));
    two.engine.cancel(id);
    assert!(two.finished().await.cancelled);
    two.engine.select(&two.id_of("PC 1")).unwrap();
    slow.slow_ms.store(0, SeqCst);
    assert_eq!(mac.finished().await.phase, Phase::Done);
    assert_eq!(mac.received(), ["gros.bin"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn la_place_reste_reservee_apres_une_coupure() {
    let (mut mac, mut one, mut two) = trio().await;
    let c = cable(mac.addr()).await;
    c.after.store(4 * MO as u64, SeqCst);
    c.fault.store(CUT, SeqCst);
    one.engine.force_route(Some(c.addr));
    let data = noise(20 * MO);
    one.send(vec![one.file("film.mov", &data)]);
    let cut = mac.until(|t| t.phase == Phase::Waiting).await;
    two.send(vec![two.file("autre.txt", b"autre")]);
    assert_eq!(two.until(waiting_in_line).await.behind.as_deref(), Some("PC 1"));
    // « Annuler » libère la place, tout de suite.
    mac.engine.cancel(cut.id);
    assert!(mac.finished().await.cancelled);
    assert_eq!(mac.finished().await.peer, "PC 2");
    assert_eq!(two.finished().await.phase, Phase::Done);
    c.fault.store(0, SeqCst);
    assert_eq!(one.finished().await.error, Some(Error::PeerCancelled));
    assert_eq!(mac.received(), ["autre.txt"]);
    mac.assert_staging_empty();
}

#[tokio::test(flavor = "multi_thread")]
async fn relance_l_expediteur_envoie_autre_chose() {
    // Ce qu'il avait laissé en plan ne doit pas garder la place contre lui-même.
    let (mut mac, mut one) = couple().await;
    let c = cable(mac.addr()).await;
    c.after.store(4 * MO as u64, SeqCst);
    c.fault.store(CUT, SeqCst);
    one.engine.force_route(Some(c.addr));
    one.engine.select(&one.id_of("Mac")).unwrap();
    one.send(vec![one.file("film.mov", &noise(20 * MO))]);
    mac.until(|t| t.phase == Phase::Waiting).await;
    one.until(|t| t.phase == Phase::Waiting).await;
    let again = start("PC", one.dir.clone()).await;
    one.engine.force_route(Some("127.0.0.1:1".parse().unwrap()));
    again.send(vec![again.file("autre.txt", b"autre")]);
    assert_eq!(mac.finished().await.error, Some(Error::Interrupted));
    assert_eq!(mac.finished().await.phase, Phase::Done);
    assert_eq!(mac.received(), ["autre.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn quatre_appareils_au_plus() {
    let mac = computer("Mac").await;
    let mut others = vec![];
    for n in 1..=4 {
        let c = computer(&format!("PC {n}")).await;
        pair(&mac, &c).await;
        others.push(c);
    }
    let late = computer("PC 5").await;
    late.engine.show_code(true);
    let code = late.engine.snapshot().code.unwrap();
    assert_eq!(mac.engine.pair(&late.addr(), &code).await, Err(Error::ListFull));
    mac.engine.show_code(true);
    assert_eq!((mac.engine.snapshot().code, mac.engine.snapshot().pairing), (None, false));
    assert_eq!(late.engine.pair(&mac.addr(), "123456").await, Err(Error::ListFull));
    assert_eq!(mac.engine.snapshot().devices.len(), 4);

    // Retirer un appareil fait de la place, et lui ferme la porte.
    let gone = mac.id_of("PC 3");
    mac.engine.forget(&gone).unwrap();
    others[2].send(vec![others[2].file("x", b"x")]);
    assert_eq!(others[2].finished().await.error, Some(Error::NotPaired));
    pair(&mac, &late).await;
    assert_eq!(mac.engine.snapshot().devices.len(), 4);
    mac.assert_nothing_left();
}

#[tokio::test(flavor = "multi_thread")]
async fn retirer_un_appareil_en_plein_transfert() {
    let (mut mac, mut one, two) = trio().await;
    let slow = cable(mac.addr()).await;
    slow.slow_ms.store(2, SeqCst);
    one.engine.force_route(Some(slow.addr));
    one.send(vec![one.file("gros.bin", &noise(20 * MO))]);
    mac.until(|t| t.phase == Phase::Active && t.done > 0).await;
    mac.engine.forget(&mac.id_of("PC 1")).unwrap();
    assert!(mac.finished().await.cancelled);
    assert_ne!(one.finished().await.phase, Phase::Done);
    // Les autres ne sont pas touchés.
    two.send(vec![two.file("ok.txt", b"ok")]);
    assert_eq!(mac.finished().await.phase, Phase::Done);
    assert_eq!(mac.received(), ["ok.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn chaque_presence_est_independante() {
    let (mac, one, two) = trio().await;
    tokio::join!(mac.online(true), one.online(true), two.online(true));
    let online = |mac: &Computer| {
        mac.engine.snapshot().devices.into_iter().filter(|d| d.online).map(|d| d.name).collect::<Vec<_>>()
    };
    for _ in 0..200 {
        if online(&mac).len() == 2 {
            break;
        }
        sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(online(&mac), ["PC 1", "PC 2"]);
    one.forget();
    for _ in 0..400 {
        if online(&mac).len() == 1 {
            break;
        }
        sleep(Duration::from_millis(25)).await;
    }
    let s = mac.engine.snapshot();
    assert_eq!(online(&mac), ["PC 2"]);
    assert!(s.devices[0].refused && !s.devices[1].refused);
    // On le relie à nouveau sans devoir le retirer d'abord.
    pair(&mac, &one).await;
    assert_eq!(mac.engine.snapshot().devices.len(), 2);
    mac.online(true).await;
}

/// Android rend la main après un sommeil : la connexion gardée ne répond plus,
/// et il ne faut pas attendre que le silence soit trop long pour s'en rendre compte.
#[tokio::test(flavor = "multi_thread")]
async fn au_reveil_la_liaison_est_renouee_tout_de_suite() {
    let (a, b) = couple().await;
    let wire = cable(b.addr()).await;
    a.engine.force_route(Some(wire.addr));
    a.engine.revive();
    sleep(Duration::from_millis(700)).await;
    a.online(true).await;
    wire.fault.store(FREEZE, SeqCst);
    a.engine.force_route(None);
    let start = std::time::Instant::now();
    a.engine.revive();
    sleep(Duration::from_millis(50)).await;
    a.online(true).await;
    assert!(start.elapsed() < Duration::from_millis(1200), "{:?}", start.elapsed());
}
