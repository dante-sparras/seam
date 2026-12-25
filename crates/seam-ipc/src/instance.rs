use std::{fmt, str::FromStr};

use thiserror::Error;

use crate::win32::Account;

const LONGEST_NAME: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance(String);

#[derive(Debug, Error, PartialEq, Eq)]
#[error("an instance name is 1 to {LONGEST_NAME} lowercase letters, digits or hyphens")]
pub struct InvalidInstance;

impl FromStr for Instance {
    type Err = InvalidInstance;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if name.is_empty() || name.len() > LONGEST_NAME || !name.chars().all(allowed) {
            return Err(InvalidInstance);
        }
        Ok(Self(name.to_owned()))
    }
}

impl fmt::Display for Instance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint(String);

impl Endpoint {
    pub fn app(instance: &Instance, person: &Account) -> Self {
        Self(format!(r"\\.\pipe\seam.{instance}.app.{person}"))
    }

    pub fn service(instance: &Instance) -> Self {
        Self(format!(r"\\.\pipe\seam.{instance}.service"))
    }

    pub(crate) fn path(&self) -> &str {
        &self.0
    }
}
