use std::{
    collections::{HashMap, HashSet},
    fs, io,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use quinn::{Connection, RecvStream, SendStream, VarInt};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::{
    io::{Join, join},
    sync::{Notify, Semaphore, watch},
    task::JoinSet,
    time::{Instant, sleep, timeout},
};

use seam_core::{Agent, ComputerId, ComputerName, Obstacle, Permission, Permissions};
use seam_keys::Identity;

use crate::{
    attempt::{Attempt, PairingError, PairingState, TIME_TO_PAIR},
    callers::Callers,
    discovery::{Discovery, Nearby, Sighting},
    frame::{
        LONGEST_FROM_A_PAIRED_COMPUTER, fits, is_short_enough, receive, receive_payload,
        receive_up_to, send, send_payload,
    },
    links::{Link, Links, Run, close_as_unpaired},
    pairing::{ChannelBinding, Meeting, propose, respond},
    remote::{
        LONGEST_WAIT_FOR_THE_PERSON, RemoteAnswer, RemoteReply, RemoteRequest, TIME_ON_THE_WAY,
        ThisComputer,
    },
    secure::{Proven, Purpose, SecureEndpoint, prove},
    share::ShareStream,
    trust::{Trusted, TrustedComputers},
};

pub const DEFAULT_PORT: u16 = 24820;

const DONE: VarInt = VarInt::from_u32(0);
const REFUSED: VarInt = VarInt::from_u32(1);
const TIME_TO_CONNECT: Duration = Duration::from_secs(3);
const TIME_TO_GREET: Duration = Duration::from_secs(5);
const TIME_TO_FIND: Duration = Duration::from_secs(4);
const TIME_TO_SAY_GOODBYE: Duration = Duration::from_secs(2);
const TIME_TO_STATE_A_REQUEST: Duration = Duration::from_secs(5);
const TIME_TO_TRANSFER: Duration = Duration::from_secs(120);
const REQUESTS_AT_ONCE_FROM_ONE_COMPUTER: usize = 4;
const PAUSE_BETWEEN_DIALS: Duration = Duration::from_secs(2);
const SHARED_POINTER_FIRST: i32 = 10;
const SHORTEST_PAUSE: Duration = Duration::from_millis(200);

pub struct Settings {
    pub folder: PathBuf,
    pub name: ComputerName,
    pub listen: SocketAddr,
    pub this_computer: Box<dyn ThisComputer>,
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
pub struct PairedComputer {
    pub id: ComputerId,
    pub name: ComputerName,
    pub connected: bool,
    pub may: Permissions,
}

#[derive(Serialize, Deserialize)]
struct Decision {
    codes_match: bool,
}

#[derive(Serialize, Deserialize)]
struct Greeting {
    run: Run,
}

#[derive(Serialize, Deserialize)]
enum Outcome {
    Obstacle(Obstacle),
    Reply(RemoteReply),
}

struct State {
    trusted: TrustedComputers,
    links: Links,
    nearby: HashMap<ComputerId, Nearby>,
    attempt: Attempt,
    places: HashMap<(ComputerId, bool), Arc<Semaphore>>,
    unpaired_since_the_code: HashSet<ComputerId>,
}

struct Shared {
    id: ComputerId,
    name: ComputerName,
    run: Run,
    secure: SecureEndpoint,
    discovers: bool,
    this_computer: Box<dyn ThisComputer>,
    state: Mutex<State>,
    dial_now: Notify,
    pairing_replaced: Notify,
    links_made: watch::Sender<u64>,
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
        let run = random_run().map_err(listening)?;
        let discovery = if settings.listen.ip().is_loopback() {
            None
        } else {
            let started = Discovery::start(identity.id, &settings.name, port);
            Some(started.map_err(StartError::Discovery)?)
        };

        let shared = Arc::new(Shared {
            id: identity.id,
            name: settings.name,
            run,
            secure,
            discovers: discovery.is_some(),
            this_computer: settings.this_computer,
            state: Mutex::new(State {
                trusted,
                links: Links::default(),
                nearby: HashMap::new(),
                attempt: Attempt::none(),
                places: HashMap::new(),
                unpaired_since_the_code: HashSet::new(),
            }),
            dial_now: Notify::new(),
            pairing_replaced: Notify::new(),
            links_made: watch::Sender::new(0),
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
            may: self.shared.this_computer.permissions_of(computer.id),
        };
        state.trusted.all().iter().map(describe).collect()
    }

    pub fn this_computer(&self) -> (&ComputerName, ComputerId) {
        (&self.shared.name, self.shared.id)
    }

    pub fn links_made(&self) -> watch::Receiver<u64> {
        self.shared.links_made.subscribe()
    }

    pub async fn ask(
        &self,
        computer: ComputerId,
        request: &RemoteRequest,
    ) -> Result<RemoteAnswer, Obstacle> {
        let connection = self
            .shared
            .state()
            .links
            .connection_to(computer)
            .ok_or(Obstacle::NotConnected)?;
        let exchange = async {
            let (mut send_half, mut recv) = connection.open_bi().await?;
            send(&mut send_half, request).await?;
            let outcome = receive_up_to(LONGEST_FROM_A_PAIRED_COMPUTER, &mut recv).await?;
            io::Result::Ok((outcome, recv))
        };
        let time_to_answer = request.time_to_answer() + TIME_ON_THE_WAY;
        let Ok(Ok((outcome, mut recv))) = timeout(time_to_answer, exchange).await else {
            return Err(Obstacle::NoAnswer);
        };
        match outcome {
            Outcome::Reply(reply) => {
                match timeout(TIME_TO_TRANSFER, receive_payload(&mut recv)).await {
                    Ok(Ok(payload)) => Ok(RemoteAnswer { reply, payload }),
                    _ => Err(Obstacle::Failed {
                        reason: "the connection broke off or was too slow".to_owned(),
                    }),
                }
            }
            Outcome::Obstacle(obstacle) => Err(obstacle.made_safe_to_show()),
        }
    }

    pub fn link_to(&self, computer: ComputerId) -> Option<usize> {
        let connection = self.shared.state().links.connection_to(computer)?;
        Some(connection.stable_id())
    }

    pub async fn share_with(&self, computer: ComputerId) -> Result<ShareStream, Obstacle> {
        let connection = self
            .shared
            .state()
            .links
            .connection_to(computer)
            .ok_or(Obstacle::NotConnected)?;
        let request = RemoteRequest::Share;
        let asking = async {
            let (mut send_half, mut recv) = connection.open_bi().await?;
            let _ = send_half.set_priority(SHARED_POINTER_FIRST);
            send(&mut send_half, &request).await?;
            let outcome = receive(&mut recv).await?;
            io::Result::Ok((send_half, recv, outcome))
        };
        match timeout(request.time_to_answer() + TIME_ON_THE_WAY, asking).await {
            Ok(Ok((send_half, recv, Outcome::Reply(RemoteReply::Allowed)))) => {
                Ok(ShareStream::new(send_half, recv))
            }
            Ok(Ok((_, _, Outcome::Obstacle(obstacle)))) => Err(obstacle),
            _ => Err(Obstacle::NoAnswer),
        }
    }

    pub async fn stop(&self) {
        let endpoint = &self.shared.secure.endpoint;
        endpoint.close(DONE, b"stopped");
        let _ = timeout(TIME_TO_SAY_GOODBYE, endpoint.wait_idle()).await;
    }

    pub fn unpair(&self, computer: ComputerId) -> io::Result<bool> {
        let mut state = self.shared.state();
        state.unpaired_since_the_code.insert(computer);
        state.links.cut(computer);
        state.places.retain(|(from, _), _| *from != computer);
        state.trusted.forget(computer)
    }

    pub fn wait_to_pair(&self) {
        let as_name = self.shared.name.clone();
        let number = self.shared.new_attempt(PairingState::Waiting { as_name });
        let shared = Arc::clone(&self.shared);
        tokio::spawn(async move {
            let reason = tokio::select! {
                () = sleep(TIME_TO_PAIR) => PairingError::TooLate,
                () = shared.unwatched() => PairingError::Unwatched,
                () = shared.replaced(number) => return,
            };
            shared.state().attempt.stop_waiting(number, &reason);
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
        self.shared.state().attempt.look()
    }

    pub fn answer_pairing(&self, about: &str, codes_match: bool) {
        self.shared.state().attempt.answer(about, codes_match);
    }
}

#[cfg(test)]
impl Network {
    pub fn notice(&self, nearby: Nearby) {
        self.shared.state().nearby.insert(nearby.id, nearby);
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
        let number = self.state().attempt.restart(started);
        self.pairing_replaced.notify_waiters();
        number
    }

    async fn replaced(&self, number: u64) {
        loop {
            let replaced = self.pairing_replaced.notified();
            if !self.state().attempt.is(number) {
                return;
            }
            replaced.await;
        }
    }

    async fn unwatched(&self) {
        while !self.state().attempt.is_unwatched() {
            sleep(SHORTEST_PAUSE).await;
        }
    }

    async fn finish_attempt(
        &self,
        number: u64,
        pairing: impl Future<Output = Result<ComputerName, PairingError>>,
    ) {
        let result = tokio::select! {
            result = pairing => result,
            () = sleep(TIME_TO_PAIR) => Err(PairingError::TooLate),
            () = self.unwatched() => Err(PairingError::Unwatched),
            () = self.replaced(number) => return,
        };
        self.state().attempt.finish(number, result);
    }

    async fn call_to_pair(
        self: &Arc<Self>,
        computer: &str,
        number: u64,
    ) -> Result<ComputerName, PairingError> {
        let addresses = self.find(computer).await?;
        let proven = self
            .dial_any(addresses, Purpose::Pairing, |_| true)
            .await
            .ok_or(PairingError::NoAnswer)?;
        if proven.id == self.id {
            return Err(PairingError::Itself);
        }
        let exchange = async {
            let binding = binding_of(&proven)?;
            let (send_half, recv) = proven.connection.open_bi().await?;
            let mut stream = join(recv, send_half);
            let meeting = propose(&mut stream, &binding, &self.name).await?;
            io::Result::Ok((stream, meeting))
        };
        let Ok(Ok((stream, meeting))) = timeout(TIME_TO_GREET, exchange).await else {
            return Err(PairingError::Stopped);
        };
        self.compare(&proven, stream, meeting, number).await
    }

    async fn answer_pairing_call(&self, proven: Proven) {
        if !self.state().attempt.is_waiting() {
            proven.connection.close(REFUSED, b"not waiting to pair");
            return;
        }
        let greeting = async {
            let (send_half, recv) = proven.connection.accept_bi().await?;
            let mut stream = join(recv, send_half);
            let proposal = receive(&mut stream).await?;
            io::Result::Ok((stream, proposal))
        };
        let Ok(Ok((mut stream, proposal))) = timeout(TIME_TO_GREET, greeting).await else {
            return;
        };
        let Some(number) = self.state().attempt.take_call() else {
            proven.connection.close(REFUSED, b"not waiting to pair");
            return;
        };
        let exchange = async {
            let binding = binding_of(&proven)?;
            respond(&mut stream, &binding, &self.name, proposal).await
        };
        let Ok(Ok(meeting)) = timeout(TIME_TO_GREET, exchange).await else {
            let as_name = self.name.clone();
            self.state().attempt.call_broke_off(number, as_name);
            return;
        };
        let comparison = self.compare(&proven, stream, meeting, number);
        self.finish_attempt(number, comparison).await;
    }

    async fn compare(
        &self,
        proven: &Proven,
        stream: Join<RecvStream, SendStream>,
        meeting: Meeting,
        number: u64,
    ) -> Result<ComputerName, PairingError> {
        let Meeting { other, code } = meeting;
        let answered = {
            let mut state = self.state();
            state.unpaired_since_the_code.remove(&proven.id);
            state
                .attempt
                .compare(number, other.clone(), code)
                .ok_or(PairingError::Stopped)?
        };
        let (mut recv, mut send_half) = stream.into_inner();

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
            let codes_match = answered.await.map_err(|_| PairingError::Stopped)?;
            refused_here.store(!codes_match, Ordering::Relaxed);
            send(&mut send_half, &Decision { codes_match })
                .await
                .map_err(|_| PairingError::Stopped)?;
            let _ = send_half.finish();
            let arrived = timeout(TIME_TO_SAY_GOODBYE, send_half.stopped()).await;
            match (codes_match, arrived) {
                (false, _) => Err(PairingError::RefusedHere),
                (true, Ok(Ok(None))) => Ok(()),
                (true, _) => Err(PairingError::Stopped),
            }
        };
        let decided = tokio::try_join!(there, here);
        let connection = proven.connection.clone();
        tokio::spawn(async move { timeout(TIME_TO_SAY_GOODBYE, connection.closed()).await });
        decided.map_err(|error| {
            if refused_here.load(Ordering::Relaxed) {
                PairingError::RefusedHere
            } else {
                error
            }
        })?;

        {
            let mut state = self.state();
            if state.unpaired_since_the_code.contains(&proven.id) {
                return Err(PairingError::Unpaired);
            }
            state
                .trusted
                .trust(Trusted {
                    id: proven.id,
                    name: other.clone(),
                    addresses: vec![address_of(proven)],
                })
                .map_err(PairingError::NotSaved)?;
        }
        self.dial_now.notify_one();
        Ok(other)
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
            .filter(|nearby| nearby.id != self.id && nearby.name.matches_ignoring_case(computer));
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
        is_wanted: impl Fn(ComputerId) -> bool,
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
                if is_wanted(proven.id) {
                    return Some(proven);
                }
                proven
                    .connection
                    .close(REFUSED, b"another computer was expected");
            }
        }
        None
    }

    async fn answer_callers(self: Arc<Self>) {
        let callers = Callers::default();
        let mut calls = JoinSet::new();
        while let Some(incoming) = self.secure.endpoint.accept().await {
            while calls.try_join_next().is_some() {}
            if !incoming.remote_address_validated() {
                let _ = incoming.retry();
                continue;
            }
            let Some(admission) = callers.admit(incoming.remote_address().ip()) else {
                incoming.refuse();
                continue;
            };
            let shared = Arc::clone(&self);
            calls.spawn(async move {
                let _admission = admission;
                let handshake = async { prove(incoming.await?) };
                if let Ok(Ok(proven)) = timeout(TIME_TO_GREET, handshake).await {
                    match proven.purpose {
                        Purpose::Paired => shared.answer_paired_call(proven).await,
                        Purpose::Pairing => shared.answer_pairing_call(proven).await,
                    }
                }
            });
        }
    }

    async fn answer_paired_call(self: &Arc<Self>, proven: Proven) {
        if !self.state().trusted.contains(proven.id) {
            proven.connection.close(REFUSED, b"not paired");
            return;
        }
        let greeting = async {
            let (mut send_half, mut recv) = proven.connection.accept_bi().await?;
            let greeting: Greeting = receive(&mut recv).await?;
            send(&mut send_half, &Greeting { run: self.run }).await?;
            io::Result::Ok(greeting)
        };
        if let Ok(Ok(greeting)) = timeout(TIME_TO_GREET, greeting).await {
            let dialled_by = proven.id;
            self.link(proven, dialled_by, greeting.run);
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
            sleep(SHORTEST_PAUSE).await;
            let _ = timeout(PAUSE_BETWEEN_DIALS, self.dial_now.notified()).await;
        }
    }

    async fn call_paired(self: Arc<Self>, computer: Trusted) {
        let mut addresses = computer.addresses;
        if let Some(nearby) = self.state().nearby.get(&computer.id) {
            addresses.extend(&nearby.addresses);
        }
        addresses.sort_unstable();
        addresses.dedup();
        let is_it = |id| id == computer.id;
        let Some(proven) = self.dial_any(addresses, Purpose::Paired, is_it).await else {
            return;
        };
        let greeting = async {
            let (mut send_half, mut recv) = proven.connection.open_bi().await?;
            send(&mut send_half, &Greeting { run: self.run }).await?;
            receive::<Greeting>(&mut recv).await
        };
        if let Ok(Ok(greeting)) = timeout(TIME_TO_GREET, greeting).await {
            self.link(proven, self.id, greeting.run);
        }
    }

    fn link(self: &Arc<Self>, proven: Proven, dialled_by: ComputerId, run_of_the_other: Run) {
        let address = address_of(&proven);
        let mut state = self.state();
        let was_unpaired_meanwhile = !state.trusted.contains(proven.id);
        if was_unpaired_meanwhile {
            return close_as_unpaired(&proven.connection);
        }
        tokio::spawn(Arc::clone(self).answer_requests(proven.id, proven.connection.clone()));
        let link = Link {
            connection: proven.connection,
            dialled_by,
            run_of_the_other,
        };
        if state.links.add_unless_duplicate(proven.id, link) {
            let _ = state.trusted.reached_at(proven.id, address);
            self.links_made.send_modify(|count| *count += 1);
        }
    }

    async fn answer_requests(self: Arc<Self>, from: ComputerId, connection: Connection) {
        while let Ok((send_half, recv)) = connection.accept_bi().await {
            tokio::spawn(Arc::clone(&self).answer_request(from, send_half, recv));
        }
    }

    async fn answer_request(
        self: Arc<Self>,
        from: ComputerId,
        mut send_half: SendStream,
        mut recv: RecvStream,
    ) -> io::Result<()> {
        let stated = receive_up_to(LONGEST_FROM_A_PAIRED_COMPUTER, &mut recv);
        let request: RemoteRequest = timeout(TIME_TO_STATE_A_REQUEST, stated).await??;
        if request == RemoteRequest::Share {
            let (outcome, _) = self.outcome_of(from, request).await;
            timeout(TIME_TO_GREET, send(&mut send_half, &outcome)).await??;
            if matches!(outcome, Outcome::Reply(_)) {
                let _ = send_half.set_priority(SHARED_POINTER_FIRST);
                let stream = ShareStream::new(send_half, recv);
                self.this_computer.be_shared_by(stream).await;
            }
            return Ok(());
        }
        let place = Arc::clone(
            self.state()
                .places
                .entry((from, request.may_wait_for_the_person()))
                .or_insert_with(|| Arc::new(Semaphore::new(REQUESTS_AT_ONCE_FROM_ONE_COMPUTER))),
        );
        let ends_with_its_asker = request.ends_with_its_asker();
        let outcome = async {
            match place.try_acquire() {
                Ok(_place) => self.outcome_of(from, request).await,
                Err(_) if request.is_short() => self.outcome_of(from, request).await,
                Err(_) => failed("too many requests at once"),
            }
        };
        let (outcome, payload) = tokio::select! {
            outcome = outcome => outcome,
            _ = send_half.stopped(), if ends_with_its_asker => {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
        };
        let answer = async {
            send(&mut send_half, &outcome).await?;
            if matches!(outcome, Outcome::Reply(_)) {
                send_payload(&mut send_half, &payload).await?;
            }
            Ok(())
        };
        timeout(TIME_TO_TRANSFER, answer).await?
    }

    async fn outcome_of(&self, from: ComputerId, request: RemoteRequest) -> (Outcome, Vec<u8>) {
        let Some(known_as) = self.state().trusted.name_of(from).cloned() else {
            return failed("the computers are not paired any more");
        };
        if let Some(permission) = request.needs()
            && !self.may(from, permission)
        {
            return without_payload(Obstacle::Refused {
                permission,
                known_as,
            });
        }
        let time_to_answer = request.time_to_answer();
        if request == RemoteRequest::StopAgents {
            self.this_computer.stop_agents(&known_as);
            return (Outcome::Reply(RemoteReply::Allowed), Vec::new());
        }
        let agent_named = |name| Agent {
            name,
            computer: from,
            computer_name: known_as,
        };
        let answering = match request {
            RemoteRequest::Check { .. } | RemoteRequest::Share | RemoteRequest::StopAgents => {
                return (Outcome::Reply(RemoteReply::Allowed), Vec::new());
            }
            RemoteRequest::Agree(theirs) => {
                let agreed = self.this_computer.agree_with(*theirs);
                return (
                    Outcome::Reply(RemoteReply::Agreed(Box::new(agreed))),
                    Vec::new(),
                );
            }
            RemoteRequest::Pointer => {
                let pointer = self.this_computer.pointer_is_on();
                return (Outcome::Reply(RemoteReply::Pointer(pointer)), Vec::new());
            }
            RemoteRequest::ShowName => {
                self.this_computer.show_name();
                return (Outcome::Reply(RemoteReply::Allowed), Vec::new());
            }
            RemoteRequest::Presence => {
                let presence = self.this_computer.presence();
                return (Outcome::Reply(RemoteReply::Presence(presence)), Vec::new());
            }
            RemoteRequest::Clipboard(request) => self.this_computer.share_clipboard(from, request),
            RemoteRequest::Screenshot { agent, monitor } => self
                .this_computer
                .take_screenshot(agent_named(agent), monitor),
            RemoteRequest::Look { agent, look } => {
                self.this_computer.look(agent_named(agent), look)
            }
            RemoteRequest::Act { agent, act } => self.this_computer.act(agent_named(agent), act),
            RemoteRequest::UseRealInput {
                agent,
                act,
                wait_seconds,
            } => {
                let wait =
                    Duration::from_secs(wait_seconds.into()).min(LONGEST_WAIT_FOR_THE_PERSON);
                self.this_computer
                    .use_real_input(agent_named(agent), act, wait)
            }
        };
        match timeout(time_to_answer, answering).await {
            Ok(Ok(RemoteAnswer { reply, payload }))
                if fits(&payload) && is_short_enough(&reply) =>
            {
                (Outcome::Reply(reply), payload)
            }
            Ok(Ok(_)) => failed("the answer is too large to send"),
            Ok(Err(obstacle)) => without_payload(obstacle),
            Err(_) => {
                failed("it took too long, and part of it may have happened. Look before you go on")
            }
        }
    }

    fn may(&self, from: ComputerId, permission: Permission) -> bool {
        self.this_computer
            .permissions_of(from)
            .contains(&permission)
    }

    async fn notice_nearby(self: Arc<Self>, mut discovery: Discovery) {
        while let Some(sighting) = discovery.next().await {
            let mut state = self.state();
            match sighting {
                Sighting::Gone(id) => {
                    state.nearby.remove(&id);
                }
                Sighting::Seen(nearby) => {
                    let id = nearby.id;
                    let is_news = state.nearby.get(&id) != Some(&nearby);
                    state.nearby.insert(id, nearby);
                    if is_news && state.trusted.contains(id) && !state.links.is_up(id) {
                        self.dial_now.notify_one();
                    }
                }
            }
        }
    }
}

fn failed(reason: &str) -> (Outcome, Vec<u8>) {
    without_payload(Obstacle::failed(reason))
}

fn without_payload(obstacle: Obstacle) -> (Outcome, Vec<u8>) {
    (Outcome::Obstacle(obstacle), Vec::new())
}

fn random_run() -> io::Result<Run> {
    let mut run = [0; 8];
    SystemRandom::new()
        .fill(&mut run)
        .map_err(|_| io::Error::other("no random numbers are available"))?;
    Ok(Run(u64::from_be_bytes(run)))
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
