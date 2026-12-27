use std::sync::Arc;

use seam_control::BackgroundControl;
use seam_core::{Act, Agent, ComputerId, Look, PermissionStore, Permissions, Presence, Screenshot};
use seam_input::PersonWatch;
use seam_net::{Answering, RemoteAnswer, RemoteReply, ThisComputer};
use seam_screen::{Picture, take_picture};

pub struct SignedInComputer {
    pub permissions: PermissionStore,
    pub background: Arc<BackgroundControl>,
    pub person: PersonWatch,
}

impl ThisComputer for SignedInComputer {
    fn permissions_of(&self, other: ComputerId) -> Permissions {
        self.permissions.permissions_of(other)
    }

    fn presence(&self) -> Presence {
        self.person.presence()
    }

    fn look(&self, agent: Agent, look: Look) -> Answering {
        let background = Arc::clone(&self.background);
        Box::pin(async move {
            let seen = background.look(&agent, look).await;
            seen.map(|seen| RemoteReply::Seen(seen).into())
                .map_err(|error| error.to_string())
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
                .map_err(|error| error.to_string())
        })
    }

    fn take_screenshot(&self, monitor: Option<u32>) -> Answering {
        Box::pin(async move {
            let taking = tokio::task::spawn_blocking(move || take_picture(monitor));
            let picture = taking.await.map_err(|error| error.to_string())?;
            picture.map(describe).map_err(|error| error.to_string())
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
