use std::time::Duration;

use seam_core::Instance;
use seam_ipc::{Account, HandsListener, hands_path, read_message, write_message};
use seam_share::{News, Order, Reach, Rules};
use tokio::{
    sync::{mpsc::unbounded_channel, oneshot},
    time::timeout,
};

use crate::lend::wait_for_the_end;

const TIME_TO_BE_CALLED: Duration = Duration::from_secs(10);

pub async fn lend_until(
    ending: isize,
    instance: &Instance,
    session: u32,
    person: &Account,
) -> anyhow::Result<()> {
    let (tell, told) = oneshot::channel();
    std::thread::spawn(move || {
        wait_for_the_end(ending);
        let _ = tell.send(());
    });
    tokio::select! {
        lent = lend(instance, session, person) => lent,
        _ = told => Ok(()),
    }
}

async fn lend(instance: &Instance, session: u32, person: &Account) -> anyhow::Result<()> {
    let mut listener = HandsListener::bind(&hands_path(instance, session), person)?;
    while let Ok(called) = timeout(TIME_TO_BE_CALLED, listener.next()).await {
        let (mut from_app, mut to_app) = tokio::io::split(called?);
        let (orders, obeyed) = unbounded_channel::<Order>();
        let (told, mut news) = unbounded_channel::<News>();
        let _ = told.send(News::Hello);
        let reach = Reach::new(told, Rules::for_the_service(instance));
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
