use std::{collections::HashMap, io, net::SocketAddr};

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};

use crate::computer::{ComputerId, ComputerName};

const SERVICE: &str = "_seam._udp.local.";
const ID: &str = "id";
const NAME: &str = "name";
const LABEL_LENGTH: usize = 32;

#[derive(Clone, Debug)]
pub struct Nearby {
    pub id: ComputerId,
    pub name: ComputerName,
    pub addresses: Vec<SocketAddr>,
}

pub struct Discovery {
    daemon: ServiceDaemon,
    events: mdns_sd::Receiver<ServiceEvent>,
}

impl Discovery {
    pub fn start(id: ComputerId, name: &ComputerName, port: u16) -> io::Result<Self> {
        let daemon = ServiceDaemon::new().map_err(io::Error::other)?;
        let id = id.to_string();
        let label = &id[..LABEL_LENGTH];
        let properties = HashMap::from([
            (ID.to_owned(), id.clone()),
            (NAME.to_owned(), name.to_string()),
        ]);
        let host = format!("{label}.local.");
        let info = ServiceInfo::new(SERVICE, label, &host, "", port, properties)
            .map_err(io::Error::other)?
            .enable_addr_auto();
        daemon.register(info).map_err(io::Error::other)?;
        let events = daemon.browse(SERVICE).map_err(io::Error::other)?;
        Ok(Self { daemon, events })
    }

    pub async fn next(&self) -> Option<Nearby> {
        loop {
            if let ServiceEvent::ServiceResolved(service) = self.events.recv_async().await.ok()? {
                let id = service.get_property_val_str(ID).map(str::parse);
                let name = service.get_property_val_str(NAME).map(str::parse);
                let (Some(Ok(id)), Some(Ok(name))) = (id, name) else {
                    continue;
                };
                let port = service.get_port();
                let addresses = service
                    .get_addresses()
                    .iter()
                    .map(|address| SocketAddr::new(address.to_ip_addr(), port))
                    .filter(|address| !is_link_local_v6(address))
                    .collect();
                return Some(Nearby {
                    id,
                    name,
                    addresses,
                });
            }
        }
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

fn is_link_local_v6(address: &SocketAddr) -> bool {
    matches!(address, SocketAddr::V6(v6) if v6.ip().is_unicast_link_local())
}
