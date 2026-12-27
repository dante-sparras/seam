use std::{sync::Arc, time::Duration};

use seam_control::BackgroundControl;
use seam_core::{
    Act, Agent, ComputerId, Effect, Look, Obstacle, Permission, PermissionStore, Permissions,
    Presence, RealAct, Screenshot, USUAL_IDLE_TIME,
};
use seam_input::{PersonWatch, RealInput, Rules, Trouble, WindowsHands};
use seam_net::{Answering, RemoteAnswer, RemoteReply, ThisComputer};
use seam_screen::{Picture, take_picture};

use crate::config::ConfigFile;

pub struct SignedInComputer {
    pub permissions: Arc<PermissionStore>,
    pub background: Arc<BackgroundControl>,
    pub person: PersonWatch,
    pub config: ConfigFile,
    pub real_input: Arc<RealInput<WindowsHands, PersonWatch>>,
}

impl ThisComputer for SignedInComputer {
    fn permissions_of(&self, other: ComputerId) -> Permissions {
        self.permissions.permissions_of(other)
    }

    fn presence(&self) -> Presence {
        let idle_time = self.config.idle_time().unwrap_or(USUAL_IDLE_TIME);
        self.person.presence(idle_time)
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

    fn take_screenshot(&self, monitor: Option<u32>) -> Answering {
        Box::pin(async move {
            let taking = tokio::task::spawn_blocking(move || take_picture(monitor));
            let picture = taking.await.map_err(Obstacle::failed)?;
            picture.map(describe).map_err(Obstacle::failed)
        })
    }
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
