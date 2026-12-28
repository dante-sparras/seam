use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub(crate) const LONGEST_NAME: usize = 63;
const ID_BYTES: usize = 32;
const INVISIBLE_LETTERS: [char; 6] = [
    '\u{115f}', '\u{1160}', '\u{17b4}', '\u{17b5}', '\u{3164}', '\u{ffa0}',
];

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ComputerName(String);

#[derive(Debug, Error, PartialEq, Eq)]
#[error(
    "a computer name is 1 to {LONGEST_NAME} letters, digits, spaces, dots, hyphens or underscores"
)]
pub struct InvalidName;

impl ComputerName {
    pub fn matches_ignoring_case(&self, other: &str) -> bool {
        self.0.to_lowercase() == other.to_lowercase()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ComputerName {
    type Err = InvalidName;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let allowed = |c: char| {
            (c.is_alphanumeric() && !INVISIBLE_LETTERS.contains(&c)) || " .-_".contains(c)
        };
        let starts_well = name.starts_with(char::is_alphanumeric);
        if !starts_well || name.len() > LONGEST_NAME || !name.chars().all(allowed) {
            return Err(InvalidName);
        }
        Ok(Self(name.to_owned()))
    }
}

impl TryFrom<String> for ComputerName {
    type Error = InvalidName;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        name.parse()
    }
}

impl From<ComputerName> for String {
    fn from(name: ComputerName) -> Self {
        name.0
    }
}

impl fmt::Display for ComputerName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ComputerId([u8; ID_BYTES]);

#[derive(Debug, Error, PartialEq, Eq)]
#[error("a computer id is {} hexadecimal digits", ID_BYTES * 2)]
pub struct InvalidId;

impl ComputerId {
    pub const fn from_bytes(id: [u8; ID_BYTES]) -> Self {
        Self(id)
    }

    pub fn start(&self) -> String {
        let digits = self.to_string();
        [0, 4, 8, 12].map(|at| &digits[at..at + 4]).join(" ")
    }
}

impl FromStr for ComputerId {
    type Err = InvalidId;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.len() != ID_BYTES * 2 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(InvalidId);
        }
        let mut id = [0; ID_BYTES];
        for (byte, digits) in id.iter_mut().zip(text.as_bytes().chunks(2)) {
            let digits = std::str::from_utf8(digits).map_err(|_| InvalidId)?;
            *byte = u8::from_str_radix(digits, 16).map_err(|_| InvalidId)?;
        }
        Ok(Self(id))
    }
}

impl TryFrom<String> for ComputerId {
    type Error = InvalidId;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<ComputerId> for String {
    fn from(id: ComputerId) -> Self {
        id.to_string()
    }
}

impl fmt::Display for ComputerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_safe_to_show_and_to_type_in_a_command() {
        for name in [
            "",
            " ",
            "-json",
            "a\"b",
            "a$b",
            "a;b",
            "a\nb",
            "a\u{202e}b",
            "\u{3164}",
        ] {
            assert_eq!(name.parse::<ComputerName>(), Err(InvalidName), "{name:?}");
        }
        assert!("Dante's".parse::<ComputerName>().is_err());
        assert!("Skrivbord 2".parse::<ComputerName>().is_ok());
    }

    #[test]
    fn the_start_of_a_key_is_shown_in_groups() {
        let id = ComputerId::from_bytes([0xab; 32]);

        assert_eq!(id.start(), "abab abab abab abab");
    }
}
