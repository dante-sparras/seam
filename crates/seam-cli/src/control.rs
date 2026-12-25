use std::io::Read;

use anyhow::{Context, bail};
use clap::{Args, ValueEnum};
use seam_core::{
    Act, AgentName, ComputerName, Direction, Effect, ElementId, Field, Instance, Look, MouseButton,
    Seen, Spot, Window, WindowId,
};
use seam_ipc::Computer;
use serde::Serialize;

use crate::{app::RunningApp, obstacle::explain};

#[derive(Args)]
pub struct Where {
    #[arg(long, value_name = "COMPUTER", help = "The paired computer")]
    on: String,
    #[arg(
        long,
        env = "SEAM_AGENT",
        default_value = "agent",
        help = "The name shown at the agent's cursor"
    )]
    agent: AgentName,
    #[arg(long, help = "Print JSON")]
    json: bool,
}

#[derive(Args)]
pub struct ElementsOf {
    #[command(flatten)]
    place: Where,
    #[arg(long, help = "The window's id, from `seam windows`")]
    window: WindowId,
    #[arg(
        long,
        value_name = "TEXT",
        help = "Show only elements that contain this text"
    )]
    find: Option<String>,
}

#[derive(Args)]
#[group(id = "spot", required = true, multiple = false, args = ["element", "at"])]
pub struct Click {
    #[command(flatten)]
    place: Where,
    #[arg(long, help = "The element's id, from `seam elements`")]
    element: Option<ElementId>,
    #[arg(
        long,
        value_name = "X,Y",
        value_parser = position,
        help = "A position in a picture from `seam screenshot`"
    )]
    at: Option<(u32, u32)>,
    #[arg(
        long,
        default_value_t = 1,
        requires = "at",
        help = "The monitor that the position is on"
    )]
    monitor: u32,
    #[arg(long, value_enum, default_value_t = ButtonName::Left)]
    button: ButtonName,
    #[arg(long, help = "Click twice")]
    double: bool,
}

#[derive(Args)]
#[group(id = "field", required = true, multiple = false, args = ["element", "window"])]
pub struct Type {
    #[command(flatten)]
    place: Where,
    #[arg(long, help = "The element's id, from `seam elements`")]
    element: Option<ElementId>,
    #[arg(long, help = "The window's id. The text goes to its focused element")]
    window: Option<WindowId>,
    #[arg(help = "The text. Without it, the text comes from standard input")]
    text: Option<String>,
}

#[derive(Args)]
pub struct Press {
    #[command(flatten)]
    place: Where,
    #[arg(long, help = "The window's id, from `seam windows`")]
    window: WindowId,
    #[arg(help = "One key, such as return, tab, escape, up, pagedown, f5 or a")]
    key: String,
}

#[derive(Args)]
pub struct Scroll {
    #[command(flatten)]
    place: Where,
    #[arg(long, help = "The window's id, from `seam windows`")]
    window: WindowId,
    #[arg(value_enum)]
    direction: DirectionName,
    #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u8).range(1..=50))]
    amount: u8,
}

#[derive(Clone, Copy, ValueEnum)]
enum ButtonName {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, ValueEnum)]
enum DirectionName {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Serialize)]
struct SeenWindows {
    computer: ComputerName,
    windows: Vec<Window>,
}

#[derive(Serialize)]
struct SeenElements {
    computer: ComputerName,
    tree: String,
    is_complete: bool,
}

#[derive(Serialize)]
struct Done {
    computer: ComputerName,
    effect: Effect,
}

pub async fn windows(instance: &Instance, place: Where) -> anyhow::Result<()> {
    let json = place.json;
    let (computer, Seen::Windows(windows)) = look(instance, place, Look::Windows).await? else {
        bail!("the other computer answered another question");
    };
    if json {
        let seen = SeenWindows { computer, windows };
        println!("{}", serde_json::to_string_pretty(&seen)?);
        return Ok(());
    }
    for window in windows {
        let state = if window.is_minimized {
            " (minimized)"
        } else {
            ""
        };
        println!("{}  {}: {}{state}", window.id, window.app, window.title);
    }
    Ok(())
}

