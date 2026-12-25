mod status;

use clap::{Parser, Subcommand};
use seam_ipc::Instance;

#[derive(Parser)]
#[command(
    name = "seam",
    version,
    about = "One mouse and keyboard across your computers"
)]
struct Arguments {
    #[arg(
        long,
        global = true,
        env = "SEAM_INSTANCE",
        default_value = "default",
        help = "Which copy of Seam to talk to"
    )]
    instance: Instance,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Show whether the app and the service are running")]
    Status {
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let arguments = Arguments::parse();
    match arguments.command {
        Command::Status { json } => status::show(&arguments.instance, json).await,
    }
}
