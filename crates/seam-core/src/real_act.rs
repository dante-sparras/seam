use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{Direction, Monitor, MouseButton};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub monitor: u32,
    pub x: u32,
    pub y: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_on: Option<Monitor>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RealAct {
    Click {
        at: Position,
        button: MouseButton,
        is_double: bool,
    },
    Type {
        text: String,
    },
    Press {
        keys: KeyCombination,
    },
    Scroll {
        at: Position,
        direction: Direction,
        amount: u8,
    },
}

impl fmt::Debug for RealAct {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Click { .. } => "Click",
            Self::Type { .. } => "Type, with its text left out",
            Self::Press { .. } => "Press, with its keys left out",
            Self::Scroll { .. } => "Scroll",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Win,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    Character(char),
    Function(u8),
    Return,
    Tab,
    Escape,
    Space,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    Win,
    ScrollLock,
    Pause,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct KeyCombination {
    pub modifiers: Vec<Modifier>,
    pub key: Key,
    written: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum InvalidKeys {
    #[error("{0} is not a key. Write keys as ctrl+shift+s, alt+tab, win, f5 or return")]
    Unknown(String),
    #[error("Windows does not let a program press ctrl+alt+delete")]
    SecureAttention,
}

impl KeyCombination {
    pub fn is_same_as(&self, other: &Self) -> bool {
        let lower = |key: Key| match key {
            Key::Character(character) => {
                Key::Character(character.to_lowercase().next().unwrap_or(character))
            }
            other => other,
        };
        self.modifiers == other.modifiers && lower(self.key) == lower(other.key)
    }
}

impl fmt::Display for KeyCombination {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.written)
    }
}

impl FromStr for KeyCombination {
    type Err = InvalidKeys;

    fn from_str(written: &str) -> Result<Self, Self::Err> {
        let (modifiers, key) = match written.strip_suffix("++") {
            Some(modifiers) => (Some(modifiers), "+"),
            None => match written.rsplit_once('+') {
                Some((modifiers, key)) if !key.is_empty() => (Some(modifiers), key),
                _ => (None, written),
            },
        };
        let mut parsed: Vec<Modifier> = modifiers
            .into_iter()
            .flat_map(|modifiers| modifiers.split('+'))
            .map(modifier)
            .collect::<Result<_, _>>()?;
        parsed.sort_unstable();
        parsed.dedup();
        let key = key_named(key)?;
        if key == Key::Delete && parsed.starts_with(&[Modifier::Ctrl, Modifier::Alt]) {
            return Err(InvalidKeys::SecureAttention);
        }
        Ok(Self {
            modifiers: parsed,
            key,
            written: written.to_owned(),
        })
    }
}

impl TryFrom<String> for KeyCombination {
    type Error = InvalidKeys;

    fn try_from(written: String) -> Result<Self, Self::Error> {
        written.parse()
    }
}

impl From<KeyCombination> for String {
    fn from(keys: KeyCombination) -> Self {
        keys.written
    }
}

fn modifier(name: &str) -> Result<Modifier, InvalidKeys> {
    match name.to_lowercase().as_str() {
        "ctrl" | "control" => Ok(Modifier::Ctrl),
        "alt" => Ok(Modifier::Alt),
        "shift" => Ok(Modifier::Shift),
        "win" => Ok(Modifier::Win),
        _ => Err(InvalidKeys::Unknown(name.to_owned())),
    }
}

fn key_named(name: &str) -> Result<Key, InvalidKeys> {
    let unknown = || InvalidKeys::Unknown(name.to_owned());
    let lower = name.to_lowercase();
    let mut characters = name.chars();
    if let (Some(character), None) = (characters.next(), characters.next()) {
        return if character.is_control() || character.is_whitespace() {
            Err(unknown())
        } else {
            Ok(Key::Character(character))
        };
    }
    Ok(match lower.as_str() {
        "return" | "enter" => Key::Return,
        "tab" => Key::Tab,
        "escape" | "esc" => Key::Escape,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "insert" => Key::Insert,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "win" => Key::Win,
        "scrolllock" => Key::ScrollLock,
        "pause" => Key::Pause,
        _ => {
            let number = lower.strip_prefix('f').ok_or_else(unknown)?;
            match number.parse() {
                Ok(number @ 1..=24) => Key::Function(number),
                _ => return Err(unknown()),
            }
        }
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn parse(written: &str) -> (Vec<Modifier>, Key) {
        let keys: KeyCombination = written.parse().unwrap();
        (keys.modifiers, keys.key)
    }

    #[test]
    fn keys_are_read_as_people_write_them() {
        assert_eq!(
            parse("Ctrl+Shift+s"),
            (vec![Modifier::Ctrl, Modifier::Shift], Key::Character('s'))
        );
        assert_eq!(parse("alt+F4"), (vec![Modifier::Alt], Key::Function(4)));
        assert_eq!(parse("ctrl++"), (vec![Modifier::Ctrl], Key::Character('+')));
        assert_eq!(parse("+"), (vec![], Key::Character('+')));
        assert_eq!(parse("win"), (vec![], Key::Win));
        assert_eq!(parse("å"), (vec![], Key::Character('å')));
    }

    #[test]
    fn what_is_not_a_key_is_named() {
        for written in ["", "ctrl+", "hyper+a", "f25", "f0", "ctrl+save", " "] {
            assert!(written.parse::<KeyCombination>().is_err(), "{written:?}");
        }
    }

    #[test]
    fn ctrl_alt_delete_is_refused_in_any_order() {
        for written in ["ctrl+alt+delete", "alt+ctrl+del", "alt+shift+ctrl+del"] {
            assert_eq!(
                written.parse::<KeyCombination>(),
                Err(InvalidKeys::SecureAttention)
            );
        }
    }
}
