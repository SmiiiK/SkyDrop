//! Fichier de plus de 4 Go. Seul dans son programme, pour mesurer la mémoire.
mod common;
use common::*;
use skydrop_core::Phase;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "écrit 4,5 Go sur le disque : cargo test --release -- --ignored"]
async fn plus_de_4_go_sans_remplir_la_memoire() {
    let (mut a, mut b) = couple().await;
    let size = 4_500_000_123u64;
    let path = a.dir.path().join("énorme.iso");
    let mut f = File::create(&path).unwrap();
    f.set_len(size).unwrap();
    f.seek(SeekFrom::Start(size - 3)).unwrap();
    f.write_all(b"fin").unwrap();
    drop(f);
    let start = std::time::Instant::now();
    a.engine.send(vec![path]);
    let (s, r) = tokio::join!(a.finished(), b.finished());
    assert_eq!((s.phase, r.phase), (Phase::Done, Phase::Done), "{s:?} {r:?}");
    let secs = start.elapsed().as_secs_f64();
    let mut f = File::open(&r.paths[0]).unwrap();
    assert_eq!(f.metadata().unwrap().len(), size);
    f.seek(SeekFrom::End(-3)).unwrap();
    let mut end = String::new();
    f.read_to_string(&mut end).unwrap();
    assert_eq!(end, "fin");
    println!("{:.0} Mo/s, envoi et réception compris", size as f64 / 1e6 / secs);
    #[cfg(unix)]
    {
        // SAFETY : structure remplie par le système.
        let peak = unsafe {
            let mut u: libc::rusage = std::mem::zeroed();
            libc::getrusage(libc::RUSAGE_SELF, &mut u);
            u.ru_maxrss as u64 / if cfg!(target_os = "macos") { 1024 * 1024 } else { 1024 }
        };
        println!("mémoire maximale : {peak} Mo pour les deux côtés");
        assert!(peak < 150, "{peak} Mo");
    }
}
