#![cfg_attr(not(test), windows_subsystem = "windows")]

mod choices;
mod clipboard;
mod config;
mod console;
mod log;
mod oversight;
mod sharing;
mod sign_in;
mod this_computer;

use std::{
    net::SocketAddr,
    process::ExitCode,
    sync::{Arc, OnceLock},
    time::Duration,
};

use anyhow::Context;
use clap::Parser;
use seam_control::{BackgroundControl, CuaSettings};
use seam_core::{
    ComputerId, ComputerName, Effect, Instance, Obstacle, PermissionStore, Presence,
    USUAL_IDLE_TIME, WINDOW_PROGRAM, data_folder, forget_failure, record_failure,
};
use seam_input::{PersonWatch, RealInput, WindowsHands};
use seam_ipc::{
    AgentsHere, Answered, AppReply, AppRequest, Computer, ConfigChange, CrossingChange, Endpoint,
    LayoutChange, Listener, Pairing, Status, ThisComputer, Whereabouts, current_account,
};
use seam_net::{
    DEFAULT_PORT, Identity, Network, PairedComputer, PairingState, RemoteAnswer, RemoteReply,
    RemoteRequest, Settings,
};
use seam_screen::monitors_on_the_desk;

use choices::SharedChoices;
use config::{Choices, ConfigFile, USUAL_STOP_HOTKEY};
use oversight::Oversight;
use seam_share::program_that_shares_the_mouse;
use seam_tray::{Choice, Shown, Tray};
use sharing::Sharing;
use sign_in::SignIn;
use this_computer::{Overseen, SignedInComputer, show_name_here};
use tokio::{
    sync::Notify,
    task::JoinSet,
    time::{sleep, timeout},
};

const PAUSE_BETWEEN_READS_OF_THE_CONFIG: Duration = Duration::from_secs(2);
const PAUSE_BETWEEN_LOOKS_AT_THE_MONITORS: Duration = Duration::from_secs(2);
const LONGEST_TALK: Duration = Duration::from_secs(5);
const LONGEST_TIME_WITHOUT_AGREEING: Duration = Duration::from_secs(30);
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
    #[arg(
        long,
        help = "Show an icon in the tray also when this is not the default instance"
    )]
    tray_icon: bool,
    #[arg(long, hide = true, help = "Windows started this at sign-in")]
    at_sign_in: bool,
}

fn meant_instance() -> Instance {
    let given = std::env::args().skip_while(|option| option != "--instance");
    let named = given.skip(1).find_map(|name| name.parse().ok());
    let named = named.or_else(|| std::env::var("SEAM_INSTANCE").ok()?.parse().ok());
    named.unwrap_or_default()
}

#[tokio::main(flavor = "multi_thread", worker_threads = 3)]
async fn main() -> ExitCode {
    console::use_the_terminal_that_started_this();
    let arguments = match Arguments::try_parse() {
        Ok(arguments) => arguments,
        Err(answer) => {
            let _ = answer.print();
            if answer.use_stderr() {
                record(&meant_instance(), &answer.to_string());
            }
            return ExitCode::from(u8::try_from(answer.exit_code()).unwrap_or(1));
        }
    };
    let instance = arguments.instance.clone();
    match run(arguments).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let reason = format!("{error:#}");
            record(&instance, &reason);
            eprintln!("Error: {reason}");
            ExitCode::FAILURE
        }
    }
}

fn record(instance: &Instance, reason: &str) {
    if let Ok(folder) = data_folder(instance) {
        record_failure(&folder, reason);
    }
}

