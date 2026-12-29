use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use seam_core::{
    Act, Agent, ComputerId, Look, Obstacle, Permission, Permissions, Presence, RealAct, Shared,
    USUAL_IDLE_TIME,
};
use seam_keys::Identity;
use tempfile::TempDir;
use tokio::time::{Instant, sleep};

use crate::{
    Answering, Network, PairingState, RemoteRequest, Settings, ShareStream, ThisComputer,
    discovery::Nearby,
    frame::{receive, send},
    secure::{Proven, Purpose, SecureEndpoint},
};

const A_MOMENT: Duration = Duration::from_millis(50);
const QUICKLY: Duration = Duration::from_secs(4);

#[derive(Clone, Default)]
struct Slow {
    working: Arc<AtomicUsize>,
    most: Arc<AtomicUsize>,
}

impl ThisComputer for Slow {
    fn permissions_of(&self, _: ComputerId) -> Permissions {
        Permissions::from([Permission::See])
    }

    fn presence(&self) -> Presence {
        Presence::new(Duration::ZERO, USUAL_IDLE_TIME)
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

    fn look(&self, _: Agent, _: Look) -> Answering {
        Box::pin(async { Err(Obstacle::failed("not here")) })
    }

    fn act(&self, _: Agent, _: Act) -> Answering {
        Box::pin(async { Err(Obstacle::failed("not here")) })
    }

    fn use_real_input(&self, _: Agent, _: RealAct, _: Duration) -> Answering {
        Box::pin(async { Err(Obstacle::failed("not here")) })
    }

    fn show_name(&self) {}

    fn stop_agents(&self, _: &seam_core::ComputerName) {}

    fn share_clipboard(&self, _: ComputerId, _: crate::ClipboardRequest) -> Answering {
        Box::pin(std::future::ready(Err(Obstacle::NoAnswer)))
    }

    fn take_screenshot(&self, _: Agent, _: Option<u32>) -> Answering {
        let Self { working, most } = self.clone();
        Box::pin(async move {
            most.fetch_max(working.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            sleep(Duration::from_secs(1)).await;
            working.fetch_sub(1, Ordering::SeqCst);
            Err(Obstacle::failed("done"))
        })
    }
}

struct Hostile {
    folder: TempDir,
    secure: SecureEndpoint,
}

impl Hostile {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let identity = Identity::load_or_create(folder.path()).unwrap();
        Self {
            folder,
            secure: SecureEndpoint::listen(loopback(), &identity).unwrap(),
        }
    }

    async fn propose_and_fall_silent(&self, address: SocketAddr) -> Proven {
        let proven = self.secure.dial(address, Purpose::Pairing).await.unwrap();
        let (mut sender, receiver) = proven.connection.open_bi().await.unwrap();
        let proposal = serde_json::json!({ "name": "hostile", "commitment": vec![0; 32] });
        send(&mut sender, &proposal).await.unwrap();
        std::mem::forget((sender, receiver));
        proven
    }
}

fn loopback() -> SocketAddr {
    "127.0.0.1:0".parse().unwrap()
}

fn computer(folder: &TempDir, name: &str) -> Network {
    slow_computer(folder, name, Slow::default())
}

fn slow_computer(folder: &TempDir, name: &str, slow: Slow) -> Network {
    Network::start(Settings {
        folder: folder.path().to_owned(),
        name: name.parse().unwrap(),
        listen: loopback(),
        this_computer: Box::new(slow),
    })
    .unwrap()
}

async fn until(what: &str, limit: Duration, mut holds: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;
    while !holds() {
        assert!(Instant::now() < deadline, "{what} never happened");
        sleep(Duration::from_millis(20)).await;
    }
}

async fn show_codes(desktop: &Network, laptop: &Network) -> String {
    let code_on = |network: &Network| match network.pairing() {
        PairingState::Compare { code, .. } => Some(code.to_string()),
        _ => None,
    };
    let mut codes = (None, None);
    until("both codes", QUICKLY, || {
        codes = (code_on(desktop), code_on(laptop));
        codes.0.is_some() && codes.1.is_some()
    })
    .await;
    assert_eq!(codes.0, codes.1);
    codes.0.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_caller_that_falls_silent_gives_the_place_back() {
    let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let (desktop, laptop) = (
        computer(&folders[0], "desktop"),
        computer(&folders[1], "laptop"),
    );
    let address = laptop.address().unwrap();
    laptop.wait_to_pair();

    let _silent = Hostile::new().propose_and_fall_silent(address).await;
    until("the call", QUICKLY, || {
        laptop.pairing() == PairingState::Connecting
    })
    .await;
    until("waiting again", Duration::from_secs(8), || {
        matches!(laptop.pairing(), PairingState::Waiting { .. })
    })
    .await;

    desktop.pair_with(&address.to_string());
    show_codes(&desktop, &laptop).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_that_is_not_waiting_hangs_up_before_it_is_told_anything() {
    let folder = tempfile::tempdir().unwrap();
    let laptop = computer(&folder, "laptop");
    let address = laptop.address().unwrap();

    let hostile = Hostile::new();
    let call = hostile
        .secure
        .dial(address, Purpose::Pairing)
        .await
        .unwrap();

    let hung_up = tokio::time::timeout(Duration::from_secs(1), call.connection.closed()).await;
    assert!(hung_up.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_faster_impostor_does_not_keep_paired_computers_apart() {
    let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let (desktop, laptop) = (
        computer(&folders[0], "desktop"),
        computer(&folders[1], "laptop"),
    );
    laptop.wait_to_pair();
    desktop.pair_with(&laptop.address().unwrap().to_string());
    let code = show_codes(&desktop, &laptop).await;
    desktop.answer_pairing(&code, true);
    laptop.answer_pairing(&code, true);
    let up = |network: &Network| network.computers().iter().any(|other| other.connected);
    until("a link", QUICKLY, || up(&desktop) && up(&laptop)).await;
    let id = laptop.this_computer().1;
    drop(laptop);

    let impostors = [computer(&folders[0], "x"), computer(&folders[0], "y")];
    let laptop = computer(&folders[1], "laptop");
    let mut addresses: Vec<_> = impostors.iter().map(|x| x.address().unwrap()).collect();
    addresses.push(laptop.address().unwrap());
    let name = "laptop".parse().unwrap();
    desktop.notice(Nearby {
        id,
        name,
        addresses,
    });

    until("a new link", Duration::from_secs(15), || up(&desktop)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_computer_cannot_pile_up_links_or_work() {
    let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let slow = Slow::default();
    let desktop = computer(&folders[0], "desktop");
    let laptop = slow_computer(&folders[1], "laptop", slow.clone());
    let address = laptop.address().unwrap();
    laptop.wait_to_pair();
    desktop.pair_with(&address.to_string());
    let code = show_codes(&desktop, &laptop).await;
    desktop.answer_pairing(&code, true);
    laptop.answer_pairing(&code, true);
    until("a link", QUICKLY, || {
        laptop.computers().iter().any(|other| other.connected)
    })
    .await;
    drop(desktop);

    let identity = Identity::load_or_create(folders[0].path()).unwrap();
    let secure = SecureEndpoint::listen(loopback(), &identity).unwrap();
    let mut links = Vec::new();
    for run in 0..20_u64 {
        let link = secure.dial(address, Purpose::Paired).await.unwrap();
        let (mut sender, mut receiver) = link.connection.open_bi().await.unwrap();
        let greeting = serde_json::json!({ "run": run });
        send(&mut sender, &greeting).await.unwrap();
        let _: serde_json::Value = receive(&mut receiver).await.unwrap();
        for _ in 0..4 {
            if let Ok(Ok((mut sender, receiver))) =
                tokio::time::timeout(A_MOMENT, link.connection.open_bi()).await
            {
                let request = RemoteRequest::Screenshot {
                    agent: "hostile".parse().unwrap(),
                    monitor: None,
                };
                let _ = send(&mut sender, &request).await;
                std::mem::forget((sender, receiver));
            }
        }
        links.push(link);
    }
    sleep(Duration::from_millis(500)).await;

    let is_open = |link: &&Proven| link.connection.close_reason().is_none();
    assert!(links.iter().filter(is_open).count() <= 2);
    assert!(slow.most.load(Ordering::SeqCst) <= 4);
    assert!(slow.most.load(Ordering::SeqCst) > 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_unpaired_in_the_middle_of_connecting_is_not_let_in() {
    let folder = tempfile::tempdir().unwrap();
    let removed = Hostile::new();
    let id = Identity::load_or_create(removed.folder.path()).unwrap().id;
    let paired = serde_json::json!([{ "id": id, "name": "removed", "addresses": [] }]);
    std::fs::write(folder.path().join("paired.json"), paired.to_string()).unwrap();
    let laptop = computer(&folder, "laptop");
    let address = laptop.address().unwrap();

    let call = removed.secure.dial(address, Purpose::Paired).await.unwrap();
    sleep(Duration::from_millis(300)).await;
    assert!(laptop.unpair(id).unwrap());
    if let Ok((mut sender, receiver)) = call.connection.open_bi().await {
        let greeting = serde_json::json!({ "run": 1 });
        let _ = send(&mut sender, &greeting).await;
        std::mem::forget((sender, receiver));
    }

    let cut_off = tokio::time::timeout(Duration::from_secs(1), call.connection.closed()).await;
    assert!(cut_off.is_ok());
}
