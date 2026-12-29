use std::{
    future::ready,
    pin::Pin,
    sync::{Arc, OnceLock},
    time::Duration,
};

use seam_control::BackgroundControl;
use seam_core::{
    Act, Agent, ComputerId, ComputerName, Effect, Look, Obstacle, Permission, PermissionStore,
    Permissions, Presence, RealAct, Screenshot, Shared, USUAL_IDLE_TIME,
};
use seam_input::{PersonWatch, RealInput, Rules, Trouble, WindowsHands};
use seam_net::{Answering, ClipboardRequest, RemoteAnswer, RemoteReply, ShareStream, ThisComputer};
use seam_screen::{Picture, monitors_on_the_desk, take_picture};
use seam_sign::show_name_on;

use crate::{
    choices::SharedChoices, config::ConfigFile, log::Action, oversight::Oversight, sharing::Sharing,
};

type BeingShared = Pin<Box<dyn Future<Output = ()> + Send>>;

pub struct SignedInComputer {
    pub permissions: Arc<PermissionStore>,
    pub background: Arc<BackgroundControl>,
    pub person: PersonWatch,
    pub config: ConfigFile,
    pub real_input: Arc<RealInput<WindowsHands, PersonWatch>>,
    pub choices: Arc<SharedChoices>,
    pub sharing: Arc<OnceLock<Arc<Sharing>>>,
    pub name: ComputerName,
}

impl ThisComputer for SignedInComputer {
    fn permissions_of(&self, other: ComputerId) -> Permissions {
        self.permissions.permissions_of(other)
    }

    fn presence(&self) -> Presence {
        let idle_time = self.config.idle_time().unwrap_or(USUAL_IDLE_TIME);
        self.person.presence(idle_time)
    }

    fn agree_with(&self, theirs: Shared) -> Shared {
        self.choices.agree_with(theirs)
    }

    fn pointer_is_on(&self) -> Option<ComputerId> {
        self.sharing.get()?.pointer_is_on()
    }

    fn be_shared_by(&self, stream: ShareStream) -> BeingShared {
        let sharing = self.sharing.get().cloned();
        Box::pin(async move {
            if let Some(sharing) = sharing {
                sharing.be_shared_by(stream).await;
            }
        })
    }

    fn show_name(&self) {
        show_name_here(&self.name);
    }

    fn stop_agents(&self, _: &ComputerName) {}

    fn share_clipboard(&self, with: ComputerId, request: ClipboardRequest) -> Answering {
        let sharing = self.sharing.get().cloned();
        Box::pin(async move {
            let sharing = sharing.ok_or(Obstacle::NoAnswer)?;
            sharing.share_clipboard(with, request).await
        })
    }

    fn look(&self, agent: Agent, look: Look) -> Answering {
        let background = Arc::clone(&self.background);
        Box::pin(async move {
            let seen = background.look(&agent, look).await;
            seen.map(|seen| RemoteReply::Seen(seen).into())
                .map_err(Obstacle::failed)
        })
    }

    fn act(&self, agent: Agent, act: Act) -> Answering {
        let background = Arc::clone(&self.background);
        let person = self.person.clone();
        Box::pin(async move {
            let _acting = person.an_agent_acts();
            let effect = background.act(&agent, act).await;
            effect
                .map(|effect| RemoteReply::Done(effect).into())
                .map_err(Obstacle::failed)
        })
    }

    fn use_real_input(&self, agent: Agent, act: RealAct, wait: Duration) -> Answering {
        let real_input = Arc::clone(&self.real_input);
        let permissions = Arc::clone(&self.permissions);
        let idle_time = self.config.idle_time();
        Box::pin(async move {
            let may_control = || {
                permissions
                    .permissions_of(agent.computer)
                    .contains(&Permission::Control)
            };
            let rules = Rules {
                idle_time: idle_time.map_err(Obstacle::failed)?,
                wait,
                is_still_allowed: &may_control,
            };
            match real_input.perform(act, rules).await {
                Ok(()) => Ok(RemoteReply::Done(Effect::NotConfirmed).into()),
                Err(Trouble::PersonActive) => Err(Obstacle::PersonActive),
                Err(Trouble::PersonTookOver) => Err(Obstacle::PersonTookOver),
                Err(trouble) => Err(Obstacle::failed(trouble)),
            }
        })
    }

    fn take_screenshot(&self, _: Agent, monitor: Option<u32>) -> Answering {
        Box::pin(async move {
            let taking = tokio::task::spawn_blocking(move || take_picture(monitor));
            let picture = taking.await.map_err(Obstacle::failed)?;
            picture.map(describe).map_err(Obstacle::failed)
        })
    }
}

pub fn show_name_here(name: &ComputerName) {
    let Ok(monitors) = monitors_on_the_desk() else {
        return;
    };
    let areas = monitors.iter().map(|each| {
        let monitor = each.monitor;
        (monitor.left, monitor.top, monitor.width, monitor.height)
    });
    show_name_on(&name.to_string(), areas.collect());
}

fn describe(picture: Picture) -> RemoteAnswer {
    RemoteAnswer {
        reply: RemoteReply::Screenshot(Screenshot {
            monitor: picture.monitor,
            monitors: picture.monitors,
        }),
        payload: picture.png,
    }
}

pub struct Overseen {
    pub computer: SignedInComputer,
    pub oversight: Arc<Oversight>,
}

impl ThisComputer for Overseen {
    fn permissions_of(&self, other: ComputerId) -> Permissions {
        self.computer.permissions_of(other)
    }

    fn presence(&self) -> Presence {
        self.computer.presence()
    }

    fn agree_with(&self, theirs: Shared) -> Shared {
        self.computer.agree_with(theirs)
    }

    fn pointer_is_on(&self) -> Option<ComputerId> {
        self.computer.pointer_is_on()
    }

    fn be_shared_by(&self, stream: ShareStream) -> BeingShared {
        self.computer.be_shared_by(stream)
    }

    fn show_name(&self) {
        self.computer.show_name();
    }

    fn stop_agents(&self, for_computer: &ComputerName) {
        self.oversight.stop_agents_for(for_computer);
    }

    fn share_clipboard(&self, with: ComputerId, request: ClipboardRequest) -> Answering {
        self.computer.share_clipboard(with, request)
    }

    fn take_screenshot(&self, agent: Agent, monitor: Option<u32>) -> Answering {
        let work = self.computer.take_screenshot(agent.clone(), monitor);
        self.oversight
            .oversee(agent, Action::screenshot(monitor), work)
    }

    fn look(&self, agent: Agent, look: Look) -> Answering {
        let action = Action::from(&look);
        let work = self.computer.look(agent.clone(), look);
        self.oversight.oversee(agent, action, work)
    }

    fn act(&self, agent: Agent, act: Act) -> Answering {
        let action = Action::from(&act);
        let work = self.computer.act(agent.clone(), act);
        self.oversight.oversee(agent, action, work)
    }

    fn use_real_input(&self, agent: Agent, act: RealAct, wait: Duration) -> Answering {
        let action = Action::from(&act);
        let presses_the_stop_hotkey =
            matches!(&act, RealAct::Press { keys } if self.oversight.is_stop_hotkey(keys));
        let work = if presses_the_stop_hotkey {
            Box::pin(ready(Err(Obstacle::failed(
                "only the person may press the stop hotkey",
            ))))
        } else {
            self.computer.use_real_input(agent.clone(), act, wait)
        };
        self.oversight.oversee(agent, action, work)
    }
}