async fn run(arguments: Arguments) -> anyhow::Result<()> {
    let Arguments {
        instance,
        name,
        listen,
        tray_icon,
        at_sign_in,
    } = arguments;
    let folder = data_folder(&instance)?;
    let config = ConfigFile::in_folder(&folder);
    let sign_in = Arc::new(SignIn::of(&instance)?);
    if at_sign_in
        && let Ok(choices) = config.read()
        && !sign_in.is_wanted(choices.start_at_sign_in)
    {
        return Ok(sign_in.follow(choices.start_at_sign_in)?);
    }
    let endpoint = Endpoint::app(&instance, &current_account()?);
    let listener =
        Listener::bind(&endpoint).with_context(|| format!("cannot start instance {instance}"))?;
    let person = PersonWatch::start()?;
    let oversight = Oversight::start(&folder)?;
    tokio::spawn(follow_config(
        config.clone(),
        Arc::clone(&oversight),
        Arc::clone(&sign_in),
    ));
    let identity = Identity::load_or_create(&folder)?;
    let own_id = identity.id;
    let choices = Arc::new(SharedChoices::load(&folder, own_id, name.clone()));
    let sharing = Arc::new(OnceLock::new());
    let network = Arc::new(Network::start(Settings {
        folder: folder.clone(),
        name: name.clone(),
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
                choices: Arc::clone(&choices),
                sharing: Arc::clone(&sharing),
                name: name.clone(),
                real_input: Arc::new(RealInput::new(WindowsHands, person.clone())),
            },
        }),
    })?);
    let started = Sharing::new(
        instance.clone(),
        identity,
        Arc::clone(&network),
        Arc::clone(&choices),
        person.clone(),
        Arc::clone(&oversight),
    );
    let sharing = Arc::clone(sharing.get_or_init(|| started));
    tokio::spawn(Arc::clone(&sharing).look_for_rivals());
    tokio::spawn(Arc::clone(&sharing).follow_choices());
    tokio::spawn(Arc::clone(&sharing).carry_the_clipboard());
    tokio::spawn(follow_monitors(Arc::clone(&choices)));
    tokio::spawn(keep_choices_equal(
        Arc::clone(&network),
        Arc::clone(&choices),
    ));
    let quit = Arc::new(Notify::new());
    let tray = (instance.is_default() || tray_icon)
        .then(|| show_in_tray(&instance, &oversight, &choices, &quit))
        .transpose()?;
    forget_failure(&folder)?;
    let answering = Arc::clone(&network);
    let serving = listener.serve(move |request| {
        let network = Arc::clone(&answering);
        let (person, config) = (person.clone(), config.clone());
        let (oversight, sign_in) = (Arc::clone(&oversight), Arc::clone(&sign_in));
        let (choices, sharing) = (Arc::clone(&choices), Arc::clone(&sharing));
        async move {
            let here = Here {
                network: &network,
                person: &person,
                config: &config,
                oversight: &oversight,
                sign_in: &sign_in,
                choices: &choices,
                sharing: &sharing,
            };
            answer(here, request).await
        }
    });
    tokio::select! {
        ended = serving => ended?,
        () = quit.notified() => {
            drop(tray);
            network.stop().await;
            let _ = forget_failure(&folder);
            std::process::exit(0);
        }
    }
    Ok(())
}

fn show_in_tray(
    instance: &Instance,
    oversight: &Arc<Oversight>,
    choices: &Arc<SharedChoices>,
    quit: &Arc<Notify>,
) -> anyhow::Result<Arc<Tray>> {
    let name = if instance.is_default() {
        "Seam".to_owned()
    } else {
        format!("Seam ({instance})")
    };
    let runtime = tokio::runtime::Handle::current();
    let (chosen, quit) = (Arc::clone(oversight), Arc::clone(quit));
    let (sharing, of) = (Arc::clone(choices), instance.clone());
    let tray = Arc::new(Tray::start(name, move |choice| {
        let _in_runtime = runtime.enter();
        match choice {
            Choice::OpenWindow => open_window(&of),
            Choice::Share(is_on) => {
                let rival = is_on.then(program_that_shares_the_mouse).flatten();
                let turned = match rival {
                    Some(rival) => Err(format!("{rival} is running here and shares the mouse")),
                    None => sharing.turn(is_on),
                };
                if let Err(problem) = turned {
                    chosen.say(&format!("Sharing stays off. {problem}"));
                }
            }
            Choice::StopAgents => chosen.stop_agents(),
            Choice::LetAgentsBack => chosen.let_agents_back(),
            Choice::Quit => quit.notify_one(),
        }
    })?);
    let (mut stops, mut shared) = (oversight.stops(), choices.current());
    let shown = Arc::downgrade(&tray);
    tokio::spawn(async move {
        loop {
            let agents_are_stopped = *stops.borrow_and_update();
            let is_sharing = shared.borrow_and_update().is_on;
            let Some(tray) = shown.upgrade() else { return };
            tray.show(Shown {
                agents_are_stopped,
                is_sharing,
            });
            drop(tray);
            let changed = tokio::select! {
                changed = stops.changed() => changed,
                changed = shared.changed() => changed,
            };
            if changed.is_err() {
                return;
            }
        }
    });
    Ok(tray)
}

fn open_window(instance: &Instance) {
    let Ok(own) = std::env::current_exe() else {
        return;
    };
    let _ = std::process::Command::new(own.with_file_name(WINDOW_PROGRAM))
        .args(["--instance", &instance.to_string()])
        .spawn();
}

async fn follow_monitors(choices: Arc<SharedChoices>) {
    loop {
        if let Ok(monitors) = monitors_on_the_desk() {
            choices.has_monitors(monitors);
        }
        sleep(PAUSE_BETWEEN_LOOKS_AT_THE_MONITORS).await;
    }
}

