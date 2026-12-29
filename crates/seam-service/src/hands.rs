use std::time::Duration;

use seam_core::{Instance, Permission, PermissionStore};
use seam_ipc::{Account, HandsListener, hands_path, read_message, write_message};
use seam_share::{News, Order, Reach};
use tokio::{sync::mpsc::unbounded_channel, time::timeout};

const TIME_TO_BE_CALLED: Duration = Duration::from_secs(10);

pub async fn lend(instance: &Instance, session: u32, person: &Account) -> anyhow::Result<()> {
    let mut listener = HandsListener::bind(&hands_path(instance, session), person)?;
    while let Ok(called) = timeout(TIME_TO_BE_CALLED, listener.next()).await {
        let (mut from_app, mut to_app) = tokio::io::split(called?);
        let (orders, obeyed) = unbounded_channel::<Order>();
        let (told, mut news) = unbounded_channel::<News>();
        let permissions = PermissionStore::of(instance);
        let reach = Reach::new(told, move |computer| {
            permissions
                .permissions_of(computer)
                .contains(&Permission::Share)
        });
        let listening = async {
            while let Ok(order) = read_message::<Order>(&mut from_app).await {
                if orders.send(order).is_err() {
                    break;
                }
            }
        };
        let telling = async {
            while let Some(news) = news.recv().await {
                if write_message(&mut to_app, &news).await.is_err() {
                    break;
                }
            }
        };
        tokio::select! {
            () = listening => {}
            () = telling => {}
            () = reach.follow(obeyed) => {}
        }
    }
    Ok(())
}
