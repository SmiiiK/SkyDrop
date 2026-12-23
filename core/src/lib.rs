//! Cœur de SkyDrop : découverte, liaison, connexion chiffrée et transferts.
//! Aucune dépendance à l'interface, pour pouvoir tout tester seul.

mod discovery;
mod engine;
mod error;
mod fsx;
mod identity;
mod inbox;
mod names;
mod outbox;
mod pairing;
mod tls;
mod wire;

pub use engine::{Config, Direction, Engine, Event, Events, Note, Phase, Snapshot, Transfer, DEFAULT_PORT};
pub use error::Error;
