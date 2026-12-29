#![allow(clippy::unwrap_used)]

use std::{
    net::{SocketAddr, UdpSocket},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU16, AtomicUsize, Ordering},
    },
    time::Duration,
};

use seam_core::{
    Act, Agent, AgentName, ComputerId, Effect, Field, Look, Monitor, Obstacle, Permission,
    Permissions, Presence, RealAct, Screenshot, Seen, Shared, USUAL_IDLE_TIME,
};
use seam_net::{
    Answering, Network, PairingState, RemoteAnswer, RemoteReply, RemoteRequest, Settings,
    ShareStream, ThisComputer,
};
use tempfile::TempDir;
use tokio::time::{Instant, sleep};

const TIME_FOR_QUIC_TO_LET_GO_OF_THE_PORT: Duration = Duration::from_secs(10);
const FIRST_PORT: u16 = 20_000;
const PORTS_PER_RUN: u16 = 200;
const LONG_ENOUGH_TO_DIAL_TWICE: Duration = Duration::from_secs(5);

type Allowed = Arc<Mutex<Permissions>>;

struct Pretend(Allowed);

static REAL_INPUTS_THAT_HAPPENED: AtomicUsize = AtomicUsize::new(0);
static SLOW_ACTS_THAT_HAPPENED: AtomicUsize = AtomicUsize::new(0);
const SLOW: &str = "a slow text";
static ACTS_AFTER_UNPAIRING: AtomicUsize = AtomicUsize::new(0);
const UNPAIRED_MEANWHILE: &str = "a text from a computer that is unpaired meanwhile";

impl ThisComputer for Pretend {
    fn permissions_of(&self, _: ComputerId) -> Permissions {
        self.0.lock().unwrap().clone()
    }

    fn presence(&self) -> Presence {
        Presence::new(Duration::from_secs(42), USUAL_IDLE_TIME)
    }

    fn pointer_is_on(&self) -> Option<ComputerId> {
        None
    }

    fn be_shared_by(&self, _: ShareStream) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(async {})
    }

    fn agree_with(&self, theirs: Shared) -> Shared {
        theirs
    }

    fn look(&self, agent: Agent, look: Look) -> Answering {
        let length = match look {
            Look::Windows => 200_000,
            Look::Elements { .. } => 3_000_000,
        };
        Box::pin(async move {
            Ok(RemoteReply::Seen(Seen::Elements {
                tree: format!("{agent}: {}", "x".repeat(length)),
                is_complete: true,
            })
            .into())
        })
    }

    fn act(&self, _: Agent, act: Act) -> Answering {
        Box::pin(async move {
            if matches!(&act, Act::Type { text, .. } if text == SLOW) {
                sleep(Duration::from_secs(2)).await;
                SLOW_ACTS_THAT_HAPPENED.fetch_add(1, Ordering::SeqCst);
            }
            if matches!(&act, Act::Type { text, .. } if text == UNPAIRED_MEANWHILE) {
                sleep(Duration::from_secs(2)).await;
                ACTS_AFTER_UNPAIRING.fetch_add(1, Ordering::SeqCst);
            }
            Ok(RemoteReply::Done(Effect::Confirmed).into())
        })
    }

    fn use_real_input(&self, _: Agent, _: RealAct, wait: Duration) -> Answering {
        Box::pin(async move {
            sleep(wait).await;
            REAL_INPUTS_THAT_HAPPENED.fetch_add(1, Ordering::SeqCst);
            Err(Obstacle::PersonActive)
        })
    }

    fn show_name(&self) {}

    fn stop_agents(&self, _: &seam_core::ComputerName) {}

    fn share_clipboard(&self, _: ComputerId, _: seam_net::ClipboardRequest) -> Answering {
        Box::pin(std::future::ready(Err(Obstacle::NoAnswer)))
    }

    fn take_screenshot(&self, _: Agent, monitor: Option<u32>) -> Answering {
        Box::pin(async move {
            match monitor {
                None => Ok(picture()),
                Some(_) => Err(Obstacle::failed("there is no\u{1b}[31m such monitor")),
            }
        })
    }
}

