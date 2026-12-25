use std::marker::PhantomData;

use seam_core::Instance;

use crate::{
    message::{App, Program, Service},
    win32::Account,
};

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
