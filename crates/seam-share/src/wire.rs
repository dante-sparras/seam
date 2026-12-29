use seam_core::ComputerId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spot {
    pub monitor: u32,
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Button {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl Button {
    pub fn key(self) -> u16 {
        match self {
            Self::Left => 1,
            Self::Right => 2,
            Self::Middle => 4,
            Self::Back => 5,
            Self::Forward => 6,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stroke {
    pub key: u16,
    pub scan: u16,
    pub is_extended: bool,
    pub is_down: bool,
    pub keyboard_layout: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl std::fmt::Debug for Stroke {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.is_down {
            "a key going down"
        } else {
            "a key going up"
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toggles {
    pub caps: bool,
    pub num: bool,
    pub scroll: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToOther {
    Enter {
        visit: u32,
        at: Spot,
        toggles: Toggles,
    },
    Move {
        right: i32,
        down: i32,
    },
    Button {
        button: Button,
        is_down: bool,
    },
    Wheel {
        up: i32,
        right: i32,
    },
    Key(Stroke),
    Leave,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToMain {
    Reached {
        visit: u32,
        to: ComputerId,
        at: Spot,
    },
}