fn picture() -> RemoteAnswer {
    let monitor = Monitor {
        number: 1,
        left: 0,
        top: 0,
        width: 3840,
        height: 2160,
        is_primary: true,
    };
    RemoteAnswer {
        reply: RemoteReply::Screenshot(Screenshot {
            monitor,
            monitors: vec![monitor],
        }),
        payload: (0..12_000_000_u32).map(|byte| byte as u8).collect(),
    }
}

struct Computer {
    allowed: Allowed,
    folder: TempDir,
    name: &'static str,
    network: Network,
}

impl Computer {
    fn new(name: &'static str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let allowed = Allowed::default();
        let network = Network::start(Settings {
            this_computer: Box::new(Pretend(Arc::clone(&allowed))),
            ..settings(&folder, name, &own_address())
        })
        .unwrap();
        Self {
            allowed,
            folder,
            name,
            network,
        }
    }

    fn restart(self) -> Self {
        let address = self.address().to_string();
        self.restart_at(&address)
    }

    fn restart_at(self, address: &str) -> Self {
        let Self {
            allowed,
            folder,
            name,
            network,
        } = self;
        drop(network);
        let network = start_when_free(&folder, name, address);
        Self {
            allowed,
            folder,
            name,
            network,
        }
    }

    fn address(&self) -> SocketAddr {
        self.network.address().unwrap()
    }

    fn connected(&self) -> Vec<(String, bool)> {
        let computers = self.network.computers().into_iter();
        computers
            .map(|computer| (computer.name.to_string(), computer.connected))
            .collect()
    }

    async fn code(&self) -> String {
        let shown = until("a code", || match self.network.pairing() {
            PairingState::Compare { code, .. } => Some(code.to_string()),
            _ => None,
        });
        shown.await
    }

    fn code_or_nothing(&self) -> String {
        match self.network.pairing() {
            PairingState::Compare { code, .. } => code.to_string(),
            _ => String::new(),
        }
    }

    async fn answer(&self, codes_match: bool) {
        let code = self.code().await;
        self.network.answer_pairing(&code, codes_match);
    }

    async fn failure(&self) -> String {
        let failed = until("a failure", || match self.network.pairing() {
            PairingState::Failed { reason } => Some(reason),
            _ => None,
        });
        failed.await
    }

    async fn until_connected_to(&self, name: &str) {
        let wanted = vec![(name.to_owned(), true)];
        until("a connection", || {
            (self.connected() == wanted).then_some(())
        })
        .await;
    }
}

fn own_address() -> String {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    let run = (std::process::id() % 100) as u16;
    loop {
        let port = FIRST_PORT + run * PORTS_PER_RUN + NEXT.fetch_add(1, Ordering::Relaxed);
        let address = format!("127.0.0.1:{port}");
        if UdpSocket::bind(&address).is_ok() {
            return address;
        }
    }
}

fn start_when_free(folder: &TempDir, name: &str, address: &str) -> Network {
    let asked = std::time::Instant::now();
    loop {
        match Network::start(settings(folder, name, address)) {
            Ok(network) => return network,
            Err(error) => assert!(
                asked.elapsed() < TIME_FOR_QUIC_TO_LET_GO_OF_THE_PORT,
                "{error}"
            ),
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn settings(folder: &TempDir, name: &str, address: &str) -> Settings {
    Settings {
        folder: folder.path().to_owned(),
        name: name.parse().unwrap(),
        listen: address.parse().unwrap(),
        this_computer: Box::new(Pretend(Allowed::default())),
    }
}

async fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < deadline, "{what} never came");
        sleep(Duration::from_millis(20)).await;
    }
}

