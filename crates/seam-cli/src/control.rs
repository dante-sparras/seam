use std::io::Read;

use anyhow::{Context, anyhow, bail};
use clap::{Args, ValueEnum};
use rmcp::schemars::{self, JsonSchema};
use seam_core::{
    Act, AgentName, ComputerName, Direction, Effect, ElementId, Field, Instance, Look, MouseButton,
    Position, Seen, Spot, Window, WindowId,
};
use seam_ipc::Computer;
use serde::{Deserialize, Serialize};

use crate::{app::RunningApp, obstacle::explain};

pub const ANOTHER_ANSWER: &str = "the other computer answered another question";

#[derive(Args)]
pub struct Request {
    #[arg(long, value_name = "COMPUTER", help = "The paired computer")]
    pub on: String,
    #[arg(
        long,
        env = "SEAM_AGENT",
        help = "Your own name, shown at your cursor. Two agents with one name disturb each other"
    )]
    pub agent: AgentName,
    #[arg(long, help = "Print JSON")]
    pub json: bool,
}

#[derive(Args)]
pub struct ElementsOf {
    #[command(flatten)]
    request: Request,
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
    request: Request,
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

#[derive(Args, Deserialize, JsonSchema)]
#[group(required = true, multiple = false)]
pub struct Target {
    #[arg(long, help = "The element's id, from `seam elements`")]
    #[schemars(
        with = "Option<String>",
        description = "The element's id, from `elements`. Give this or a window"
    )]
    element: Option<ElementId>,
    #[arg(long, help = "The window's id, from `seam windows`")]
    #[schemars(description = "The window's id, from `windows`. Give this or an element")]
    window: Option<WindowId>,
}

#[derive(Args)]
pub struct Type {
    #[command(flatten)]
    request: Request,
    #[command(flatten)]
    target: Target,
    #[arg(help = "The text. Without it, the text comes from standard input")]
    text: Option<String>,
}

#[derive(Args)]
pub struct Press {
    #[command(flatten)]
    request: Request,
    #[command(flatten)]
    target: Target,
    #[arg(help = "One key, such as return, tab, escape, up, pagedown, f5 or a")]
    key: String,
}

#[derive(Args)]
pub struct Scroll {
    #[command(flatten)]
    request: Request,
    #[command(flatten)]
    target: Target,
    #[arg(value_enum)]
    direction: DirectionName,
    #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u8).range(1..=50))]
    amount: u8,
}

impl Target {
    pub fn field(self) -> anyhow::Result<Field> {
        match (self.element, self.window) {
            (Some(element), None) => Ok(Field::Element(element)),
            (None, Some(window)) => Ok(Field::Window(window)),
            _ => bail!("give either an element or a window"),
        }
    }
}

#[derive(Clone, Copy, ValueEnum, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ButtonName {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, ValueEnum, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum DirectionName {
    Up,
    Down,
    Left,
    Right,
}

impl From<ButtonName> for MouseButton {
    fn from(name: ButtonName) -> Self {
        match name {
            ButtonName::Left => Self::Left,
            ButtonName::Right => Self::Right,
            ButtonName::Middle => Self::Middle,
        }
    }
}

impl From<DirectionName> for Direction {
    fn from(name: DirectionName) -> Self {
        match name {
            DirectionName::Up => Self::Up,
            DirectionName::Down => Self::Down,
            DirectionName::Left => Self::Left,
            DirectionName::Right => Self::Right,
        }
    }
}

#[derive(Serialize)]
pub struct SeenWindows {
    pub computer: ComputerName,
    pub windows: Vec<Window>,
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

pub async fn windows(instance: &Instance, request: Request) -> anyhow::Result<()> {
    let json = request.json;
    let (computer, seen) = look_as_asked(instance, request, Look::Windows).await?;
    let Seen::Windows(windows) = seen else {
        bail!(ANOTHER_ANSWER);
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
        request,
        window,
        find,
    } = wanted;
    let json = request.json;
    let seen = look_as_asked(instance, request, Look::Elements { window, find }).await?;
    let (computer, Seen::Elements { tree, is_complete }) = seen else {
        bail!(ANOTHER_ANSWER);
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
        (None, Some((x, y))) => Spot::Position(Position {
            monitor: click.monitor,
            x,
            y,
            seen_on: None,
        }),
        (None, None) => bail!("say where to click, with --element or --at"),
    };
    let button = click.button.into();
    let is_double = click.double;
    let act = Act::Click {
        on,
        button,
        is_double,
    };
    perform(instance, click.request, act).await
}

pub async fn type_text(instance: &Instance, wanted: Type) -> anyhow::Result<()> {
    let into = wanted.target.field()?;
    let text = text_or_standard_input(wanted.text)?;
    perform(instance, wanted.request, Act::Type { into, text }).await
}

pub async fn press(instance: &Instance, press: Press) -> anyhow::Result<()> {
    let into = press.target.field()?;
    let act = Act::Press {
        into,
        key: press.key,
    };
    perform(instance, press.request, act).await
}

pub async fn scroll(instance: &Instance, scroll: Scroll) -> anyhow::Result<()> {
    let direction = scroll.direction.into();
    let act = Act::Scroll {
        within: scroll.target.field()?,
        direction,
        amount: scroll.amount,
    };
    perform(instance, scroll.request, act).await
}

async fn look_as_asked(
    instance: &Instance,
    request: Request,
    wanted: Look,
) -> anyhow::Result<(ComputerName, Seen)> {
    let app = RunningApp::of(instance)?;
    let computer = app.computer(&request.on).await?;
    let seen = look(&app, &computer, request.agent, wanted).await?;
    Ok((computer.name, seen))
}

async fn perform(instance: &Instance, request: Request, wanted: Act) -> anyhow::Result<()> {
    let app = RunningApp::of(instance)?;
    let computer = app.computer(&request.on).await?;
    let effect = act(&app, &computer, request.agent, wanted).await?;
    tell(computer.name, effect, request.json)
}

pub async fn look(
    app: &RunningApp,
    computer: &Computer,
    agent: AgentName,
    look: Look,
) -> anyhow::Result<Seen> {
    app.look(computer.id, agent, look)
        .await?
        .map_err(|obstacle| anyhow!(explain(&computer.name, &obstacle)))
}

pub async fn act(
    app: &RunningApp,
    computer: &Computer,
    agent: AgentName,
    act: Act,
) -> anyhow::Result<Effect> {
    app.act(computer.id, agent, act)
        .await?
        .map_err(|obstacle| anyhow!(explain(&computer.name, &obstacle)))
}

pub fn tell(computer: ComputerName, effect: Effect, json: bool) -> anyhow::Result<()> {
    if json {
        let done = Done { computer, effect };
        println!("{}", serde_json::to_string_pretty(&done)?);
    } else {
        println!("{}", in_words(effect));
    }
    Ok(())
}

pub fn in_words(effect: Effect) -> &'static str {
    match effect {
        Effect::Confirmed => "Done, and seen to work",
        Effect::NotConfirmed => "Sent. Look again to see whether it worked",
    }
}

pub fn text_or_standard_input(text: Option<String>) -> anyhow::Result<String> {
    if let Some(text) = text {
        return Ok(text);
    }
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .context("cannot read the text from standard input")?;
    Ok(text)
}

pub fn position(text: &str) -> Result<(u32, u32), String> {
    let wrong = || "a position is written as X,Y, such as 300,200".to_owned();
    let (x, y) = text.split_once(',').ok_or_else(wrong)?;
    let number = |text: &str| text.trim().parse().map_err(|_| wrong());
    Ok((number(x)?, number(y)?))
}
