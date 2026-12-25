use std::{
    collections::HashMap,
    fs, io,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use quinn::VarInt;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::{
    io::join,
    sync::{Notify, oneshot},
    task::JoinSet,
    time::{Instant, sleep, timeout},
};

use crate::{
    computer::{ComputerId, ComputerName},
    discovery::{Discovery, Nearby},
    frame::{receive, send},
    identity::Identity,
    links::{Link, Links},
    pairing::{ChannelBinding, Meeting, PairingCode, propose, respond},
    secure::{Proven, Purpose, SecureEndpoint, prove},
    trust::{Trusted, TrustedComputers},
};

pub const DEFAULT_PORT: u16 = 24820;

const NOT_PAIRED: VarInt = VarInt::from_u32(1);
const DONE: VarInt = VarInt::from_u32(0);
const TIME_TO_CONNECT: Duration = Duration::from_secs(3);
const TIME_TO_GREET: Duration = Duration::from_secs(5);
const TIME_TO_FIND: Duration = Duration::from_secs(4);
const TIME_TO_PAIR: Duration = Duration::from_secs(120);
const TIME_TO_SAY_GOODBYE: Duration = Duration::from_secs(2);
const PAUSE_BETWEEN_DIALS: Duration = Duration::from_secs(2);
const HANDSHAKES_AT_ONCE: usize = 32;

pub struct Settings {
    pub folder: PathBuf,
    pub name: ComputerName,
    pub listen: SocketAddr,
}

#[derive(Debug, Error)]
pub enum StartError {
    #[error("cannot use {0}: {1}")]
    Folder(PathBuf, io::Error),
    #[error("cannot listen on {0}: {1}")]
    Listen(SocketAddr, io::Error),
    #[error("cannot look for computers on the local network: {0}")]
    Discovery(io::Error),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingState {
    Idle,
    Waiting {
        as_name: ComputerName,
    },
    Connecting,
    Compare {
        computer: ComputerName,
        code: PairingCode,
    },
    Paired {
        computer: ComputerName,
    },
    Failed {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedComputer {
    pub id: ComputerId,
    pub name: ComputerName,
    pub connected: bool,
}

#[derive(Debug, Error)]
enum PairingError {
    #[error("no computer named {0} answered on the local network, and it is not a known address")]
    NotFound(String),
    #[error("more than one computer is named {0}. Use its address instead")]
    Ambiguous(String),
    #[error("the other computer did not answer")]
    NoAnswer,
    #[error("the other computer is not waiting to pair, or stopped")]
    Stopped,
    #[error("that is this computer")]
    Itself,
    #[error("you said the codes differ")]
    RefusedHere,
    #[error("the other computer said the codes differ")]
    RefusedThere,
    #[error("nobody answered within {} seconds", TIME_TO_PAIR.as_secs())]
    TooLate,
    #[error("the pairing could not be saved: {0}")]
    NotSaved(io::Error),
}

#[derive(Serialize, Deserialize)]
struct Decision {
    codes_match: bool,
}

#[derive(Serialize, Deserialize)]
struct Greeting {}

struct Attempt {
    number: u64,
    state: PairingState,
    answer: Option<oneshot::Sender<bool>>,
}

struct State {
    trusted: TrustedComputers,
    links: Links,
    nearby: HashMap<ComputerId, Nearby>,
    attempt: Attempt,
}

struct Shared {
    id: ComputerId,
    name: ComputerName,
    secure: SecureEndpoint,
    discovers: bool,
    state: Mutex<State>,
    dial_now: Notify,
    pairing_replaced: Notify,
}

pub struct Network {
    shared: Arc<Shared>,
    _background: JoinSet<()>,
}

impl Network {
    pub fn start(settings: Settings) -> Result<Self, StartError> {
        let folder = &settings.folder;
        let in_folder = |error| StartError::Folder(folder.clone(), error);
        fs::create_dir_all(folder).map_err(in_folder)?;
        let identity = Identity::load_or_create(folder).map_err(in_folder)?;
        let trusted = TrustedComputers::load(folder).map_err(in_folder)?;

        let listening = |error| StartError::Listen(settings.listen, error);
        let secure = SecureEndpoint::listen(settings.listen, &identity).map_err(listening)?;
        let port = secure.endpoint.local_addr().map_err(listening)?.port();
        let discovery = if settings.listen.ip().is_loopback() {
            None
        } else {
            let started = Discovery::start(identity.id, &settings.name, port);
            Some(started.map_err(StartError::Discovery)?)
        };

        let shared = Arc::new(Shared {
            id: identity.id,
            name: settings.name,
            secure,
            discovers: discovery.is_some(),
            state: Mutex::new(State {
                trusted,
                links: Links::default(),
                nearby: HashMap::new(),
                attempt: Attempt {
                    number: 0,
                    state: PairingState::Idle,
                    answer: None,
                },
            }),
            dial_now: Notify::new(),
            pairing_replaced: Notify::new(),
        });
        let mut background = JoinSet::new();
        background.spawn(Arc::clone(&shared).answer_callers());
        background.spawn(Arc::clone(&shared).keep_dialling());
        if let Some(discovery) = discovery {
            background.spawn(Arc::clone(&shared).notice_nearby(discovery));
        }
        Ok(Self {
            shared,
            _background: background,
        })
    }

    pub fn address(&self) -> io::Result<SocketAddr> {
        self.shared.secure.endpoint.local_addr()
    }

    pub fn computers(&self) -> Vec<PairedComputer> {
        let state = self.shared.state();
        let describe = |computer: &Trusted| PairedComputer {
            id: computer.id,
            name: computer.name.clone(),
            connected: state.links.is_up(computer.id),
        };
        state.trusted.all().iter().map(describe).collect()
    }

    pub fn wait_to_pair(&self) {
        let as_name = self.shared.name.clone();
        let number = self.shared.new_attempt(PairingState::Waiting { as_name });
        let shared = Arc::clone(&self.shared);
        tokio::spawn(async move {
            tokio::select! {
                () = sleep(TIME_TO_PAIR) => {}
                () = shared.replaced(number) => return,
            }
            let mut state = shared.state();
            let waiting = matches!(state.attempt.state, PairingState::Waiting { .. });
            if state.attempt.number == number && waiting {
                state.attempt.state = failed(&PairingError::TooLate);
            }
        });
    }

    pub fn pair_with(&self, computer: &str) {
        let number = self.shared.new_attempt(PairingState::Connecting);
        let shared = Arc::clone(&self.shared);
        let computer = computer.to_owned();
        tokio::spawn(async move {
            let call = shared.call_to_pair(&computer, number);
            shared.finish_attempt(number, call).await;
        });
    }

    pub fn pairing(&self) -> PairingState {
        self.shared.state().attempt.state.clone()
    }

    pub fn answer_pairing(&self, about: &str, codes_match: bool) {
        let attempt = &mut self.shared.state().attempt;
        let shown = match &attempt.state {
            PairingState::Compare { code, .. } => code.to_string(),
            _ => return,
        };
        if shown == about
            && let Some(answer) = attempt.answer.take()
        {
            let _ = answer.send(codes_match);
        }
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        self.shared.new_attempt(PairingState::Idle);
        self.shared.secure.endpoint.close(DONE, b"stopped");
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn new_attempt(&self, started: PairingState) -> u64 {
        let number = {
            let attempt = &mut self.state().attempt;
            attempt.number += 1;
            attempt.state = started;
            attempt.answer = None;
            attempt.number
        };
        self.pairing_replaced.notify_waiters();
        number
    }

    async fn replaced(&self, number: u64) {
        loop {
            let replaced = self.pairing_replaced.notified();
            if self.state().attempt.number != number {
                return;
            }
            replaced.await;
        }
    }

    async fn finish_attempt(
        &self,
        number: u64,
        pairing: impl Future<Output = Result<ComputerName, PairingError>>,
    ) {
        let result = tokio::select! {
            result = timeout(TIME_TO_PAIR, pairing) => {
                result.unwrap_or(Err(PairingError::TooLate))
            }
            () = self.replaced(number) => return,
        };
        let mut state = self.state();
        if state.attempt.number == number {
            state.attempt.answer = None;
            state.attempt.state = match result {
                Ok(computer) => PairingState::Paired { computer },
                Err(error) => failed(&error),
            };
        }
    }

    async fn call_to_pair(
        self: &Arc<Self>,
        computer: &str,
        number: u64,
    ) -> Result<ComputerName, PairingError> {
        let addresses = self.find(computer).await?;
        let proven = self
            .dial_any(addresses, Purpose::Pairing)
            .await
            .ok_or(PairingError::NoAnswer)?;
        if proven.id == self.id {
            return Err(PairingError::Itself);
        }
        let (send, recv) = proven
            .connection
            .open_bi()
            .await
            .map_err(|_| PairingError::Stopped)?;
        let mut stream = join(recv, send);
        let meeting = match binding_of(&proven) {
            Ok(binding) => propose(&mut stream, &binding, &self.name).await,
            Err(error) => Err(error),
        }
        .map_err(|_| PairingError::Stopped)?;
        self.compare(&proven, stream, meeting, number).await
    }

    async fn answer_pairing_call(self: Arc<Self>, proven: Proven) {
        let greeted = timeout(TIME_TO_GREET, async {
            let (send, recv) = proven.connection.accept_bi().await?;
            let mut stream = join(recv, send);
            let proposal = receive(&mut stream).await?;
            io::Result::Ok((stream, proposal))
        });
        let Ok(Ok((mut stream, proposal))) = greeted.await else {
            return;
        };
        let Some(number) = self.stop_waiting() else {
            proven.connection.close(NOT_PAIRED, b"not waiting to pair");
            return;
        };
        let pairing = async {
            let meeting = match binding_of(&proven) {
                Ok(binding) => respond(&mut stream, &binding, &self.name, proposal).await,
                Err(error) => Err(error),
            }
            .map_err(|_| PairingError::Stopped)?;
            self.compare(&proven, stream, meeting, number).await
        };
        self.finish_attempt(number, pairing).await;
    }

    fn stop_waiting(&self) -> Option<u64> {
        let attempt = &mut self.state().attempt;
        if !matches!(attempt.state, PairingState::Waiting { .. }) {
            return None;
        }
        attempt.state = PairingState::Connecting;
        Some(attempt.number)
    }

    async fn compare(
        &self,
        proven: &Proven,
        stream: tokio::io::Join<quinn::RecvStream, quinn::SendStream>,
        meeting: Meeting,
        number: u64,
    ) -> Result<ComputerName, PairingError> {
        let (mut recv, mut send_half) = stream.into_inner();
        let (answer, mut answered) = oneshot::channel();
        {
            let attempt = &mut self.state().attempt;
            if attempt.number != number {
                return Err(PairingError::Stopped);
            }
            attempt.answer = Some(answer);
            attempt.state = PairingState::Compare {
                computer: meeting.other.clone(),
                code: meeting.code,
            };
        }

        let refused_here = AtomicBool::new(false);
        let there = async {
            let decision: Decision = receive(&mut recv)
                .await
                .map_err(|_| PairingError::Stopped)?;
            if decision.codes_match {
                Ok(())
            } else {
                Err(PairingError::RefusedThere)
            }
        };
        let here = async {
            let codes_match = (&mut answered).await.map_err(|_| PairingError::Stopped)?;
            refused_here.store(!codes_match, Ordering::Relaxed);
            send(&mut send_half, &Decision { codes_match })
                .await
                .map_err(|_| PairingError::Stopped)?;
            let _ = send_half.finish();
            let _ = timeout(TIME_TO_SAY_GOODBYE, send_half.stopped()).await;
            if codes_match {
                Ok(())
            } else {
                Err(PairingError::RefusedHere)
            }
        };
        tokio::try_join!(there, here).map_err(|error| {
            if refused_here.load(Ordering::Relaxed) {
                PairingError::RefusedHere
            } else {
                error
            }
        })?;

        self.state()
            .trusted
            .trust(Trusted {
                id: proven.id,
                name: meeting.other.clone(),
                address: address_of(proven),
            })
            .map_err(PairingError::NotSaved)?;
        self.dial_now.notify_one();
        Ok(meeting.other)
    }

    async fn find(&self, computer: &str) -> Result<Vec<SocketAddr>, PairingError> {
        if let Ok(address) = computer.parse::<SocketAddr>() {
            return Ok(vec![address]);
        }
        if let Ok(address) = computer.parse::<IpAddr>() {
            return Ok(vec![SocketAddr::new(address, DEFAULT_PORT)]);
        }
        let deadline = Instant::now() + TIME_TO_FIND;
        while self.discovers && Instant::now() < deadline {
            if let Some(addresses) = self.nearby_named(computer)? {
                return Ok(addresses);
            }
            sleep(Duration::from_millis(100)).await;
        }
        let host = if computer.contains(':') {
            computer.to_owned()
        } else {
            format!("{computer}:{DEFAULT_PORT}")
        };
        match tokio::net::lookup_host(host).await {
            Ok(addresses) => Ok(addresses.collect()),
            Err(_) => Err(PairingError::NotFound(computer.to_owned())),
        }
    }

    fn nearby_named(&self, computer: &str) -> Result<Option<Vec<SocketAddr>>, PairingError> {
        let state = self.state();
        let mut named = state
            .nearby
            .values()
            .filter(|nearby| nearby.id != self.id && nearby.name.is(computer));
        match (named.next(), named.next()) {
            (Some(one), None) => Ok(Some(one.addresses.clone())),
            (Some(_), Some(_)) => Err(PairingError::Ambiguous(computer.to_owned())),
            _ => Ok(None),
        }
    }

    async fn dial_any(
        self: &Arc<Self>,
        addresses: Vec<SocketAddr>,
        purpose: Purpose,
    ) -> Option<Proven> {
        let mut calls = JoinSet::new();
        for address in addresses {
            let shared = Arc::clone(self);
            calls.spawn(async move {
                let call = shared.secure.dial(address, purpose);
                timeout(TIME_TO_CONNECT, call).await.ok()?.ok()
            });
        }
        while let Some(ended) = calls.join_next().await {
            if let Ok(Some(proven)) = ended {
                return Some(proven);
            }
        }
        None
    }

    async fn answer_callers(self: Arc<Self>) {
        let mut callers = JoinSet::new();
        while let Some(incoming) = self.secure.endpoint.accept().await {
            while callers.try_join_next().is_some() {}
            if callers.len() >= HANDSHAKES_AT_ONCE {
                incoming.refuse();
                continue;
            }
            let shared = Arc::clone(&self);
            callers.spawn(async move {
                let handshake = async { prove(incoming.await?) };
                if let Ok(Ok(proven)) = timeout(TIME_TO_GREET, handshake).await {
                    match proven.purpose {
                        Purpose::Paired => shared.answer_paired_call(proven).await,
                        Purpose::Pairing => {
                            tokio::spawn(shared.answer_pairing_call(proven));
                        }
                    }
                }
            });
        }
    }

    async fn answer_paired_call(&self, proven: Proven) {
        if !self.state().trusted.contains(proven.id) {
            proven.connection.close(NOT_PAIRED, b"not paired");
            return;
        }
        let greeted = timeout(TIME_TO_GREET, async {
            let (mut send_half, mut recv) = proven.connection.accept_bi().await?;
            let _: Greeting = receive(&mut recv).await?;
            send(&mut send_half, &Greeting {}).await
        });
        if let Ok(Ok(())) = greeted.await {
            let dialled_by = proven.id;
            self.link(proven, dialled_by);
        }
    }

    async fn keep_dialling(self: Arc<Self>) {
        loop {
            let missing: Vec<_> = {
                let state = self.state();
                let down = |computer: &&Trusted| !state.links.is_up(computer.id);
                state.trusted.all().iter().filter(down).cloned().collect()
            };
            let mut calls = JoinSet::new();
            for computer in missing {
                calls.spawn(Arc::clone(&self).call_paired(computer));
            }
            while calls.join_next().await.is_some() {}
            let _ = timeout(PAUSE_BETWEEN_DIALS, self.dial_now.notified()).await;
        }
    }

    async fn call_paired(self: Arc<Self>, computer: Trusted) {
        let mut addresses = vec![computer.address];
        if let Some(nearby) = self.state().nearby.get(&computer.id) {
            addresses.extend(&nearby.addresses);
        }
        let Some(proven) = self.dial_any(addresses, Purpose::Paired).await else {
            return;
        };
        if proven.id != computer.id {
            proven
                .connection
                .close(NOT_PAIRED, b"another computer was expected");
            return;
        }
        let greeted = timeout(TIME_TO_GREET, async {
            let (mut send_half, mut recv) = proven.connection.open_bi().await?;
            send(&mut send_half, &Greeting {}).await?;
            receive::<Greeting>(&mut recv).await
        });
        if let Ok(Ok(_)) = greeted.await {
            self.link(proven, self.id);
        }
    }

    fn link(&self, proven: Proven, dialled_by: ComputerId) {
        let address = address_of(&proven);
        let mut state = self.state();
        let link = Link {
            connection: proven.connection,
            dialled_by,
        };
        if state.links.add(proven.id, link) {
            let _ = state.trusted.moved(proven.id, address);
        }
    }

    async fn notice_nearby(self: Arc<Self>, discovery: Discovery) {
        while let Some(nearby) = discovery.next().await {
            let mut state = self.state();
            let wanted = state.trusted.contains(nearby.id) && !state.links.is_up(nearby.id);
            state.nearby.insert(nearby.id, nearby);
            if wanted {
                self.dial_now.notify_one();
            }
        }
    }
}

fn failed(error: &PairingError) -> PairingState {
    PairingState::Failed {
        reason: error.to_string(),
    }
}

fn address_of(proven: &Proven) -> SocketAddr {
    let address = proven.connection.remote_address();
    SocketAddr::new(address.ip().to_canonical(), address.port())
}

fn binding_of(proven: &Proven) -> io::Result<ChannelBinding> {
    let mut binding = ChannelBinding::default();
    proven
        .connection
        .export_keying_material(&mut binding, b"EXPORTER-seam-pairing", b"")
        .map_err(|_| io::Error::other("this connection cannot be told apart from others"))?;
    Ok(binding)
}
