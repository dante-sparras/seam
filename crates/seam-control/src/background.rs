use std::path::PathBuf;

use seam_core::{
    Act, AgentName, ComputerName, Direction, Effect, Field, Look, MouseButton, Seen, Spot, Window,
    WindowId,
};
use seam_screen::position_on_the_desktop;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::{
    ControlError, CuaError,
    cua_driver::CuaDriver,
    window::{process_of, window_at},
};

const FOLDER: &str = "cua-driver";

pub struct BackgroundControl(CuaDriver);

#[derive(Deserialize)]
struct CuaWindows {
    windows: Vec<CuaWindow>,
}

#[derive(Deserialize)]
struct CuaWindow {
    window_id: WindowId,
    app_name: String,
    title: String,
    minimized: bool,
}

#[derive(Deserialize)]
struct CuaTree {
    snapshot_id: String,
    tree_markdown: String,
    elements_complete: bool,
}

#[derive(Deserialize)]
struct CuaPicture {
    capture_id: String,
    screenshot_width: i32,
    screenshot_height: i32,
    window_bounds: CuaBounds,
}

#[derive(Deserialize)]
struct CuaBounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl BackgroundControl {
    pub fn beside(program: PathBuf) -> Self {
        Self(CuaDriver::in_folder(program.with_file_name(FOLDER)))
    }

    pub async fn look(
        &self,
        agent: &AgentName,
        from: &ComputerName,
        look: Look,
    ) -> Result<Seen, ControlError> {
        match look {
            Look::Windows => {
                let answer = self.0.call("list_windows", json!({})).await?;
                let CuaWindows { windows } = read(answer)?;
                let describe = |window: CuaWindow| Window {
                    id: window.window_id,
                    app: window.app_name,
                    title: window.title,
                    is_minimized: window.minimized,
                };
                Ok(Seen::Windows(windows.into_iter().map(describe).collect()))
            }
            Look::Elements { window, find } => {
                let mut arguments = on_window(window, agent, from)?;
                arguments.insert("include_screenshot".to_owned(), json!(false));
                if let Some(find) = find {
                    arguments.insert("query".to_owned(), json!(find));
                }
                let answer = self.0.call("get_window_state", arguments.into()).await?;
                let tree: CuaTree = read(answer)?;
                Ok(Seen::Elements {
                    tree: with_whole_ids(&tree.tree_markdown, &tree.snapshot_id),
                    is_complete: tree.elements_complete,
                })
            }
        }
    }

    pub async fn act(
        &self,
        agent: &AgentName,
        from: &ComputerName,
        act: Act,
    ) -> Result<Effect, ControlError> {
        let (tool, mut arguments) = match act {
            Act::Click {
                on,
                button,
                is_double,
            } => {
                let mut arguments = match on {
                    Spot::Element(element) => on_element(&element.into(), agent, from),
                    Spot::Position { monitor, x, y } => {
                        self.at_position(monitor, x, y, agent, from).await?
                    }
                };
                arguments.insert("button".to_owned(), json!(button_name(button)));
                arguments.insert("count".to_owned(), json!(if is_double { 2 } else { 1 }));
                ("click", arguments)
            }
            Act::Type { into, text } => {
                let mut arguments = match into {
                    Field::Element(element) => on_element(&element.into(), agent, from),
                    Field::Window(window) => on_window(window, agent, from)?,
                };
                arguments.insert("text".to_owned(), json!(text));
                arguments.insert("literal".to_owned(), json!(true));
                ("type_text", arguments)
            }
            Act::Press { window, key } => {
                let mut arguments = on_window(window, agent, from)?;
                arguments.insert("key".to_owned(), json!(key));
                ("press_key", arguments)
            }
            Act::Scroll {
                window,
                direction,
                amount,
            } => {
                let mut arguments = on_window(window, agent, from)?;
                arguments.insert("direction".to_owned(), json!(direction_name(direction)));
                arguments.insert("amount".to_owned(), json!(amount));
                ("scroll", arguments)
            }
        };
        arguments.insert("delivery_mode".to_owned(), json!("background"));
        let answer = self.0.call(tool, arguments.into()).await?;
        Ok(if answer["effect"] == "confirmed" {
            Effect::Confirmed
        } else {
            Effect::NotConfirmed
        })
    }

    async fn at_position(
        &self,
        monitor: u32,
        x: u32,
        y: u32,
        agent: &AgentName,
        from: &ComputerName,
    ) -> Result<Map<String, Value>, ControlError> {
        let (left, top) = position_on_the_desktop(monitor, x, y)?;
        let window = window_at(left, top).ok_or(ControlError::NothingThere)?;
        let mut arguments = on_window(window, agent, from)?;
        let mut look = arguments.clone();
        look.insert("include_accessibility_tree".to_owned(), json!(false));
        look.insert("max_image_dimension".to_owned(), json!(0));
        let picture: CuaPicture = read(self.0.call("get_window_state", look.into()).await?)?;
        let bounds = picture.window_bounds;
        let border = |outer: i32, inner: i32| (outer - inner) / 2;
        let x = left - bounds.x - border(bounds.width, picture.screenshot_width);
        let y = top - bounds.y - border(bounds.height, picture.screenshot_height);
        arguments.insert("capture_id".to_owned(), json!(picture.capture_id));
        arguments.insert("x".to_owned(), json!(x));
        arguments.insert("y".to_owned(), json!(y));
        Ok(arguments)
    }
}

fn read<T: for<'de> Deserialize<'de>>(answer: Value) -> Result<T, CuaError> {
    serde_json::from_value(answer).map_err(|_| CuaError::Stopped)
}

fn session(agent: &AgentName, from: &ComputerName) -> Value {
    json!(format!("{agent} on {from}"))
}

fn on_window(
    window: WindowId,
    agent: &AgentName,
    from: &ComputerName,
) -> Result<Map<String, Value>, ControlError> {
    let process = process_of(window).ok_or(ControlError::NoSuchWindow(window))?;
    Ok(Map::from_iter([
        ("window_id".to_owned(), json!(window)),
        ("pid".to_owned(), json!(process)),
        ("session".to_owned(), session(agent, from)),
    ]))
}

fn on_element(element: &String, agent: &AgentName, from: &ComputerName) -> Map<String, Value> {
    Map::from_iter([
        ("element_token".to_owned(), json!(element)),
        ("session".to_owned(), session(agent, from)),
    ])
}

fn button_name(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Left => "left",
        MouseButton::Right => "right",
        MouseButton::Middle => "middle",
    }
}

fn direction_name(direction: Direction) -> &'static str {
    match direction {
        Direction::Up => "up",
        Direction::Down => "down",
        Direction::Left => "left",
        Direction::Right => "right",
    }
}

fn with_whole_ids(tree: &str, snapshot: &str) -> String {
    let whole = |line: &str| {
        let start = line.len() - line.trim_start().len();
        match line[start..].strip_prefix("- [") {
            Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit()) => {
                format!("{}- [{snapshot}:{rest}\n", &line[..start])
            }
            _ => format!("{line}\n"),
        }
    };
    tree.lines().map(whole).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_get_ids_that_can_be_used_as_they_are() {
        let tree =
            "- Window \"[1] odd title\"\n  - [0] Edit \"Note\"\n    - [12] Button \"- [3]\"\n";

        assert_eq!(
            with_whole_ids(tree, "s0000002a"),
            "- Window \"[1] odd title\"\n  - [s0000002a:0] Edit \"Note\"\n    - [s0000002a:12] Button \"- [3]\"\n"
        );
    }
}
