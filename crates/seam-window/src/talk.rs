use std::{os::windows::process::CommandExt, process::Command};

use seam_core::{
    ComputerId, Instance, Layout, LoggedAction, Permission, PermissionStore, data_folder,
    last_actions_in,
};
use seam_ipc::{
    AgentsHere, App, AppReply, AppRequest, Computer, Endpoint, Pairing, Sharing, ThisComputer, ask,
    current_account,
};
use serde::Deserialize;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const LINES_OF_THE_LOG: usize = 40;

#[derive(Clone, Copy, Default)]
pub struct Wanted {
    pub log: bool,
    pub pairing: bool,
}

#[derive(Clone)]
pub struct Heard {
    pub this: ThisComputer,
    pub computers: Vec<Computer>,
    pub layout: Layout,
    pub sharing: Sharing,
    pub agents: AgentsHere,
    pub pairing: Pairing,
    pub log: Vec<LoggedAction>,
    pub not_approved_there: Vec<ComputerId>,
    pub may_capture: bool,
}

#[derive(Clone)]
pub struct Line {
    pub instance: Instance,
}

type Asked<T> = Result<T, String>;

impl Line {
    pub fn listen(&self, wanted: Wanted) -> Asked<Heard> {
        self.in_a_runtime(async |app| {
            let AppReply::ThisComputer(this) = said(app, AppRequest::ThisComputer).await? else {
                return Err(odd());
            };
            let AppReply::Computers(computers) = said(app, AppRequest::Computers).await? else {
                return Err(odd());
            };
            let AppReply::Layout(layout) = said(app, AppRequest::Layout).await? else {
                return Err(odd());
            };
            let AppReply::Sharing(sharing) = said(app, AppRequest::Sharing).await? else {
                return Err(odd());
            };
            let AppReply::Agents(agents) = said(app, AppRequest::Agents).await? else {
                return Err(odd());
            };
            let pairing = if wanted.pairing {
                match said(app, AppRequest::Pairing).await? {
                    AppReply::Pairing(pairing) => pairing,
                    _ => return Err(odd()),
                }
            } else {
                Pairing::Idle
            };
            let mut not_approved_there = Vec::new();
            if sharing.is_on && sharing.main == Some(this.id) {
                for computer in computers.iter().filter(|each| each.connected) {
                    let question = AppRequest::Check {
                        computer: computer.id,
                        permission: Permission::Share,
                    };
                    if let AppReply::Check(Err(seam_core::Obstacle::Refused { .. })) =
                        said(app, question).await?
                    {
                        not_approved_there.push(computer.id);
                    }
                }
            }
            Ok(Heard {
                this,
                computers,
                layout,
                sharing,
                agents,
                pairing,
                log: if wanted.log { self.log() } else { Vec::new() },
                not_approved_there,
                may_capture: PermissionStore::of(&self.instance).may_capture(),
            })
        })
    }

    fn log(&self) -> Vec<LoggedAction> {
        let folder = data_folder(&self.instance).ok();
        let actions = folder.and_then(|folder| last_actions_in(&folder, LINES_OF_THE_LOG).ok());
        let actions = actions.unwrap_or_default().into_iter().rev();
        actions
            .filter_map(|action| LoggedAction::deserialize(action).ok())
            .collect()
    }

    pub fn tell(&self, request: AppRequest) -> Asked<()> {
        self.in_a_runtime(async |app| match said(app, request).await? {
            AppReply::LayoutChanged(changed) => changed.map(|_| ()),
            AppReply::SharingTurned(changed) => changed.map(|_| ()),
            AppReply::ConfigChanged(changed) => changed,
            AppReply::NameShown(shown) => shown.map_err(|_| "that computer is off".to_owned()),
            AppReply::AgentsStopped { not_on } if !not_on.is_empty() => {
                let names: Vec<_> = not_on.iter().map(ToString::to_string).collect();
                Err(format!(
                    "agents could not be stopped on {}, because it does not answer",
                    names.join(", ")
                ))
            }
            _ => Ok(()),
        })
    }

    pub fn run_seam(&self, arguments: &[String]) -> Asked<()> {
        let own = std::env::current_exe().map_err(|error| error.to_string())?;
        let ran = Command::new(own.with_file_name("seam.exe"))
            .args(arguments)
            .args(["--instance", &self.instance.to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|error| format!("cannot run seam.exe: {error}"))?;
        if ran.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&ran.stderr);
        Err(said.trim().trim_start_matches("Error: ").to_owned())
    }

    fn in_a_runtime<T>(&self, talk: impl AsyncFnOnce(&Endpoint<App>) -> Asked<T>) -> Asked<T> {
        let account = current_account().map_err(|error| error.to_string())?;
        let app = Endpoint::app(&self.instance, &account);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())?;
        runtime.block_on(talk(&app))
    }
}

async fn said(app: &Endpoint<App>, request: AppRequest) -> Asked<AppReply> {
    match ask(app, &request).await {
        Ok(answer) => Ok(answer.reply),
        Err(error) => Err(format!("Seam does not answer: {error}")),
    }
}

fn odd() -> String {
    "Seam gave an unexpected answer. Is it another version than this window?".to_owned()
}