pub async fn elements(instance: &Instance, wanted: ElementsOf) -> anyhow::Result<()> {
    let ElementsOf {
        place,
        window,
        find,
    } = wanted;
    let json = place.json;
    let seen = look(instance, place, Look::Elements { window, find }).await?;
    let (computer, Seen::Elements { tree, is_complete }) = seen else {
        bail!("the other computer answered another question");
    };
    if json {
        let seen = SeenElements {
            computer,
            tree,
            is_complete,
        };
        println!("{}", serde_json::to_string_pretty(&seen)?);
        return Ok(());
    }
    print!("{tree}");
    if !is_complete {
        println!("There are more elements. To narrow them down, use --find");
    }
    Ok(())
}

pub async fn click(instance: &Instance, click: Click) -> anyhow::Result<()> {
    let on = match (click.element, click.at) {
        (Some(element), _) => Spot::Element(element),
        (None, Some((x, y))) => Spot::Position {
            monitor: click.monitor,
            x,
            y,
        },
        (None, None) => bail!("say where to click, with --element or --at"),
    };
    let button = match click.button {
        ButtonName::Left => MouseButton::Left,
        ButtonName::Right => MouseButton::Right,
        ButtonName::Middle => MouseButton::Middle,
    };
    let is_double = click.double;
    let act = Act::Click {
        on,
        button,
        is_double,
    };
    perform(instance, click.place, act).await
}

pub async fn type_text(instance: &Instance, wanted: Type) -> anyhow::Result<()> {
    let into = match (wanted.element, wanted.window) {
        (Some(element), _) => Field::Element(element),
        (None, Some(window)) => Field::Window(window),
        (None, None) => bail!("say where to type, with --element or --window"),
    };
    let text = match wanted.text {
        Some(text) => text,
        None => {
            let mut text = String::new();
            std::io::stdin()
                .read_to_string(&mut text)
                .context("cannot read the text from standard input")?;
            text
        }
    };
    perform(instance, wanted.place, Act::Type { into, text }).await
}

pub async fn press(instance: &Instance, press: Press) -> anyhow::Result<()> {
    let Press { place, window, key } = press;
    perform(instance, place, Act::Press { window, key }).await
}

pub async fn scroll(instance: &Instance, scroll: Scroll) -> anyhow::Result<()> {
    let direction = match scroll.direction {
        DirectionName::Up => Direction::Up,
        DirectionName::Down => Direction::Down,
        DirectionName::Left => Direction::Left,
        DirectionName::Right => Direction::Right,
    };
    let act = Act::Scroll {
        window: scroll.window,
        direction,
        amount: scroll.amount,
    };
    perform(instance, scroll.place, act).await
}

async fn look(
    instance: &Instance,
    place: Where,
    look: Look,
) -> anyhow::Result<(ComputerName, Seen)> {
    let app = RunningApp::of(instance)?;
    let Computer { id, name, .. } = app.computer(&place.on).await?;
    match app.look(id, place.agent, look).await? {
        Ok(seen) => Ok((name, seen)),
        Err(obstacle) => bail!(explain(&name, &obstacle)),
    }
}

async fn perform(instance: &Instance, place: Where, act: Act) -> anyhow::Result<()> {
    let app = RunningApp::of(instance)?;
    let Computer { id, name, .. } = app.computer(&place.on).await?;
    let effect = match app.act(id, place.agent, act).await? {
        Ok(effect) => effect,
        Err(obstacle) => bail!(explain(&name, &obstacle)),
    };
    if place.json {
        let done = Done {
            computer: name,
            effect,
        };
        println!("{}", serde_json::to_string_pretty(&done)?);
    } else {
        println!(
            "{}",
            match effect {
                Effect::Confirmed => "Done, and seen to work",
                Effect::NotConfirmed => "Sent. Look again to see whether it worked",
            }
        );
    }
    Ok(())
}

fn position(text: &str) -> Result<(u32, u32), String> {
    let wrong = || "a position is written as X,Y, such as 300,200".to_owned();
    let (x, y) = text.split_once(',').ok_or_else(wrong)?;
    let number = |text: &str| text.trim().parse().map_err(|_| wrong());
    Ok((number(x)?, number(y)?))
}