async fn keep_choices_equal(network: Arc<Network>, choices: Arc<SharedChoices>) {
    let (mut changes, mut links) = (choices.current(), network.links_made());
    loop {
        let ours = changes.borrow_and_update().clone();
        links.borrow_and_update();
        let mut talks = JoinSet::new();
        for computer in network
            .computers()
            .into_iter()
            .filter(|each| each.connected)
        {
            let (network, ours) = (Arc::clone(&network), ours.clone());
            talks.spawn(async move {
                let request = RemoteRequest::Agree(Box::new(ours));
                timeout(LONGEST_TALK, network.ask(computer.id, &request)).await
            });
        }
        while let Some(answer) = talks.join_next().await {
            if let Ok(Ok(Ok(RemoteAnswer {
                reply: RemoteReply::Agreed(theirs),
                ..
            }))) = answer
            {
                choices.agree_with(*theirs);
            }
        }
        tokio::select! {
            _ = changes.changed() => {}
            _ = links.changed() => {}
            () = sleep(LONGEST_TIME_WITHOUT_AGREEING) => {}
        }
    }
}

async fn follow_config(config: ConfigFile, oversight: Arc<Oversight>, sign_in: Arc<SignIn>) {
    loop {
        match config.read() {
            Ok(choices) => follow(&choices, &oversight, &sign_in),
            Err(_) if oversight.hotkey().working.is_none() => {
                if let Ok(usual) = USUAL_STOP_HOTKEY.parse() {
                    let _ = oversight.use_hotkey(&usual);
                }
            }
            Err(_) => {}
        }
        sleep(PAUSE_BETWEEN_READS_OF_THE_CONFIG).await;
    }
}

fn follow(choices: &Choices, oversight: &Oversight, sign_in: &SignIn) {
    oversight.use_hotkey_or_the_usual(&choices.stop_hotkey);
    let _ = sign_in.follow(choices.start_at_sign_in);
}

async fn stop_agents_elsewhere(network: &Arc<Network>) -> Vec<ComputerName> {
    let mut stops = JoinSet::new();
    for computer in network.computers() {
        let network = Arc::clone(network);
        stops.spawn(async move {
            let stopped = network.ask(computer.id, &RemoteRequest::StopAgents).await;
            stopped.is_err().then_some(computer.name)
        });
    }
    stops.join_all().await.into_iter().flatten().collect()
}

struct Here<'a> {
    network: &'a Arc<Network>,
    person: &'a PersonWatch,
    config: &'a ConfigFile,
    oversight: &'a Arc<Oversight>,
    sign_in: &'a SignIn,
    choices: &'a SharedChoices,
    sharing: &'a Sharing,
}

