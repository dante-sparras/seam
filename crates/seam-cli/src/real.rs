use anyhow::anyhow;
use clap::{Args, Subcommand};
use seam_core::{AgentName, Effect, Instance, KeyCombination, Position, RealAct};
use seam_ipc::Computer;

use crate::{
    app::RunningApp,
    control::{ButtonName, DirectionName, Request, position, tell, text_or_standard_input},
    obstacle::explain,
};

#[derive(Subcommand)]
pub enum Real {
    #[command(about = "Move the real pointer and click")]
    Click {
        #[command(flatten)]
        request: RealRequest,
        #[command(flatten)]
        place: Place,
        #[arg(long, value_enum, default_value_t = ButtonName::Left)]
        button: ButtonName,
        #[arg(long, help = "Click twice")]
        double: bool,
    },
    #[command(about = "Type text into whatever has the focus")]
    Type {
        #[command(flatten)]
        request: RealRequest,
        #[arg(help = "The text. Without it, the text comes from standard input")]
        text: Option<String>,
    },
    #[command(about = "Press a key or a key combination")]
    Press {
        #[command(flatten)]
        request: RealRequest,
        #[arg(help = "Such as ctrl+shift+s, alt+tab, win, f5 or return")]
        keys: KeyCombination,
    },
    #[command(about = "Move the real pointer and turn the wheel")]
    Scroll {
        #[command(flatten)]
        request: RealRequest,
        #[command(flatten)]
        place: Place,
        #[arg(value_enum)]
        direction: DirectionName,
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u8).range(1..=50))]
        amount: u8,
    },
}

#[derive(Args)]
pub struct RealRequest {
    #[command(flatten)]
    common: Request,
    #[arg(
        long,
        value_name = "SECONDS",
        default_value_t = 0,
        value_parser = clap::value_parser!(u8).range(0..=60),
        help = "How long to wait for the person to be idle. Without it, fail at once"
    )]
    wait: u8,
}

#[derive(Args)]
pub struct Place {
    #[arg(
        long,
        value_name = "X,Y",
        value_parser = position,
        help = "A position in a picture from `seam screenshot`"
    )]
    at: (u32, u32),
    #[arg(
        long,
        default_value_t = 1,
        help = "The monitor that the position is on"
    )]
    monitor: u32,
}

impl From<Place> for Position {
    fn from(Place { at, monitor }: Place) -> Self {
        Self {
            monitor,
            x: at.0,
            y: at.1,
            seen_on: None,
        }
    }
}

pub async fn perform(instance: &Instance, real: Real) -> anyhow::Result<()> {
    let (request, act) = match real {
        Real::Click {
            request,
            place,
            button,
            double,
        } => {
            let act = RealAct::Click {
                at: place.into(),
                button: button.into(),
                is_double: double,
            };
            (request, act)
        }
        Real::Type { request, text } => {
            let text = text_or_standard_input(text)?;
            (request, RealAct::Type { text })
        }
        Real::Press { request, keys } => (request, RealAct::Press { keys }),
        Real::Scroll {
            request,
            place,
            direction,
            amount,
        } => {
            let act = RealAct::Scroll {
                at: place.into(),
                direction: direction.into(),
                amount,
            };
            (request, act)
        }
    };
    let RealRequest { common, wait } = request;
    let app = RunningApp::of(instance)?;
    let computer = app.computer(&common.on).await?;
    let effect = use_real_input(&app, &computer, common.agent, act, wait).await?;
    tell(computer.name, effect, common.json)
}

pub async fn use_real_input(
    app: &RunningApp,
    computer: &Computer,
    agent: AgentName,
    act: RealAct,
    wait: u8,
) -> anyhow::Result<Effect> {
    app.use_real_input(computer.id, agent, act, wait)
        .await?
        .map_err(|obstacle| anyhow!(explain(&computer.name, &obstacle)))
}
