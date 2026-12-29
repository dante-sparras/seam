use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::computer::LONGEST_NAME;
use crate::{ComputerId, ComputerName, InvalidName, Position};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AgentName(ComputerName);

impl FromStr for AgentName {
    type Err = InvalidAgentName;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        name.parse()
            .map(Self)
            .map_err(|InvalidName| InvalidAgentName)
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
#[error(
    "an agent name is 1 to {LONGEST_NAME} letters, digits, spaces, dots, hyphens or underscores, and starts with a letter or digit"
)]
pub struct InvalidAgentName;

impl TryFrom<String> for AgentName {
    type Error = InvalidAgentName;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        name.parse()
    }
}

impl From<AgentName> for String {
    fn from(name: AgentName) -> Self {
        name.to_string()
    }
}

impl fmt::Display for AgentName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Agent {
    pub name: AgentName,
    pub computer: ComputerId,
    pub computer_name: ComputerName,
}

impl fmt::Display for Agent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} on {}", self.name, self.computer_name)
    }
}

pub type WindowId = u32;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ElementId(String);

#[derive(Debug, Error, PartialEq, Eq)]
#[error("an element is written as `seam elements` shows it, such as s0000002a:11")]
pub struct InvalidElement;

impl FromStr for ElementId {
    type Err = InvalidElement;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let is_number = |digits: &str, is_digit: fn(&u8) -> bool| {
            !digits.is_empty() && digits.len() <= 8 && digits.as_bytes().iter().all(is_digit)
        };
        let (snapshot, row) = text
            .strip_prefix('s')
            .and_then(|rest| rest.split_once(':'))
            .ok_or(InvalidElement)?;
        if !is_number(snapshot, u8::is_ascii_hexdigit) || !is_number(row, u8::is_ascii_digit) {
            return Err(InvalidElement);
        }
        Ok(Self(text.to_owned()))
    }
}

impl TryFrom<String> for ElementId {
    type Error = InvalidElement;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<ElementId> for String {
    fn from(element: ElementId) -> Self {
        element.0
    }
}

impl fmt::Display for ElementId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub id: WindowId,
    pub app: String,
    pub title: String,
    pub is_minimized: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    Windows,
    Elements {
        window: WindowId,
        find: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Seen {
    Windows(Vec<Window>),
    Elements { tree: String, is_complete: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spot {
    Element(ElementId),
    Position(Position),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Element(ElementId),
    Window(WindowId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    Click {
        on: Spot,
        button: MouseButton,
        is_double: bool,
    },
    Type {
        into: Field,
        text: String,
    },
    Press {
        into: Field,
        key: String,
    },
    Scroll {
        within: Field,
        direction: Direction,
        amount: u8,
    },
}

impl fmt::Debug for Act {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Click { .. } => "Click",
            Self::Type { .. } => "Type, with its text left out",
            Self::Press { .. } => "Press, with its key left out",
            Self::Scroll { .. } => "Scroll",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Confirmed,
    NotConfirmed,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_element_is_a_snapshot_and_a_row() {
        assert!("s0000002a:11".parse::<ElementId>().is_ok());
        for text in [
            "",
            "s:1",
            "s1",
            "s1:",
            "x1:1",
            "s1:a",
            "s1:1 ",
            "s1:1:1",
            "s123456789:1",
        ] {
            assert_eq!(text.parse::<ElementId>(), Err(InvalidElement), "{text:?}");
        }
    }
}
