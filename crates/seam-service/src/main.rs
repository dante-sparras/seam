mod hands;
mod lend;
mod permissions;
mod question;
mod registration;
mod windows_service_host;

use anyhow::Context;
use clap::{Args, Parser, Subcommand, ValueEnum};
use lend::Lender;
use seam_core::{ComputerId, ComputerName, Instance, Permission};
use seam_ipc::{Account, Endpoint, Listener, ServiceReply, ServiceRequest, Status};

#[derive(Parser)]
#[command(version, about = "The part of Seam that runs as SYSTEM")]
struct Arguments {
    #[arg(long, global = true, env = "SEAM_INSTANCE", default_value = "default")]
    instance: Instance,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Install and start the service. Needs an administrator")]
    Install,
    #[command(
        about = "Replace the installed service with this program, and keep all permissions. Needs an administrator"
    )]
    Update,
    #[command(about = "Stop and remove the service. Needs an administrator")]
    Uninstall,
    #[command(about = "Run in this terminal as the current user, for development")]
    Console,
    #[command(about = "Ask the person to let a paired computer do something to this one")]
    Allow {
        #[command(flatten)]
        subject: Subject,
        #[arg(long, help = "What to call the computer in the question")]
        name: ComputerName,
    },
    #[command(about = "Stop letting a paired computer do something to this one")]
    Deny {
        #[command(flatten)]
        subject: Subject,
    },
    #[command(
        about = "Ask the person to let the mouse and keyboard here cross while a program that runs as administrator is in front"
    )]
    Capture {
        #[arg(value_enum)]
        turn: Turn,
    },
    #[command(hide = true)]
    Run,
    #[command(
        hide = true,
        about = "Hold the mouse and keyboard for the app of one person"
    )]
    Hands {
        #[arg(long)]
        session: u32,
        #[arg(long)]
        person: Account,
        #[arg(long)]
        ending: isize,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Turn {
    On,
    Off,
}

#[derive(Args)]
struct Subject {
    #[arg(long, help = "The id that `seam computers --json` shows")]
    computer: ComputerId,
    #[arg(required = true)]
    permissions: Vec<Permission>,
}

fn main() -> anyhow::Result<()> {
    let arguments = Arguments::parse();
    let instance = arguments.instance;
    match arguments.command {
        Command::Install => registration::install(&instance),
        Command::Update => registration::update(&instance),
        Command::Uninstall => registration::uninstall(&instance),
        Command::Console => run_until(&instance, std::future::pending(), || Ok(())),
        Command::Allow { subject, name } => {
            permissions::allow(&instance, subject.computer, &name, &subject.permissions)
        }
        Command::Deny { subject } => {
            permissions::deny(&instance, subject.computer, &subject.permissions)
        }
        Command::Capture { turn: Turn::On } => permissions::let_capture(&instance),
        Command::Capture { turn: Turn::Off } => permissions::stop_capture(&instance),
        Command::Hands {
            session,
            person,
            ending,
        } => {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            runtime.block_on(hands::lend_until(ending, &instance, session, &person))
        }
        Command::Run => windows_service_host::run(&instance),
    }
}

fn run_until(
    instance: &Instance,
    stop: impl Future<Output = ()>,
    on_ready: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let listener = Listener::bind(&Endpoint::service(instance))
            .with_context(|| format!("cannot start instance {instance}"))?;
        on_ready()?;
        let lender = Lender::new(instance);
        tokio::select! {
            result = listener.serve(move |request| {
                std::future::ready(handle(&lender, request).into())
            }) => result?,
            () = stop => {}
        }
        Ok(())
    })
}

fn handle(lender: &Lender, request: ServiceRequest) -> ServiceReply {
    match request {
        ServiceRequest::LendHands { session } => ServiceReply::Hands(lender.lend(session)),
        ServiceRequest::Status => {
            ServiceReply::Status(Status::of_this_process(env!("CARGO_PKG_VERSION")))
        }
    }
}
