use std::{
    io,
    net::{SocketAddr, UdpSocket},
    sync::Arc,
    time::Duration,
};

use quinn::{
    ClientConfig, Connection, Endpoint, EndpointConfig, IdleTimeout, ServerConfig, TokioRuntime,
    TransportConfig, VarInt,
    crypto::rustls::{HandshakeData, QuicClientConfig, QuicServerConfig},
};
use rustls::{
    DigitallySignedStruct, DistinguishedName, Error, SignatureScheme,
    client::{
        AlwaysResolvesClientRawPublicKeys, Resumption,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{CryptoProvider, verify_tls13_signature_with_raw_key},
    pki_types::{CertificateDer, ServerName, SubjectPublicKeyInfoDer, UnixTime},
    server::{
        AlwaysResolvesServerRawPublicKeys,
        danger::{ClientCertVerified, ClientCertVerifier},
    },
    version::TLS13,
};
use socket2::{Domain, Protocol, Socket, Type};

use crate::{computer::ComputerId, identity::Identity};

const SILENCE_THAT_MEANS_GONE: Duration = Duration::from_secs(9);
const SIGN_OF_LIFE: Duration = Duration::from_secs(3);
const STREAMS_PER_CONNECTION: u32 = 4;
const STREAM_WINDOW: u32 = 32 * 1024;
const CONNECTION_WINDOW: u32 = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Pairing,
    Paired,
}

impl Purpose {
    const ALL: [Self; 2] = [Self::Pairing, Self::Paired];

    const fn protocol(self) -> &'static [u8] {
        match self {
            Self::Pairing => b"seam-pairing/1",
            Self::Paired => b"seam/1",
        }
    }
}

pub struct SecureEndpoint {
    pub endpoint: Endpoint,
    pairing: ClientConfig,
    paired: ClientConfig,
    dual_stack: bool,
}

pub struct Proven {
    pub connection: Connection,
    pub id: ComputerId,
    pub purpose: Purpose,
}

impl SecureEndpoint {
    pub fn listen(address: SocketAddr, identity: &Identity) -> io::Result<Self> {
        let endpoint = Endpoint::new(
            EndpointConfig::default(),
            Some(server_config(identity)?),
            bind(address)?,
            Arc::new(TokioRuntime),
        )?;
        Ok(Self {
            endpoint,
            pairing: client_config(identity, Purpose::Pairing)?,
            paired: client_config(identity, Purpose::Paired)?,
            dual_stack: address.is_ipv6(),
        })
    }

    pub async fn dial(&self, address: SocketAddr, purpose: Purpose) -> io::Result<Proven> {
        let config = match purpose {
            Purpose::Pairing => &self.pairing,
            Purpose::Paired => &self.paired,
        };
        let connection = self
            .endpoint
            .connect_with(config.clone(), self.reachable(address), "seam")
            .map_err(io::Error::other)?
            .await?;
        prove(connection)
    }

    fn reachable(&self, address: SocketAddr) -> SocketAddr {
        match address {
            SocketAddr::V4(v4) if self.dual_stack => {
                SocketAddr::new(v4.ip().to_ipv6_mapped().into(), v4.port())
            }
            other => other,
        }
    }
}

pub fn prove(connection: Connection) -> io::Result<Proven> {
    let missing = || io::Error::other("the other computer did not prove who it is");
    let keys = connection
        .peer_identity()
        .and_then(|keys| keys.downcast::<Vec<CertificateDer<'static>>>().ok())
        .ok_or_else(missing)?;
    let key = keys.first().ok_or_else(missing)?;
    let id = ComputerId::of_public_key(key);
    let protocol = connection
        .handshake_data()
        .and_then(|data| data.downcast::<HandshakeData>().ok())
        .and_then(|data| data.protocol)
        .ok_or_else(missing)?;
    let purpose = Purpose::ALL
        .into_iter()
        .find(|purpose| purpose.protocol() == protocol)
        .ok_or_else(missing)?;
    Ok(Proven {
        connection,
        id,
        purpose,
    })
}

fn bind(address: SocketAddr) -> io::Result<UdpSocket> {
    let socket = Socket::new(
        Domain::for_address(address),
        Type::DGRAM,
        Some(Protocol::UDP),
    )?;
    if address.is_ipv6() {
        socket.set_only_v6(false)?;
    }
    socket.bind(&address.into())?;
    Ok(socket.into())
}

fn transport() -> io::Result<Arc<TransportConfig>> {
    let mut transport = TransportConfig::default();
    let silence = IdleTimeout::try_from(SILENCE_THAT_MEANS_GONE).map_err(io::Error::other)?;
    transport
        .max_idle_timeout(Some(silence))
        .keep_alive_interval(Some(SIGN_OF_LIFE))
        .max_concurrent_bidi_streams(VarInt::from_u32(STREAMS_PER_CONNECTION))
        .max_concurrent_uni_streams(VarInt::from_u32(0))
        .stream_receive_window(VarInt::from_u32(STREAM_WINDOW))
        .receive_window(VarInt::from_u32(CONNECTION_WINDOW))
        .datagram_receive_buffer_size(None);
    Ok(Arc::new(transport))
}

fn server_config(identity: &Identity) -> io::Result<ServerConfig> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut tls = rustls::ServerConfig::builder_with_provider(Arc::clone(&provider))
        .with_protocol_versions(&[&TLS13])
        .map_err(io::Error::other)?
        .with_client_cert_verifier(Arc::new(HoldsItsKey(provider)))
        .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(
            Arc::clone(&identity.key),
        )));
    tls.alpn_protocols = Purpose::ALL
        .map(|purpose| purpose.protocol().to_vec())
        .to_vec();
    let quic = QuicServerConfig::try_from(tls).map_err(io::Error::other)?;
    let mut config = ServerConfig::with_crypto(Arc::new(quic));
    config.transport_config(transport()?);
    Ok(config)
}

fn client_config(identity: &Identity, purpose: Purpose) -> io::Result<ClientConfig> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut tls = rustls::ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_protocol_versions(&[&TLS13])
        .map_err(io::Error::other)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(HoldsItsKey(provider)))
        .with_client_cert_resolver(Arc::new(AlwaysResolvesClientRawPublicKeys::new(
            Arc::clone(&identity.key),
        )));
    tls.alpn_protocols = vec![purpose.protocol().to_vec()];
    tls.resumption = Resumption::disabled();
    let quic = QuicClientConfig::try_from(tls).map_err(io::Error::other)?;
    let mut config = ClientConfig::new(Arc::new(quic));
    config.transport_config(transport()?);
    Ok(config)
}

#[derive(Debug)]
struct HoldsItsKey(Arc<CryptoProvider>);

impl HoldsItsKey {
    fn check(
        &self,
        message: &[u8],
        key: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature_with_raw_key(
            message,
            &SubjectPublicKeyInfoDer::from(key.as_ref()),
            signature,
            &self.0.signature_verification_algorithms,
        )
    }

    fn schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn only_tls13() -> Error {
    Error::General("only TLS 1.3 is spoken here".to_owned())
}

impl ServerCertVerifier for HoldsItsKey {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(only_tls13())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        key: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.check(message, key, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}

impl ClientCertVerifier for HoldsItsKey {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(only_tls13())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        key: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.check(message, key, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}
