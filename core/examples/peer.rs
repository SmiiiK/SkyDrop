//! Un second « ordinateur » dans le terminal, pour essayer l'app tout seul.
//!
//!   cargo run --release --example peer -- <dossier> <adresse> [code]
//!
//! Ensuite, chaque ligne tapée est un chemin à envoyer ; « stop » annule.
//! « code » affiche un code, et SKYDROP_PAGE=dist sert la page du téléphone.

use skydrop_core::{Config, Engine, Event, Phase, Web};
use std::io::BufRead;
use std::{net::Ipv4Addr, path::PathBuf, time::Duration};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = PathBuf::from(args.first().expect("dossier"));
    let (engine, mut events) = Engine::start(Config {
        data_dir: dir.join("data"),
        downloads: dir.join("Downloads"),
        name: std::env::var("SKYDROP_NOM").unwrap_or("PC de test".into()),
        bind: Ipv4Addr::UNSPECIFIED,
        port: 0,
        discovery: true,
        stall: Duration::from_secs(15),
        web: std::env::var_os("SKYDROP_PAGE").map(|dist| Web {
            port: 47831,
            assets: std::sync::Arc::new(move |name| {
                let kind = match name.rsplit('.').next() {
                    Some("html") => "text/html",
                    Some("js") => "text/javascript",
                    Some("css") => "text/css",
                    _ => "image/png",
                };
                std::fs::read(PathBuf::from(&dist).join(name)).ok().map(|b| (b, kind.into()))
            }),
        }),
    })
    .await
    .expect("démarrage");
    if let [_, address, code] = &args[..] {
        println!("liaison : {:?}", engine.pair(address, code).await);
    }
    let e = engine.clone();
    let rt = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        let mut last = 0;
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            match line.as_str() {
                "stop" => e.cancel(last),
                "texte" => {
                    let e = e.clone();
                    rt.spawn(async move { println!("texte : {:?}", e.send_text("Rendez-vous samedi à 10 h devant la gare.\nhttps://exemple.fr/itineraire").await) });
                }
                "code" => {
                    e.show_code(true);
                    println!("code : {:?} sur {:?}", e.snapshot().code, e.snapshot().web);
                }
                "état" => println!("{:?}", e.snapshot()),
                path => last = e.send(None, vec![path.into()]).unwrap_or(0),
            }
        }
    });
    while let Some(event) = events.recv().await {
        if let Event::Note(n) = &event {
            println!("texte reçu : {:?}", engine.note_text(n.id));
        }
        if let Event::Transfer(t) = event
            && !matches!(t.phase, Phase::Active)
        {
            println!("{:?} {:?} {} {:.0} Mo/s {:?}", t.direction, t.phase, t.label, t.speed / 1e6, t.error);
        }
    }
}
