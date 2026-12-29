mod app;
mod computers;
mod control;
mod crossing;
mod detached;
mod elevation;
mod layout;
mod log;
mod mcp;
mod obstacle;
mod pair;
mod permissions;
mod pictures;
mod real;
mod screenshot;
mod sharing;
mod start;
mod status;
mod unpair;
mod window;

use std::process::ExitCode;

use clap::{Parser, Subcommand};
use seam_core::{Change, Instance, Permission};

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
    #[command(
        about = "Start Seam on this computer",
        long_about = "Start Seam on this computer, if it is not running yet. It goes on running when \
                      this terminal closes."
    )]
    Start(start::Options),
    #[command(about = "Open Seam's window, or bring it to the front")]
    Window,
    #[command(about = "List the paired computers")]
    Computers {
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "Let a paired computer see or control this one. Asks for an administrator")]
    Allow(permissions::Subject),
    #[command(about = "Stop letting a paired computer do something. Asks for an administrator")]
    Deny(permissions::Subject),
    #[command(about = "Ask a paired computer whether it lets this one do something")]
    Check {
        #[arg(help = "The paired computer's name")]
        computer: String,
        #[arg(help = "see, control, secure-desktop or share")]
        permission: Permission,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(
        about = "Take a picture of a paired computer's screen",
        long_about = "Take a picture of one monitor of a paired computer. The picture has one pixel \
                      for each pixel of the monitor, so a position in it is a position on that \
                      monitor."
    )]
    Screenshot(screenshot::Wanted),
    #[command(about = "List the windows of a paired computer")]
    Windows(control::Request),
    #[command(about = "Show the buttons, fields and other elements of a window")]
    Elements(control::ElementsOf),
    #[command(
        about = "Click in the background, without moving the person's pointer",
        long_about = "Click an element or a position on a paired computer. It does not move the \
                      person's pointer or change which window they are using."
    )]
    Click(control::Click),
    #[command(about = "Type text in the background")]
    Type(control::Type),
    #[command(about = "Press one key in the background")]
    Press(control::Press),
    #[command(about = "Scroll a window in the background")]
    Scroll(control::Scroll),
    #[command(
        subcommand,
        about = "Use the real mouse and keyboard, while the person is idle",
        long_about = "Use the real mouse and keyboard of a paired computer, for what cannot be done \
                      in the background. It fails with \"user is active\" unless the person there is \
                      idle, and stops as soon as they touch anything."
    )]
    Real(real::Real),
    #[command(
        about = "Offer the commands for agents as an MCP server",
        long_about = "Offer the commands for agents as an MCP server on standard input and output. \
                      The program that runs the agent starts it, such as with: \
                      claude mcp add seam -- seam mcp"
    )]
    Mcp(mcp::Options),
    #[command(about = "Show what agents did on this computer")]
    Log(log::Wanted),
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
    #[command(
        about = "Show how the computers stand, or move them and choose the main one",
        long_about = "Show how the computers stand on the desk, and where the shared pointer can \
                      cross. The layout is the same on all of them, so a change on one reaches the \
                      others."
    )]
    Layout(layout::Wanted),
    #[command(
        about = "Turn sharing the mouse and keyboard on or off, on all computers",
        long_about = "Turn sharing the mouse and keyboard on or off, on all computers. The mouse of \
                      the main computer then crosses where computers touch in `seam layout`, to those \
                      that allow it with: seam allow <main computer> share"
    )]
    Sharing(sharing::Wanted),
    #[command(
        about = "Show or change how the shared pointer crosses, the same on all computers",
        long_about = "Show or change how the shared pointer crosses: a delay or a double tap at the \
                      edge, the key that keeps it on one computer, hotkeys that cross, and whether \
                      the clipboard comes along."
    )]
    Crossing(crossing::Wanted),
    #[command(
        about = "Remove a paired computer",
        long_about = "Remove a paired computer and close its connection at once. If it had \
                      permissions on this computer, an administrator then has to approve taking them \
                      away, or it gets them back when you pair it again. The other computer keeps showing this one as not \
                      connected, until you unpair it there too."
    )]
    Unpair(unpair::Subject),
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<ExitCode> {
    let Arguments { instance, command } = Arguments::parse();
    match command {
        Command::Status { json } => status::show(&instance, json).await?,
        Command::Start(options) => start::start(&instance, &options).await?,
        Command::Computers { json } => computers::show(&instance, json).await?,
        Command::Allow(subject) => {
            permissions::change(&instance, Change::Allow, &subject).await?;
        }
        Command::Deny(subject) => permissions::change(&instance, Change::Deny, &subject).await?,
        Command::Screenshot(wanted) => screenshot::save(&instance, wanted).await?,
        Command::Windows(request) => control::windows(&instance, request).await?,
        Command::Elements(wanted) => control::elements(&instance, wanted).await?,
        Command::Click(click) => control::click(&instance, click).await?,
        Command::Type(wanted) => control::type_text(&instance, wanted).await?,
        Command::Press(press) => control::press(&instance, press).await?,
        Command::Scroll(scroll) => control::scroll(&instance, scroll).await?,
        Command::Mcp(options) => mcp::serve(&instance, options).await?,
        Command::Layout(wanted) => layout::show_or_change(&instance, wanted).await?,
        Command::Sharing(wanted) => sharing::show_or_turn(&instance, &wanted).await?,
        Command::Window => window::open(&instance)?,
        Command::Crossing(wanted) => crossing::show_or_change(&instance, wanted).await?,
        Command::Unpair(subject) => unpair::unpair(&instance, &subject).await?,
        Command::Log(wanted) => log::show(&instance, &wanted)?,
        Command::Real(real) => real::perform(&instance, real).await?,
        Command::Check {
            computer,
            permission,
            json,
        } => return permissions::check(&instance, &computer, permission, json).await,
        Command::Pair { computer, json } => return pair::pair(&instance, computer, json).await,
    }
    Ok(ExitCode::SUCCESS)
}
