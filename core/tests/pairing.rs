mod common;
use common::*;
use skydrop_core::{Error, Phase};

#[tokio::test(flavor = "multi_thread")]
async fn relies_puis_presents_des_deux_cotes() {
    let (a, b) = couple().await;
    tokio::join!(a.online(true), b.online(true));
    assert_eq!(a.peer().unwrap().name, "PC");
    assert_eq!(b.peer().unwrap().name, "Mac");
    assert_eq!(b.engine.snapshot().code, None, "le code disparaît une fois utilisé");
}

#[tokio::test(flavor = "multi_thread")]
async fn mauvais_code_trois_fois() {
    let (a, b) = (computer("Mac").await, computer("PC").await);
    assert_eq!(a.engine.pair(&b.addr(), "000000").await, Err(Error::NoCode));
    b.engine.show_code(true);
    let good = b.engine.snapshot().code.unwrap();
    let bad = if good == "123456" { "654321" } else { "123456" };
    for _ in 0..3 {
        assert_eq!(a.engine.pair(&b.addr(), bad).await, Err(Error::BadCode));
    }
    // Même le bon code ne marche plus : il faut un geste sur l'autre ordinateur.
    assert_eq!(a.engine.pair(&b.addr(), &good).await, Err(Error::NoCode));
    assert!(a.peer().is_none() && b.peer().is_none());
    pair(&a, &b).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn seul_l_ordinateur_relie_peut_envoyer() {
    let (mut a, mut b) = couple().await;
    let mut intruder = computer("Intrus").await;
    let decoy = computer("Leurre").await;
    assert_eq!(b.engine.snapshot().code, None, "pas de code tant qu'on n'ajoute pas d'appareil");
    assert_eq!(intruder.engine.pair(&b.addr(), "123456").await, Err(Error::NoCode));
    // Demandé puis refermé : il ne vaut plus rien.
    b.engine.show_code(true);
    let code = b.engine.snapshot().code.unwrap();
    b.engine.show_code(false);
    assert_eq!(intruder.engine.pair(&b.addr(), &code).await, Err(Error::NoCode));

    // L'intrus croit être relié, et vise B : son certificat est refusé.
    pair(&intruder, &decoy).await;
    intruder.engine.force_route(Some(b.addr().parse().unwrap()));
    intruder.send(vec![intruder.file("virus.exe", b"x")]);
    assert_eq!(intruder.finished().await.phase, Phase::Failed);

    // A oublie B : B ne peut plus rien lui envoyer.
    a.forget();
    b.send(vec![b.file("x.txt", b"x")]);
    let t = b.finished().await;
    assert_eq!(t.error, Some(Error::NotPaired.to_string()));
    // Même règle pour un texte.
    assert!(intruder.engine.send_text("coucou").await.is_err());
    assert_eq!(b.engine.send_text("coucou").await, Err(Error::NotPaired));
    assert!(a.engine.note().is_none() && b.engine.note().is_none());
    a.assert_nothing_left();
    b.assert_nothing_left();
    let _ = &mut a;
}

#[tokio::test(flavor = "multi_thread")]
async fn oubli_signale_puis_nouvelle_liaison() {
    let (a, b) = couple().await;
    tokio::join!(a.online(true), b.online(true));
    a.forget();
    for _ in 0..400 {
        if b.peer().unwrap().refused {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(b.peer().unwrap().refused);
    b.forget();
    pair(&b, &a).await;
    tokio::join!(a.online(true), b.online(true));
}

#[tokio::test(flavor = "multi_thread")]
async fn hors_ligne() {
    let (mut a, _b) = couple().await;
    // Port fermé : personne ne répond.
    a.engine.force_route(Some("127.0.0.1:1".parse().unwrap()));
    a.send(vec![a.file("x", b"x")]);
    assert_eq!(a.finished().await.error, Some(Error::Offline.to_string()));
}
