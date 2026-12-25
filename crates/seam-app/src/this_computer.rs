use seam_core::{ComputerId, PermissionStore, Permissions, Screenshot};
use seam_net::{Answering, RemoteAnswer, RemoteReply, RemoteRequest, ThisComputer};
use seam_screen::{Picture, take_picture};

pub struct SignedInComputer {
    pub permissions: PermissionStore,
}

impl ThisComputer for SignedInComputer {
    fn permissions_of(&self, other: ComputerId) -> Permissions {
        self.permissions.permissions_of(other)
    }

    fn answer(&self, request: RemoteRequest) -> Answering {
        Box::pin(async move {
            match request {
                RemoteRequest::Check { .. } => Ok(RemoteReply::Allowed.into()),
                RemoteRequest::Screenshot { monitor } => {
                    let taking = tokio::task::spawn_blocking(move || take_picture(monitor));
                    let picture = taking.await.map_err(|error| error.to_string())?;
                    picture.map(describe).map_err(|error| error.to_string())
                }
            }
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
