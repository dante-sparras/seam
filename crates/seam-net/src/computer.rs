use std::{fmt, str::FromStr};

use aws_lc_rs::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const LONGEST_NAME: usize = 63;
const ID_BYTES: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ComputerName {
    type Err = InvalidName;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let allowed = |c: char| c.is_alphanumeric() || " .-_".contains(c);
        let blank = name.trim().is_empty();
        if blank || name.len() > LONGEST_NAME || !name.chars().all(allowed) {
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
    pub(crate) fn of_public_key(key: &[u8]) -> Self {
        let mut id = [0; ID_BYTES];
        id.copy_from_slice(digest(&SHA256, key).as_ref());
        Self(id)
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
