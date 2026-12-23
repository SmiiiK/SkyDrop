//! La piste : un seul transfert à la fois, quel que soit le sens ou l'appareil.
//!
//! Tout transfert doit la réserver avant de commencer, et la rend tout seul en
//! disparaissant. C'est la seule règle à respecter pour que rien ne se croise.

use std::sync::{Arc, Mutex, PoisonError};
use tokio::sync::Notify;

#[derive(Clone, Debug, PartialEq)]
pub struct Holder {
    pub device: String,
    pub name: String,
}

struct Inner {
    holder: Mutex<Option<Holder>>,
    freed: Notify,
    changed: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub struct Runway(Arc<Inner>);

/// Réservation en cours. La laisser tomber libère la piste.
pub struct Hold(Arc<Inner>);

impl Runway {
    /// `changed` est appelé à chaque réservation et à chaque libération.
    pub fn new(changed: impl Fn() + Send + Sync + 'static) -> Self {
        Runway(Arc::new(Inner { holder: Mutex::default(), freed: Notify::new(), changed: Box::new(changed) }))
    }

    pub fn holder(&self) -> Option<Holder> {
        self.0.holder.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn try_hold(&self, device: &str, name: &str) -> Option<Hold> {
        {
            let mut h = self.0.holder.lock().unwrap_or_else(PoisonError::into_inner);
            if h.is_some() {
                return None;
            }
            *h = Some(Holder { device: device.to_owned(), name: name.to_owned() });
        }
        (self.0.changed)();
        Some(Hold(self.0.clone()))
    }

    pub async fn hold(&self, device: &str, name: &str) -> Hold {
        loop {
            // Inscrit avant de regarder : une libération entre les deux n'est pas perdue.
            let mut freed = std::pin::pin!(self.0.freed.notified());
            freed.as_mut().enable();
            if let Some(h) = self.try_hold(device, name) {
                return h;
            }
            freed.await;
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        *self.0.holder.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.0.freed.notify_waiters();
        (self.0.changed)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    #[tokio::test(flavor = "multi_thread")]
    async fn jamais_deux_a_la_fois() {
        let runway = Runway::new(|| {});
        let (inside, turns) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let all: Vec<_> = (0..200)
            .map(|n| {
                let (runway, inside, turns) = (runway.clone(), inside.clone(), turns.clone());
                tokio::spawn(async move {
                    let _hold = runway.hold(&n.to_string(), "x").await;
                    assert_eq!(inside.fetch_add(1, SeqCst), 0);
                    tokio::task::yield_now().await;
                    inside.fetch_sub(1, SeqCst);
                    turns.fetch_add(1, SeqCst);
                })
            })
            .collect();
        for one in all {
            one.await.unwrap();
        }
        assert_eq!((turns.load(SeqCst), runway.holder()), (200, None));
        let hold = runway.try_hold("a", "A").unwrap();
        assert!(runway.try_hold("b", "B").is_none());
        assert_eq!(runway.holder().unwrap().name, "A");
        drop(hold);
        assert!(runway.try_hold("b", "B").is_some());
    }
}
