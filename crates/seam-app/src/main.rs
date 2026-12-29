mod config;
mod log;
mod oversight;
mod this_computer;

use std::{net::SocketAddr, sync::Arc, time::Duration};

use anyhow::Context;
use clap::Parser;
use seam_control::{BackgroundControl, CuaSettings};
use seam_core::{
    ComputerId, ComputerName, Effect, Instance, Obstacle, PermissionStore, Presence,
    USUAL_IDLE_TIME, data_folder,
};
use seam_input::{PersonWatch, RealInput, WindowsHands};
use seam_ipc::{
    Answered, AppReply, AppRequest, Computer, Endpoint, Listener, Pairing, Status, ThisComputer,
    Whereabouts, current_account,
};
use seam_net::{
    DEFAULT_PORT, Network, PairedComputer, PairingState, RemoteAnswer, RemoteReply, RemoteRequest,
    Settings,
};

use config::{ConfigFile, USUAL_STOP_HOTKEY};
use oversight::Oversight;
use this_computer::{Overseen, SignedInComputer};
use tokio::{task::JoinSet, time::sleep};

const PAUSE_BETWEEN_READS_OF_THE_CONFIG: Duration = Duration::from_secs(2);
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
    let folder = data_folder(&instance)?;
    let config = ConfigFile::in_folder(&folder);
    let oversight = Oversight::start(&folder)?;
    tokio::spawn(follow_hotkey(config.clone(), Arc::clone(&oversight)));
    let network = Arc::new(Network::start(Settings {
        folder: folder.clone(),
        name,
        listen,
        this_computer: Box::new(Overseen {
            oversight: Arc::clone(&oversight),
            computer: SignedInComputer {
                permissions: Arc::new(PermissionStore::of(&instance)),
                background: Arc::new(BackgroundControl::new(CuaSettings {
                    folder: std::env::current_exe()?.with_file_name("cua-driver"),
                    home: folder.clone(),
                    patience: PATIENCE_WITH_CUA_DRIVER,
                })),
                person: person.clone(),
                config: config.clone(),
                real_input: Arc::new(RealInput::new(WindowsHands, person.clone())),
            },
        }),
    })?);
    listener
        .serve(move |request| {
            let network = Arc::clone(&network);
            let (person, config) = (person.clone(), config.clone());
            let oversight = Arc::clone(&oversight);
            async move { answer(&network, &person, &config, &oversight, request).await }
        })
        .await?;
    Ok(())
}

async fn follow_hotkey(config: ConfigFile, oversight: Arc<Oversight>) {
    loop {
        match config.read() {
            Ok(choices) => oversight.use_hotkey(&choices.stop_hotkey),
            Err(_) if oversight.hotkey().working.is_none() => {
                if let Ok(usual) = USUAL_STOP_HOTKEY.parse() {
                    oversight.use_hotkey(&usual);
                }
            }
            Err(_) => {}
        }
        sleep(PAUSE_BETWEEN_READS_OF_THE_CONFIG).await;
    }
}

async fn answer(
    network: &Arc<Network>,
    person: &PersonWatch,
    config: &ConfigFile,
    oversight: &Oversight,
    request: AppRequest,
) -> Answered<AppReply> {
    let reply = match request {
        AppRequest::Status => AppReply::Status(Status::of_this_process(env!("CARGO_PKG_VERSION"))),
        AppRequest::ThisComputer => {
            let (name, id) = network.this_computer();
            let hotkey = oversight.hotkey();
            AppReply::ThisComputer(ThisComputer {
                name: name.clone(),
                id,
                agents_are_stopped: oversight.are_stopped(),
                stop_hotkey: hotkey.working.map(|keys| keys.to_string()),
                stop_hotkey_problem: hotkey.problem,
                config_problem: config.idle_time().err(),
            })
        }
        AppRequest::Whereabouts => {
            let elsewhere = presence_elsewhere(network).await;
            let here = person.presence(config.idle_time().unwrap_or(USUAL_IDLE_TIME));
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
        AppRequest::Screenshot {
            computer,
            agent,
            monitor,
        } => {
            let request = RemoteRequest::Screenshot { agent, monitor };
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
            AppReply::Act(effect_of(network, computer, &request).await)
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
            AppReply::Act(effect_of(network, computer, &request).await)
        }
        AppRequest::WaitToPair => {
            network.wait_to_pair();
            pairing_on(network)
        }
        AppRequest::PairWith { computer } => {
            network.pair_with(&computer);
            pairing_on(network)
        }
        AppRequest::Unpair { computer } => {
            AppReply::Unpaired(network.unpair(computer).map_err(|error| error.to_string()))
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

async fn effect_of(
    network: &Network,
    computer: ComputerId,
    request: &RemoteRequest,
) -> Result<Effect, Obstacle> {
    match network.ask(computer, request).await? {
        RemoteAnswer {
            reply: RemoteReply::Done(effect),
            ..
        } => Ok(effect),
        _ => Err(Obstacle::NoAnswer),
    }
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
