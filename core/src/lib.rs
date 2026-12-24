//! Cœur de SkyDrop : découverte, liaison, connexion chiffrée et transferts.
//! Aucune dépendance à l'interface, pour pouvoir tout tester seul.

mod devices;
mod discovery;
mod engine;
mod error;
mod fsx;
mod identity;
mod inbox;
mod lang;
mod names;
mod outbox;
mod pairing;
mod runway;
mod tls;
mod web_tls;
mod wire;

pub use devices::MAX_DEVICES;
pub use engine::{Assets, Config, DeviceView, Direction, Engine, Event, Events, Note, Phase, Snapshot, Transfer, Web, DEFAULT_PORT, WEB_PORT};
pub use error::Error;
pub use lang::Lang;
pub use outbox::{Lent, Source};
