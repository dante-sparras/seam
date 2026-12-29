use std::{
    io::{self, Read, Write},
    sync::Arc,
};

use rustls::{
    ClientConfig, ClientConnection, Connection, ServerConfig, ServerConnection,
    client::{AlwaysResolvesClientRawPublicKeys, Resumption},
    pki_types::ServerName,
    server::AlwaysResolvesServerRawPublicKeys,
    version::TLS13,
};
use seam_core::ComputerId;

use crate::{
    identity::{Identity, id_of},
    verify::HoldsItsKey,
};

const PROTOCOL: &[u8] = b"seam-share/1";

pub struct Sealed(Connection);

impl Sealed {
    pub fn by(identity: &Identity) -> io::Result<Self> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut config = ClientConfig::builder_with_provider(Arc::clone(&provider))
            .with_protocol_versions(&[&TLS13])
            .map_err(io::Error::other)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(HoldsItsKey(provider)))
            .with_client_cert_resolver(Arc::new(AlwaysResolvesClientRawPublicKeys::new(
                Arc::clone(&identity.key),
            )));
        config.alpn_protocols = vec![PROTOCOL.to_vec()];
        config.resumption = Resumption::disabled();
        let name = ServerName::try_from("seam").map_err(io::Error::other)?;
        let connection = ClientConnection::new(Arc::new(config), name).map_err(io::Error::other)?;
        Ok(Self(connection.into()))
    }

    pub fn for_anyone() -> io::Result<Self> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let identity = Identity::for_once()?;
        let mut config = ServerConfig::builder_with_provider(Arc::clone(&provider))
            .with_protocol_versions(&[&TLS13])
            .map_err(io::Error::other)?
            .with_client_cert_verifier(Arc::new(HoldsItsKey(provider)))
            .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(
                identity.key,
            )));
        config.alpn_protocols = vec![PROTOCOL.to_vec()];
        config.send_tls13_tickets = 0;
        let connection = ServerConnection::new(Arc::new(config)).map_err(io::Error::other)?;
        Ok(Self(connection.into()))
    }

    pub fn proven(&self) -> Option<ComputerId> {
        if self.0.is_handshaking() {
            return None;
        }
        let key = self.0.peer_certificates()?.first()?;
        Some(id_of(key))
    }

    pub fn put_in(&mut self, message: &[u8]) -> io::Result<()> {
        self.0.writer().write_all(message)
    }

    pub fn to_send(&mut self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        while self.0.wants_write() {
            self.0.write_tls(&mut bytes)?;
        }
        Ok(bytes)
    }

    pub fn open(&mut self, mut bytes: &[u8]) -> io::Result<Vec<u8>> {
        let mut opened = Vec::new();
        while !bytes.is_empty() {
            if self.0.read_tls(&mut bytes)? == 0 {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            self.0.process_new_packets().map_err(io::Error::other)?;
            match self.0.reader().read_to_end(&mut opened) {
                Err(error) if error.kind() != io::ErrorKind::WouldBlock => return Err(error),
                _ => {}
            }
        }
        Ok(opened)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn pass(from: &mut Sealed, to: &mut Sealed) -> io::Result<Vec<u8>> {
        to.open(&from.to_send()?)
    }

    fn meet(caller: &mut Sealed, answerer: &mut Sealed) {
        for _ in 0..4 {
            pass(caller, answerer).unwrap();
            pass(answerer, caller).unwrap();
        }
    }

    #[test]
    fn the_answerer_knows_who_sealed_each_message() {
        let folder = tempfile::tempdir().unwrap();
        let identity = Identity::load_or_create(folder.path()).unwrap();
        let (mut main, mut hands) = (
            Sealed::by(&identity).unwrap(),
            Sealed::for_anyone().unwrap(),
        );
        assert_eq!(hands.proven(), None);
        meet(&mut main, &mut hands);

        assert_eq!(hands.proven(), Some(identity.id));
        main.put_in(b"move").unwrap();
        main.put_in(b"click").unwrap();
        assert_eq!(pass(&mut main, &mut hands).unwrap(), b"moveclick");
        hands.put_in(b"reached").unwrap();
        assert_eq!(pass(&mut hands, &mut main).unwrap(), b"reached");
    }

    #[test]
    fn a_message_that_was_changed_or_repeated_on_the_way_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let identity = Identity::load_or_create(folder.path()).unwrap();
        for spoil in [
            |bytes: &mut Vec<u8>| {
                let last = bytes.len() - 1;
                bytes[last] ^= 1;
            },
            |bytes: &mut Vec<u8>| bytes.extend_from_slice(&bytes.clone()),
        ] {
            let (mut main, mut hands) = (
                Sealed::by(&identity).unwrap(),
                Sealed::for_anyone().unwrap(),
            );
            meet(&mut main, &mut hands);
            main.put_in(b"click").unwrap();
            let mut bytes = main.to_send().unwrap();
            spoil(&mut bytes);

            assert!(hands.open(&bytes).is_err());
        }
    }

    #[test]
    fn nothing_is_read_after_the_sealer_said_goodbye() {
        let folder = tempfile::tempdir().unwrap();
        let identity = Identity::load_or_create(folder.path()).unwrap();
        let (mut main, mut hands) = (
            Sealed::by(&identity).unwrap(),
            Sealed::for_anyone().unwrap(),
        );
        meet(&mut main, &mut hands);
        main.0.send_close_notify();
        let mut bytes = main.to_send().unwrap();
        bytes.extend([0; 40_000]);

        assert!(hands.open(&bytes).is_err());
    }

    #[test]
    fn someone_else_is_known_as_someone_else() {
        let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let main = Identity::load_or_create(folders[0].path()).unwrap();
        let other = Identity::load_or_create(folders[1].path()).unwrap();
        let (mut calling, mut hands) = (Sealed::by(&other).unwrap(), Sealed::for_anyone().unwrap());
        meet(&mut calling, &mut hands);

        assert_ne!(hands.proven(), Some(main.id));
        assert_eq!(hands.proven(), Some(other.id));
    }
}
