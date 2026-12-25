use std::{collections::HashMap, io, net::SocketAddr};

use mdns_sd::{ResolvedService, ServiceDaemon, ServiceEvent, ServiceInfo};

use crate::computer::{ComputerId, ComputerName};

const SERVICE: &str = "_seam._udp.local.";
const ID: &str = "id";
const NAME: &str = "name";
const LABEL_LENGTH: usize = 32;
const MOST_COMPUTERS: usize = 256;

const MOST_ADDRESSES: usize = 8;

pub enum Sighting {
    Seen(Nearby),
    Gone(ComputerId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nearby {
    pub id: ComputerId,
    pub name: ComputerName,
    pub addresses: Vec<SocketAddr>,
}

pub struct Discovery {
    daemon: ServiceDaemon,
    events: mdns_sd::Receiver<ServiceEvent>,
    known: HashMap<String, ComputerId>,
}

impl Discovery {
    pub fn start(id: ComputerId, name: &ComputerName, port: u16) -> io::Result<Self> {
        let daemon = ServiceDaemon::new().map_err(io::Error::other)?;
        let label = label_of(id);
        let properties = HashMap::from([
            (ID.to_owned(), id.to_string()),
            (NAME.to_owned(), name.to_string()),
        ]);
        let host = format!("{label}.local.");
        let info = ServiceInfo::new(SERVICE, &label, &host, "", port, properties)
            .map_err(io::Error::other)?
            .enable_addr_auto();
        daemon.register(info).map_err(io::Error::other)?;
        let events = daemon.browse(SERVICE).map_err(io::Error::other)?;
        Ok(Self {
            daemon,
            events,
            known: HashMap::new(),
        })
    }

    pub async fn next(&mut self) -> Option<Sighting> {
        loop {
            match self.events.recv_async().await.ok()? {
                ServiceEvent::ServiceResolved(service) => {
                    if let Some(nearby) = read(&service) {
                        let fullname = service.get_fullname().to_owned();
                        if self.known.len() < MOST_COMPUTERS || self.known.contains_key(&fullname) {
                            self.known.insert(fullname, nearby.id);
                            return Some(Sighting::Seen(nearby));
                        }
                    }
                }
                ServiceEvent::ServiceRemoved(_, fullname) => {
                    if let Some(id) = self.known.remove(&fullname) {
                        return Some(Sighting::Gone(id));
                    }
                }
                _ => {}
            }
        }
    }
}

fn read(service: &ResolvedService) -> Option<Nearby> {
    let id: ComputerId = service.get_property_val_str(ID)?.parse().ok()?;
    let name = service.get_property_val_str(NAME)?.parse().ok()?;
    if !service.get_fullname().starts_with(&label_of(id)) {
        return None;
    }
    let mut addresses: Vec<_> = service
        .get_addresses()
        .iter()
        .map(|address| SocketAddr::new(address.to_ip_addr(), service.get_port()))
        .filter(|address| !is_link_local_v6(address))
        .collect();
    addresses.sort_unstable();
    addresses.truncate(MOST_ADDRESSES);
    Some(Nearby {
        id,
        name,
        addresses,
    })
}

fn label_of(id: ComputerId) -> String {
    let mut label = id.to_string();
    label.truncate(LABEL_LENGTH);
    label
}

impl Drop for Discovery {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

fn is_link_local_v6(address: &SocketAddr) -> bool {
    matches!(address, SocketAddr::V6(v6) if v6.ip().is_unicast_link_local())
}