async fn pair(desktop: &Computer, laptop: &Computer) {
    laptop.network.wait_to_pair();
    desktop.network.pair_with(&laptop.address().to_string());
    assert_eq!(desktop.code().await, laptop.code().await);
    desktop.answer(true).await;
    laptop.answer(true).await;
    desktop.until_connected_to("laptop").await;
    laptop.until_connected_to("desktop").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn computers_with_matching_codes_pair_and_stay_paired_after_a_restart() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));

    pair(&desktop, &laptop).await;
    let (desktop, laptop) = (desktop.restart(), laptop.restart());

    desktop.until_connected_to("laptop").await;
    laptop.until_connected_to("desktop").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_that_moved_is_found_by_the_one_that_did_not() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;

    let laptop = laptop.restart_at(&own_address());

    laptop.until_connected_to("desktop").await;
    desktop.until_connected_to("laptop").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn saying_the_codes_differ_on_either_side_pairs_neither() {
    for round in 0..20 {
        let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
        laptop.network.wait_to_pair();
        desktop.network.pair_with(&laptop.address().to_string());
        desktop.code().await;
        let (refused, other) = if round % 2 == 0 {
            (&desktop, &laptop)
        } else {
            (&laptop, &desktop)
        };

        refused.answer(false).await;

        assert_eq!(refused.failure().await, "you said the codes differ");
        assert_eq!(
            other.failure().await,
            "the other computer said the codes differ"
        );
        assert_eq!(desktop.connected(), []);
        assert_eq!(laptop.connected(), []);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn someone_in_the_middle_cannot_show_both_sides_the_same_code() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    let (fake_laptop, fake_desktop) = (Computer::new("laptop"), Computer::new("desktop"));

    fake_laptop.network.wait_to_pair();
    desktop
        .network
        .pair_with(&fake_laptop.address().to_string());
    laptop.network.wait_to_pair();
    fake_desktop
        .network
        .pair_with(&laptop.address().to_string());

    assert_ne!(desktop.code().await, laptop.code().await);
    fake_laptop.answer(true).await;
    fake_desktop.answer(true).await;
    desktop.answer(false).await;
    laptop.answer(false).await;

    desktop.failure().await;
    laptop.failure().await;
    for computer in [&desktop, &laptop, &fake_desktop, &fake_laptop] {
        assert_eq!(computer.connected(), []);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_yes_that_never_arrives_pairs_neither() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    laptop.network.wait_to_pair();
    desktop.network.pair_with(&laptop.address().to_string());
    laptop.code().await;
    desktop.answer(true).await;
    sleep(Duration::from_millis(100)).await;

    let desktop = desktop.restart_at(&own_address());
    laptop
        .network
        .answer_pairing(&laptop.code_or_nothing(), true);

    laptop.failure().await;
    assert_eq!(laptop.connected(), []);
    assert_eq!(desktop.connected(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_stops_waiting_when_nobody_looks_any_more() {
    let laptop = Computer::new("laptop");
    laptop.network.wait_to_pair();

    sleep(Duration::from_secs(6)).await;

    assert_eq!(laptop.failure().await, "nobody was looking at it any more");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_that_is_not_waiting_cannot_be_paired_with() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));

    desktop.network.pair_with(&laptop.address().to_string());

    assert_eq!(
        desktop.failure().await,
        "the other computer is not waiting to pair, or stopped"
    );
    assert_eq!(laptop.network.pairing(), PairingState::Idle);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_cannot_pair_with_itself() {
    let desktop = Computer::new("desktop");

    desktop.network.wait_to_pair();
    desktop.network.pair_with(&desktop.address().to_string());

    assert_eq!(desktop.failure().await, "that is this computer");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_that_forgot_the_pairing_refuses_the_one_that_remembers_it() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    let address = laptop.address().to_string();

    let Computer {
        allowed,
        folder,
        network,
        ..
    } = laptop;
    drop(network);
    std::fs::remove_file(folder.path().join("paired.json")).unwrap();
    let laptop = Computer {
        allowed,
        network: start_when_free(&folder, "laptop", &address),
        folder,
        name: "laptop",
    };
    sleep(LONG_ENOUGH_TO_DIAL_TWICE).await;

    assert_eq!(desktop.connected(), [("laptop".to_owned(), false)]);
    assert_eq!(laptop.connected(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_impostor_at_a_paired_computers_address_is_refused() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    let address = laptop.address().to_string();
    drop(laptop);

    let folder = tempfile::tempdir().unwrap();
    let impostor = start_when_free(&folder, "laptop", &address);
    sleep(LONG_ENOUGH_TO_DIAL_TWICE).await;

    assert_eq!(desktop.connected(), [("laptop".to_owned(), false)]);
    assert!(impostor.computers().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_attempt_replaces_the_one_before_it() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    laptop.network.wait_to_pair();
    desktop.network.pair_with(&laptop.address().to_string());
    desktop.code().await;
    laptop.code().await;

    desktop.network.wait_to_pair();

    laptop.failure().await;
    laptop.network.pair_with(&desktop.address().to_string());
    assert_eq!(laptop.code().await, desktop.code().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_about_an_older_code_counts_for_nothing() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    laptop.network.wait_to_pair();
    desktop.network.pair_with(&laptop.address().to_string());
    laptop.answer(true).await;

    desktop.network.answer_pairing("an older code", true);
    sleep(Duration::from_millis(300)).await;

    assert!(matches!(
        desktop.network.pairing(),
        PairingState::Compare { .. }
    ));
    assert_eq!(desktop.connected(), []);
    assert_eq!(laptop.connected(), []);
}

fn refused(permission: Permission, known_as: &str) -> Result<RemoteAnswer, Obstacle> {
    Err(Obstacle::Refused {
        permission,
        known_as: known_as.parse().unwrap(),
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_computer_may_do_only_what_the_other_allows_right_now() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    let laptop_id = laptop.network.this_computer().1;
    let ask = async |permission| {
        let request = RemoteRequest::Check { permission };
        desktop.network.ask(laptop_id, &request).await
    };

    assert_eq!(
        ask(Permission::See).await,
        refused(Permission::See, "desktop")
    );
    laptop.allowed.lock().unwrap().insert(Permission::See);
    assert_eq!(ask(Permission::See).await, Ok(RemoteReply::Allowed.into()));
    assert_eq!(
        ask(Permission::Control).await,
        refused(Permission::Control, "desktop")
    );
    laptop.allowed.lock().unwrap().clear();
    assert_eq!(
        ask(Permission::See).await,
        refused(Permission::See, "desktop")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn being_allowed_does_not_work_the_other_way_around() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    laptop.allowed.lock().unwrap().insert(Permission::See);

    let request = RemoteRequest::Check {
        permission: Permission::See,
    };
    let desktop_id = desktop.network.this_computer().1;

    assert_eq!(
        laptop.network.ask(desktop_id, &request).await,
        refused(Permission::See, "laptop")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_renamed_computer_is_told_the_name_the_other_still_uses() {
    let (mut desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    desktop.name = "renamed";
    let desktop = desktop.restart();
    desktop.until_connected_to("laptop").await;

    let request = RemoteRequest::Check {
        permission: Permission::See,
    };
    let laptop_id = laptop.network.this_computer().1;

    assert_eq!(
        desktop.network.ask(laptop_id, &request).await,
        refused(Permission::See, "desktop")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_that_is_gone_is_not_connected() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    let laptop_id = desktop.network.computers()[0].id;
    drop(laptop);
    until("the end of the link", || {
        (desktop.connected() == [("laptop".to_owned(), false)]).then_some(())
    })
    .await;

    let request = RemoteRequest::Check {
        permission: Permission::See,
    };

    assert_eq!(
        desktop.network.ask(laptop_id, &request).await,
        Err(Obstacle::NotConnected)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_picture_arrives_whole_only_when_seeing_is_allowed() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    let laptop_id = laptop.network.this_computer().1;
    let look = async |monitor| {
        let request = RemoteRequest::Screenshot {
            agent: "claude".parse().unwrap(),
            monitor,
        };
        desktop.network.ask(laptop_id, &request).await
    };

    laptop.allowed.lock().unwrap().insert(Permission::Control);
    assert_eq!(look(None).await, refused(Permission::See, "desktop"));
    laptop.allowed.lock().unwrap().insert(Permission::See);

    let seen = look(None)
        .await
        .map(|answer| (answer.reply, answer.payload.len()));
    assert_eq!(seen, Ok((picture().reply, picture().payload.len())));
    assert!(look(None).await == Ok(picture()));
    assert_eq!(
        look(Some(2)).await,
        Err(Obstacle::Failed {
            reason: "there is no [31m such monitor".to_owned()
        })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_cut_off_while_two_new_links_become_one() {
    let mut rounds = tokio::task::JoinSet::new();
    for _ in 0..12 {
        rounds.spawn(async {
            let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
            laptop.allowed.lock().unwrap().insert(Permission::See);
            pair(&desktop, &laptop).await;
            let laptop_id = laptop.network.this_computer().1;
            let request = RemoteRequest::Screenshot {
                agent: "claude".parse().unwrap(),
                monitor: None,
            };
            for _ in 0..3 {
                let answer = desktop.network.ask(laptop_id, &request).await;
                assert_eq!(answer.map(|answer| answer.payload.len()), Ok(12_000_000));
            }
        });
    }
    while let Some(round) = rounds.join_next().await {
        round.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn looking_needs_see_and_acting_needs_control() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    let laptop_id = laptop.network.this_computer().1;
    let agent: AgentName = "claude".parse().unwrap();
    let look = RemoteRequest::Look {
        agent: agent.clone(),
        look: Look::Windows,
    };
    let act = RemoteRequest::Act {
        agent,
        act: Act::Type {
            into: Field::Window(1),
            text: "a long text ".repeat(20_000),
        },
    };
    let ask = async |request| desktop.network.ask(laptop_id, request).await;

    assert_eq!(ask(&look).await, refused(Permission::See, "desktop"));
    assert_eq!(ask(&act).await, refused(Permission::Control, "desktop"));
    laptop.allowed.lock().unwrap().insert(Permission::See);
    assert_eq!(ask(&act).await, refused(Permission::Control, "desktop"));
    laptop.allowed.lock().unwrap().insert(Permission::Control);

    assert_eq!(
        ask(&act).await,
        Ok(RemoteReply::Done(Effect::Confirmed).into())
    );
    match ask(&look).await.map(|answer| answer.reply) {
        Ok(RemoteReply::Seen(Seen::Elements { tree, .. })) => {
            assert!(tree.starts_with("claude on desktop: ") && tree.len() > 200_000);
        }
        other => panic!("{other:?}"),
    }
    let too_much = RemoteRequest::Look {
        agent: "claude".parse().unwrap(),
        look: Look::Elements {
            window: 1,
            find: None,
        },
    };
    assert_eq!(
        ask(&too_much).await,
        Err(Obstacle::Failed {
            reason: "the answer is too large to send".to_owned()
        })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn where_the_person_is_active_is_told_only_to_those_who_may_see() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    let laptop_id = laptop.network.this_computer().1;
    let ask = async || {
        desktop
            .network
            .ask(laptop_id, &RemoteRequest::Presence)
            .await
    };

    laptop.allowed.lock().unwrap().insert(Permission::Control);
    assert_eq!(ask().await, refused(Permission::See, "desktop"));
    laptop.allowed.lock().unwrap().insert(Permission::See);

    let presence = Presence::new(Duration::from_secs(42), USUAL_IDLE_TIME);
    assert_eq!(ask().await, Ok(RemoteReply::Presence(presence).into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn real_input_that_nobody_waits_for_any_more_never_happens() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    let laptop_id = laptop.network.this_computer().1;
    let request = |wait_seconds| RemoteRequest::UseRealInput {
        agent: "claude".parse().unwrap(),
        act: RealAct::Type {
            text: "too late".to_owned(),
        },
        wait_seconds,
    };

    laptop.allowed.lock().unwrap().insert(Permission::See);
    assert_eq!(
        desktop.network.ask(laptop_id, &request(0)).await,
        refused(Permission::Control, "desktop")
    );
    laptop.allowed.lock().unwrap().insert(Permission::Control);
    let slow = request(2);
    let gave_up = tokio::time::timeout(
        Duration::from_millis(500),
        desktop.network.ask(laptop_id, &slow),
    );
    assert!(gave_up.await.is_err());
    sleep(Duration::from_secs(3)).await;
    assert_eq!(REAL_INPUTS_THAT_HAPPENED.load(Ordering::SeqCst), 0);

    assert_eq!(
        desktop.network.ask(laptop_id, &request(0)).await,
        Err(Obstacle::PersonActive)
    );
    assert_eq!(REAL_INPUTS_THAT_HAPPENED.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn background_control_ends_when_nobody_waits_for_it_any_more() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    laptop.allowed.lock().unwrap().insert(Permission::Control);
    let laptop_id = laptop.network.this_computer().1;
    let slow = RemoteRequest::Act {
        agent: "claude".parse().unwrap(),
        act: Act::Type {
            into: Field::Window(1),
            text: SLOW.to_owned(),
        },
    };

    let gave_up = tokio::time::timeout(
        Duration::from_millis(500),
        desktop.network.ask(laptop_id, &slow),
    );
    assert!(gave_up.await.is_err());
    sleep(Duration::from_secs(3)).await;
    assert_eq!(SLOW_ACTS_THAT_HAPPENED.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unpaired_computer_is_cut_off_at_once_and_stays_out() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    laptop.allowed.lock().unwrap().insert(Permission::Control);
    let desktop_id = desktop.network.this_computer().1;
    let laptop_id = laptop.network.this_computer().1;

    assert!(laptop.network.unpair(desktop_id).unwrap());
    assert!(!laptop.network.unpair(desktop_id).unwrap());

    assert_eq!(laptop.connected(), []);
    until("the desktop to notice", || {
        (desktop.connected() == [("laptop".to_owned(), false)]).then_some(())
    })
    .await;
    sleep(LONG_ENOUGH_TO_DIAL_TWICE).await;
    assert_eq!(desktop.connected(), [("laptop".to_owned(), false)]);
    let request = RemoteRequest::Check {
        permission: Permission::Control,
    };
    assert_eq!(
        desktop.network.ask(laptop_id, &request).await,
        Err(Obstacle::NotConnected)
    );

    let laptop = laptop.restart();
    assert_eq!(laptop.connected(), []);
    pair(&desktop, &laptop).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unpairing_ends_what_the_other_computer_is_doing() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    laptop.allowed.lock().unwrap().insert(Permission::Control);
    let desktop_id = desktop.network.this_computer().1;
    let laptop_id = laptop.network.this_computer().1;
    let slow = RemoteRequest::Act {
        agent: "claude".parse().unwrap(),
        act: Act::Type {
            into: Field::Window(1),
            text: UNPAIRED_MEANWHILE.to_owned(),
        },
    };

    let unpairing = async {
        sleep(Duration::from_millis(500)).await;
        laptop.network.unpair(desktop_id).unwrap();
    };
    let (answer, ()) = tokio::join!(desktop.network.ask(laptop_id, &slow), unpairing);

    assert_eq!(answer, Err(Obstacle::NoAnswer));
    sleep(Duration::from_secs(3)).await;
    assert_eq!(ACTS_AFTER_UNPAIRING.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_yes_from_before_unpairing_does_not_pair_the_computer_again() {
    let (desktop, laptop) = (Computer::new("desktop"), Computer::new("laptop"));
    pair(&desktop, &laptop).await;
    let desktop_id = desktop.network.this_computer().1;
    laptop.network.wait_to_pair();
    desktop.network.pair_with(&laptop.address().to_string());
    laptop.answer(true).await;

    laptop.network.unpair(desktop_id).unwrap();
    desktop.answer(true).await;

    assert_eq!(laptop.failure().await, "it was unpaired in the meantime");
    assert_eq!(laptop.connected(), []);

    pair(&desktop, &laptop).await;
}
