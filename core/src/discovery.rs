//! Annonce et recherche sur le réseau local, avec mDNS.

use crate::lang::Lang;
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};
use std::net::{IpAddr, SocketAddr};

const SERVICE: &str = "_skydrop._tcp.local.";

#[derive(Clone, Debug)]
pub struct Found {
    /// Identifiant annoncé. Il ne prouve rien : seuls TLS et le code le font.
    pub id: String,
    pub name: String,
    pub addrs: Vec<SocketAddr>,
}

pub enum Change {
    Seen(Found),
    Gone(String),
}

pub struct Discovery {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Discovery {
    /// Doit être appelé depuis tokio.
    pub fn start(
        id: String,
        name: &str,
        port: u16,
        on_change: impl Fn(Change) + Send + Sync + 'static,
    ) -> Result<Self, mdns_sd::Error> {
        let daemon = ServiceDaemon::new()?;
        // Tout passe en IPv4.
        daemon.disable_interface(IfKind::IPv6)?;
        let short: String = name.chars().take(60).collect();
        let props = [("id", id.as_str()), ("name", short.as_str())];
        let info = ServiceInfo::new(SERVICE, &id, &format!("skydrop-{id}.local."), "", port, &props[..])?
            .enable_addr_auto();
        let fullname = info.get_fullname().to_owned();
        daemon.register(info)?;
        let events = daemon.browse(SERVICE)?;
        tokio::spawn(async move {
            while let Ok(event) = events.recv_async().await {
                match event {
                    ServiceEvent::ServiceResolved(s) => {
                        let Some(found_id) = s.get_property_val_str("id").map(str::to_owned) else { continue };
                        if found_id == id {
                            continue;
                        }
                        let name = s.get_property_val_str("name").unwrap_or_default();
                        let addrs = s
                            .get_addresses_v4()
                            .into_iter()
                            .map(|a| SocketAddr::new(IpAddr::V4(a), s.get_port()))
                            .collect();
                        on_change(Change::Seen(Found { id: found_id, name: clean_name(name), addrs }));
                    }
                    ServiceEvent::ServiceRemoved(_, full) => {
                        on_change(Change::Gone(full.split('.').next().unwrap_or("").to_owned()));
                    }
                    _ => {}
                }
            }
        });
        Ok(Discovery { daemon, fullname })
    }

    /// Prévient le réseau qu'on s'en va.
    pub fn stop(&self) {
        if let Ok(done) = self.daemon.unregister(&self.fullname) {
            let _ = done.recv_timeout(std::time::Duration::from_millis(300));
        }
        let _ = self.daemon.shutdown();
    }
}

/// Un nom venu du réseau est affiché : on le garde court et sans caractère de contrôle.
pub fn clean_name(raw: &str) -> String {
    let s: String = raw.chars().filter(|c| !c.is_control()).take(60).collect();
    if s.trim().is_empty() { Lang::current().pick("Ordinateur", "Computer").into() } else { s.trim().to_owned() }
}
