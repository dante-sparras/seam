use anyhow::Context;
use clap::Parser;
use seam_ipc::{Endpoint, Instance, Listener, Reply, Request, Status, current_account};

#[derive(Parser)]
#[command(version, about = "The part of Seam that runs as the signed-in person")]
struct Arguments {
    #[arg(long, env = "SEAM_INSTANCE", default_value = "default")]
    instance: Instance,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let instance = Arguments::parse().instance;
    let endpoint = Endpoint::app(&instance, &current_account()?);
    let listener =
        Listener::bind(&endpoint).with_context(|| format!("cannot start instance {instance}"))?;
    listener.serve(handle).await?;
    Ok(())
}

fn handle(request: Request) -> Reply {
    match request {
        Request::Status => Reply::Status(Status::of_this_process(env!("CARGO_PKG_VERSION"))),
    }
}
