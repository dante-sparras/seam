use std::{net::SocketAddr, time::Duration};

use seam_core::{ComputerId, Permissions};
use tempfile::TempDir;
use tokio::time::{Instant, sleep};

use crate::{
    Answering, Network, PairingState, RemoteRequest, Settings, ThisComputer,
    discovery::Nearby,
    frame::send,
    identity::Identity,
    secure::{Proven, Purpose, SecureEndpoint},
};

const QUICKLY: Duration = Duration::from_secs(4);

struct AllowsNothing;

impl ThisComputer for AllowsNothing {
    fn permissions_of(&self, _: ComputerId) -> Permissions {
        Permissions::new()
    }

    fn answer(&self, _: RemoteRequest) -> Answering {
        Box::pin(async { Err("nothing is allowed here".to_owned()) })
    }
}

struct Hostile {
    _folder: TempDir,
    secure: SecureEndpoint,
}

impl Hostile {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let identity = Identity::load_or_create(folder.path()).unwrap();
        Self {
            _folder: folder,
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
    Network::start(Settings {
        folder: folder.path().to_owned(),
        name: name.parse().unwrap(),
        listen: loopback(),
        this_computer: Box::new(AllowsNothing),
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
