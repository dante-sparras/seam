mod failure;
mod registration;
mod windows_service_host;

use anyhow::Context;
use clap::{Parser, Subcommand};
use seam_core::{ComputerId, Instance, Permission, PermissionFile};
use seam_ipc::{Endpoint, Listener, ServiceReply, ServiceRequest, Status};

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
    #[command(about = "Stop and remove the service. Needs an administrator")]
    Uninstall,
    #[command(about = "Run in this terminal as the current user, for development")]
    Console,
    #[command(about = "Change what a paired computer may do to this one. Needs an administrator")]
    Permissions {
        #[arg(long, help = "The id that `seam computers --json` shows")]
        computer: ComputerId,
        #[arg(long)]
        allow: Vec<Permission>,
        #[arg(long)]
        deny: Vec<Permission>,
    },
    #[command(hide = true)]
    Run,
}

fn main() -> anyhow::Result<()> {
    let arguments = Arguments::parse();
    let instance = arguments.instance;
    match arguments.command {
        Command::Install => registration::install(&instance),
        Command::Uninstall => registration::uninstall(&instance),
        Command::Console => run_until(&instance, std::future::pending(), || Ok(())),
        Command::Permissions {
            computer,
            allow,
            deny,
        } => PermissionFile::of(&instance)?
            .change(computer, &allow, &deny)
            .context("cannot change permissions. Run this as an administrator"),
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
        tokio::select! {
            result = listener.serve(|request| std::future::ready(handle(request))) => result?,
            () = stop => {}
        }
        Ok(())
    })
}

fn handle(request: ServiceRequest) -> ServiceReply {
    match request {
        ServiceRequest::Status => {
            ServiceReply::Status(Status::of_this_process(env!("CARGO_PKG_VERSION")))
        }
    }
}
