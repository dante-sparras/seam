use std::{fmt, marker::PhantomData, str::FromStr};

use thiserror::Error;

use crate::{
    message::{App, Program, Service},
    win32::Account,
};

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
pub struct Endpoint<P: Program> {
    name_only_administrators_can_take: Option<String>,
    name_anyone_can_take: String,
    program: PhantomData<P>,
}

impl Endpoint<App> {
    pub fn app(instance: &Instance, person: &Account) -> Self {
        Self {
            name_only_administrators_can_take: None,
            name_anyone_can_take: format!(r"\\.\pipe\seam.{instance}.app.{person}"),
            program: PhantomData,
        }
    }
}

impl Endpoint<Service> {
    pub fn service(instance: &Instance) -> Self {
        let name = format!("seam.{instance}.service");
        Self {
            name_only_administrators_can_take: Some(format!(
                r"\\.\pipe\ProtectedPrefix\Administrators\{name}"
            )),
            name_anyone_can_take: format!(r"\\.\pipe\{name}"),
            program: PhantomData,
        }
    }
}

impl<P: Program> Endpoint<P> {
    pub(crate) fn path_to_listen_on(&self, account: &Account) -> &str {
        match &self.name_only_administrators_can_take {
            Some(path) if account.is_system() => path,
            _ => &self.name_anyone_can_take,
        }
    }

    pub(crate) fn paths_to_try(&self) -> impl Iterator<Item = &str> {
        self.name_only_administrators_can_take
            .iter()
            .chain([&self.name_anyone_can_take])
            .map(String::as_str)
    }
}