async fn answer(here: Here<'_>, request: AppRequest) -> Answered<AppReply> {
    let Here {
        network,
        person,
        config,
        oversight,
        sign_in,
        choices,
        sharing,
    } = here;
    let reply = match request {
        AppRequest::Status => AppReply::Status(Status::of_this_process(env!("CARGO_PKG_VERSION"))),
        AppRequest::ThisComputer => {
            let (name, id) = network.this_computer();
            let hotkey = oversight.hotkey();
            AppReply::ThisComputer(ThisComputer {
                name: name.clone(),
                id,
                agents_are_stopped: oversight.are_stopped(),
                starts_at_sign_in: sign_in.starts_seam(),
                idle_seconds: config.idle_time().unwrap_or(USUAL_IDLE_TIME).as_secs(),
                stop_hotkey: hotkey.working.map(|keys| keys.to_string()),
                stop_hotkey_problem: hotkey.problem,
                config_problem: config.idle_time().err(),
            })
        }
        AppRequest::Whereabouts => {
            let elsewhere = presence_elsewhere(network).await;
            let here = person.presence(config.idle_time().unwrap_or(USUAL_IDLE_TIME));
            let shared_pointer_is_on = pointer_is_on(network, choices, sharing).await;
            AppReply::Whereabouts(Whereabouts {
                here,
                elsewhere,
                shared_pointer_is_on,
            })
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
            let unpaired = network.unpair(computer);
            let _ = choices.change(|layout| {
                layout.take_out(computer);
                Ok::<_, String>(())
            });
            AppReply::Unpaired(unpaired.map_err(|error| error.to_string()))
        }
        AppRequest::ChangeConfig(change) => {
            let before = oversight.hotkey().working;
            let tried = match &change {
                ConfigChange::StopHotkey(keys) => oversight.use_hotkey(keys),
                _ => Ok(()),
            };
            let changed = tried.and_then(|()| config.change(&change));
            if let (Err(_), Some(before)) = (&changed, before) {
                let _ = oversight.use_hotkey(&before);
            }
            if let (Ok(()), Ok(choices)) = (&changed, config.read()) {
                follow(&choices, oversight, sign_in);
            }
            AppReply::ConfigChanged(changed)
        }
        AppRequest::Agents => AppReply::Agents(AgentsHere {
            are_stopped: oversight.are_stopped(),
            at_work: oversight.agents_at_work(),
        }),
        AppRequest::LetAgentsBack => {
            oversight.let_agents_back();
            AppReply::AgentsStopped { not_on: Vec::new() }
        }
        AppRequest::StopAgents { everywhere } => {
            oversight.stop_agents();
            let not_on = if everywhere {
                stop_agents_elsewhere(network).await
            } else {
                Vec::new()
            };
            AppReply::AgentsStopped { not_on }
        }
        AppRequest::ShowName { computer } => {
            let (name, own) = network.this_computer();
            AppReply::NameShown(if computer == own {
                show_name_here(name);
                Ok(())
            } else {
                let shown = network.ask(computer, &RemoteRequest::ShowName).await;
                shown.map(|_| ())
            })
        }
        AppRequest::Sharing => AppReply::Sharing(sharing_now(choices, sharing)),
        AppRequest::TurnSharing { is_on } => {
            let rival = is_on.then(program_that_shares_the_mouse).flatten();
            let turned = match rival {
                Some(rival) => Err(format!(
                    "{rival} is running here and shares the mouse. End it first"
                )),
                None => choices.turn(is_on),
            };
            AppReply::SharingTurned(turned.map(|()| sharing_now(choices, sharing)))
        }
        AppRequest::ChangeCrossing(CrossingChange::Hotkey { keys, to: Some(_) })
            if oversight.is_stop_hotkey(&keys) =>
        {
            AppReply::SharingTurned(Err(format!("{keys} already stops agents")))
        }
        AppRequest::ChangeCrossing(change) => {
            let changed = choices.change_crossing(|crossing| {
                match change {
                    CrossingChange::Delay { milliseconds } => crossing.wait(milliseconds)?,
                    CrossingChange::DoubleTap(is_needed) => crossing.needs_double_tap = is_needed,
                    CrossingChange::LockKey(keys) => crossing.set_lock_key(keys)?,
                    CrossingChange::Hotkey { keys, to } => crossing.set_hotkey(keys, to)?,
                    CrossingChange::Clipboard(is_shared) => crossing.shares_clipboard = is_shared,
                }
                Ok(())
            });
            AppReply::SharingTurned(changed.map(|()| sharing_now(choices, sharing)))
        }
        AppRequest::Layout => AppReply::Layout(choices.shown().as_ref().clone()),
        AppRequest::ChangeLayout(change) => {
            AppReply::LayoutChanged(choices.change(|layout| match change {
                LayoutChange::ChooseMain { computer } => layout.choose_main(computer),
                LayoutChange::LeaveOut {
                    computer,
                    is_left_out,
                } => layout.leave_out(computer, is_left_out),
                LayoutChange::MoveTo {
                    computer,
                    left,
                    top,
                } => layout.move_to(computer, left, top),
                LayoutChange::MoveBeside {
                    computer,
                    side,
                    other,
                } => layout.move_beside(computer, side, other),
                LayoutChange::PutBack {
                    before,
                    also_the_main_computer,
                } => {
                    layout.put_back(&before, also_the_main_computer);
                    Ok(())
                }
                LayoutChange::TakeOut { computer } => {
                    layout.take_out(computer);
                    Ok(())
                }
            }))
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

fn sharing_now(choices: &SharedChoices, sharing: &Sharing) -> seam_ipc::Sharing {
    let shared = choices.current();
    let shared = shared.borrow();
    seam_ipc::Sharing {
        is_on: shared.is_on,
        is_locked: sharing.is_locked(),
        crossing: shared.crossing.clone(),
        main: shared.layout.main,
        problem: sharing.problem(),
        reaches_administrator_programs: sharing.reaches_administrator_programs(),
    }
}

async fn pointer_is_on(
    network: &Network,
    choices: &SharedChoices,
    sharing: &Sharing,
) -> Option<ComputerId> {
    let here = sharing.pointer_is_on();
    if here.is_some() {
        return here;
    }
    let main = {
        let shared = choices.current();
        let shared = shared.borrow();
        shared.layout.main.filter(|_| shared.is_on)?
    };
    match network.ask(main, &RemoteRequest::Pointer).await {
        Ok(RemoteAnswer {
            reply: RemoteReply::Pointer(pointer),
            ..
        }) => pointer,
        _ => None,
    }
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
