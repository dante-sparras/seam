mod app;
mod computers;
mod elevation;
mod pair;
mod permissions;
mod status;

use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use seam_core::{Instance, Permission};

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
    #[command(about = "List the paired computers")]
    Computers {
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "Let a paired computer see or control this one. Asks for an administrator")]
    Allow(Change),
    #[command(about = "Stop letting a paired computer do something. Asks for an administrator")]
    Deny(Change),
    #[command(about = "Ask a paired computer whether it lets this one do something")]
    Check {
        #[arg(help = "The paired computer's name")]
        computer: String,
        #[arg(help = "see, control or secure-desktop")]
        permission: Permission,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(
        about = "Pair with another computer",
        long_about = "Pair with another computer. Run it without a name on one computer, and with \
                      the first computer's name on the other. Then compare the code that both show."
    )]
    Pair {
        #[arg(help = "The other computer's name or address. Without it, wait for the other one")]
        computer: Option<String>,
        #[arg(
            long,
            help = "Print one line of JSON for each step, and read yes or no as a line of input"
        )]
        json: bool,
    },
}

#[derive(Args)]
struct Change {
    #[arg(help = "The paired computer's name")]
    computer: String,
    #[arg(required = true, help = "see, control or secure-desktop")]
    permissions: Vec<Permission>,
    #[arg(long, help = "Print JSON")]
    json: bool,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<ExitCode> {
    let Arguments { instance, command } = Arguments::parse();
    match command {
        Command::Status { json } => status::show(&instance, json).await?,
        Command::Computers { json } => computers::show(&instance, json).await?,
        Command::Allow(change) => {
            permissions::allow(
                &instance,
                &change.computer,
                &change.permissions,
                change.json,
            )
            .await?;
        }
        Command::Deny(change) => {
            permissions::deny(
                &instance,
                &change.computer,
                &change.permissions,
                change.json,
            )
            .await?;
        }
        Command::Check {
            computer,
            permission,
            json,
        } => return permissions::check(&instance, &computer, permission, json).await,
        Command::Pair { computer, json } => return pair::pair(&instance, computer, json).await,
    }
    Ok(ExitCode::SUCCESS)
}
