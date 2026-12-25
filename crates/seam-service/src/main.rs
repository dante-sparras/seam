mod failure;
mod program_files;
mod registration;
mod windows_service_host;

use anyhow::Context;
use clap::{Parser, Subcommand};
use seam_ipc::{Endpoint, Instance, Listener, ServiceReply, ServiceRequest, Status};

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
            result = listener.serve(handle) => result?,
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
