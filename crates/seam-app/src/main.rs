mod config;
mod this_computer;

use std::{net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};

use anyhow::Context;
use clap::Parser;
use seam_control::{BackgroundControl, CuaSettings};
use seam_core::{
    ComputerId, ComputerName, Instance, Obstacle, PermissionStore, Presence, USUAL_IDLE_TIME,
};
use seam_input::{PersonWatch, RealInput, WindowsHands};
use seam_ipc::{
    Answered, AppReply, AppRequest, Computer, Endpoint, Listener, Pairing, Status, Whereabouts,
    current_account,
};
use seam_net::{
    DEFAULT_PORT, Network, PairedComputer, PairingState, RemoteAnswer, RemoteReply, RemoteRequest,
    Settings,
};

use config::ConfigFile;
use this_computer::SignedInComputer;
use tokio::task::JoinSet;

const PATIENCE_WITH_CUA_DRIVER: Duration = Duration::from_secs(12);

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
    let person = PersonWatch::start()?;
    let config = ConfigFile::in_folder(&data_folder(&instance)?);
    let network = Arc::new(Network::start(Settings {
        folder: data_folder(&instance)?,
        name,
        listen,
        this_computer: Box::new(SignedInComputer {
            permissions: Arc::new(PermissionStore::of(&instance)),
            background: Arc::new(BackgroundControl::new(CuaSettings {
                folder: std::env::current_exe()?.with_file_name("cua-driver"),
                home: data_folder(&instance)?,
                patience: PATIENCE_WITH_CUA_DRIVER,
            })),
            person: person.clone(),
            config: config.clone(),
            real_input: Arc::new(RealInput::new(WindowsHands, person.clone())),
        }),
    })?);
    listener
        .serve(move |request| {
            let network = Arc::clone(&network);
            let idle_time = config.idle_time().unwrap_or(USUAL_IDLE_TIME);
            let person = person.clone();
            async move { answer(&network, || person.presence(idle_time), request).await }
        })
        .await?;
    Ok(())
}

fn data_folder(instance: &Instance) -> anyhow::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(local).join("Seam").join(instance.to_string()))
}

async fn answer(
    network: &Arc<Network>,
    presence_here: impl Fn() -> Presence,
    request: AppRequest,
) -> Answered<AppReply> {
    let reply = match request {
        AppRequest::Status => AppReply::Status(Status::of_this_process(env!("CARGO_PKG_VERSION"))),
        AppRequest::ThisComputer => {
            let (name, id) = network.this_computer();
            AppReply::ThisComputer {
                name: name.clone(),
                id,
            }
        }
        AppRequest::Whereabouts => {
            let elsewhere = presence_elsewhere(network).await;
            let here = presence_here();
            AppReply::Whereabouts(Whereabouts { here, elsewhere })
        }
        AppRequest::Computers => {
            let computers = network.computers().into_iter().map(describe_computer);
            AppReply::Computers(computers.collect())
        }
        AppRequest::Check {
            computer,
            permission,
        } => {
            let request = RemoteRequest::Check { permission };
            AppReply::Check(network.ask(computer, &request).await.map(|_| ()))
        }
        AppRequest::Screenshot { computer, monitor } => {
            let request = RemoteRequest::Screenshot { monitor };
            match network.ask(computer, &request).await {
                Ok(RemoteAnswer {
                    reply: RemoteReply::Screenshot(screenshot),
                    payload,
                }) => {
                    return Answered {
                        reply: AppReply::Screenshot(Ok(screenshot)),
                        payload,
                    };
                }
                Ok(_) => AppReply::Screenshot(Err(Obstacle::NoAnswer)),
                Err(obstacle) => AppReply::Screenshot(Err(obstacle)),
            }
        }
        AppRequest::Look {
            computer,
            agent,
            look,
        } => {
            let request = RemoteRequest::Look { agent, look };
            AppReply::Look(match network.ask(computer, &request).await {
                Ok(RemoteAnswer {
                    reply: RemoteReply::Seen(seen),
                    ..
                }) => Ok(seen),
                Ok(_) => Err(Obstacle::NoAnswer),
                Err(obstacle) => Err(obstacle),
            })
        }
        AppRequest::Act {
            computer,
            agent,
            act,
        } => {
            let request = RemoteRequest::Act { agent, act };
            AppReply::Act(match network.ask(computer, &request).await {
                Ok(RemoteAnswer {
                    reply: RemoteReply::Done(effect),
                    ..
                }) => Ok(effect),
                Ok(_) => Err(Obstacle::NoAnswer),
                Err(obstacle) => Err(obstacle),
            })
        }
        AppRequest::UseRealInput {
            computer,
            agent,
            act,
            wait_seconds,
        } => {
            let request = RemoteRequest::UseRealInput {
                agent,
                act,
                wait_seconds,
            };
            AppReply::Act(match network.ask(computer, &request).await {
                Ok(RemoteAnswer {
                    reply: RemoteReply::Done(effect),
                    ..
                }) => Ok(effect),
                Ok(_) => Err(Obstacle::NoAnswer),
                Err(obstacle) => Err(obstacle),
            })
        }
        AppRequest::WaitToPair => {
            network.wait_to_pair();
            pairing_on(network)
        }
        AppRequest::PairWith { computer } => {
            network.pair_with(&computer);
            pairing_on(network)
        }
        AppRequest::AnswerPairing { code, codes_match } => {
            network.answer_pairing(&code, codes_match);
            pairing_on(network)
        }
        AppRequest::Pairing => pairing_on(network),
    };
    reply.into()
}

fn pairing_on(network: &Network) -> AppReply {
    AppReply::Pairing(describe_pairing(network.pairing()))
}

async fn presence_elsewhere(
    network: &Arc<Network>,
) -> Vec<(ComputerId, Result<Presence, Obstacle>)> {
    let mut questions = JoinSet::new();
    for computer in network.computers() {
        let network = Arc::clone(network);
        questions.spawn(async move {
            let answer = network.ask(computer.id, &RemoteRequest::Presence).await;
            let presence = match answer {
                Ok(RemoteAnswer {
                    reply: RemoteReply::Presence(presence),
                    ..
                }) => Ok(presence),
                Ok(_) => Err(Obstacle::NoAnswer),
                Err(obstacle) => Err(obstacle),
            };
            (computer.id, presence)
        });
    }
    questions.join_all().await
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
