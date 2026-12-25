use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use anyhow::Context;
use clap::Parser;
use seam_core::{ComputerName, Instance, PermissionStore};
use seam_ipc::{
    AppReply, AppRequest, Check, Computer, Endpoint, Listener, Pairing, Status, current_account,
};
use seam_net::{
    DEFAULT_PORT, Network, PairedComputer, PairingState, RemoteError, RemoteReply, RemoteRequest,
    Settings,
};

#[derive(Parser)]
#[command(version, about = "The part of Seam that runs as the signed-in person")]
struct Arguments {
    #[arg(
        long,
        env = "SEAM_INSTANCE",
        default_value = "default",
        help = "Keeps this copy of Seam apart from others on this computer"
    )]
    instance: Instance,
    #[arg(
        long,
        env = "COMPUTERNAME",
        help = "What other computers call this one"
    )]
    name: ComputerName,
    #[arg(
        long,
        default_value_t = SocketAddr::new(std::net::Ipv6Addr::UNSPECIFIED.into(), DEFAULT_PORT),
        help = "Where other computers reach this one. A loopback address keeps it off the network"
    )]
    listen: SocketAddr,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let Arguments {
        instance,
        name,
        listen,
    } = Arguments::parse();
    let endpoint = Endpoint::app(&instance, &current_account()?);
    let listener =
        Listener::bind(&endpoint).with_context(|| format!("cannot start instance {instance}"))?;
    let store = PermissionStore::of(&instance);
    let network = Arc::new(Network::start(Settings {
        folder: data_folder(&instance)?,
        name,
        listen,
        permissions_of: Box::new(move |computer| store.permissions_of(computer)),
    })?);
    listener
        .serve(move |request| {
            let network = Arc::clone(&network);
            async move { answer(&network, request).await }
        })
        .await?;
    Ok(())
}

fn data_folder(instance: &Instance) -> anyhow::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(local).join("Seam").join(instance.to_string()))
}

async fn answer(network: &Network, request: AppRequest) -> AppReply {
    match request {
        AppRequest::Status => {
            return AppReply::Status(Status::of_this_process(env!("CARGO_PKG_VERSION")));
        }
        AppRequest::ThisComputer => {
            let (name, id) = network.this_computer();
            return AppReply::ThisComputer {
                name: name.clone(),
                id,
            };
        }
        AppRequest::Computers => {
            let computers = network.computers().into_iter().map(describe_computer);
            return AppReply::Computers(computers.collect());
        }
        AppRequest::Check {
            computer,
            permission,
        } => {
            let request = RemoteRequest::Check { permission };
            let answer = network.ask(computer, &request).await;
            return AppReply::Check(match answer {
                Ok(RemoteReply::Allowed) => Check::Allowed,
                Err(RemoteError::Refused { known_as }) => Check::Refused { known_as },
                Err(RemoteError::NotConnected) => Check::NotConnected,
                Err(RemoteError::NoAnswer) => Check::NoAnswer,
            });
        }
        AppRequest::WaitToPair => network.wait_to_pair(),
        AppRequest::PairWith { computer } => network.pair_with(&computer),
        AppRequest::AnswerPairing { code, codes_match } => {
            network.answer_pairing(&code, codes_match);
        }
        AppRequest::Pairing => {}
    }
    AppReply::Pairing(describe_pairing(network.pairing()))
}

fn describe_computer(computer: PairedComputer) -> Computer {
    Computer {
        id: computer.id,
        name: computer.name,
        connected: computer.connected,
        may: computer.may,
    }
}

fn describe_pairing(state: PairingState) -> Pairing {
    match state {
        PairingState::Idle => Pairing::Idle,
        PairingState::Waiting { as_name } => Pairing::Waiting {
            as_name: as_name.to_string(),
        },
        PairingState::Connecting => Pairing::Connecting,
        PairingState::Compare { computer, code } => Pairing::Compare {
            computer: computer.to_string(),
            code: code.to_string(),
        },
        PairingState::Paired { computer } => Pairing::Paired {
            computer: computer.to_string(),
        },
        PairingState::Failed { reason } => Pairing::Failed { reason },
    }
}
