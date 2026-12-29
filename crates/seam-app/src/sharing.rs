use std::{
    collections::HashMap,
    io,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use seam_core::{ComputerId, CrossingSettings, Instance, Layout, Permission, PermissionStore};
use seam_input::PersonWatch;
use seam_ipc::{
    Endpoint, ServiceReply, ServiceRequest, ask, borrow_hands, read_message, write_message,
};
use seam_net::{Identity, Network, Sealed, ShareStream};
use seam_share::{
    News, Order, Packets, Reach, ToMain, ToOther, packed, program_that_shares_the_mouse,
};
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    task::{JoinHandle, spawn_blocking},
    time::{sleep, timeout},
};

use crate::choices::SharedChoices;

const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_secs(1);
const PAUSE_BETWEEN_TRIES: Duration = Duration::from_secs(2);
const PAUSE_BETWEEN_LOOKS_FOR_RIVALS: Duration = Duration::from_secs(3);
const TIME_TO_PROVE: Duration = Duration::from_secs(5);
const TIME_FOR_THE_HELPER_TO_START: Duration = Duration::from_secs(3);

pub struct Sharing {
    own: ComputerId,
    instance: Instance,
    identity: Identity,
    network: Arc<Network>,
    choices: Arc<SharedChoices>,
    person: PersonWatch,
    next_line: AtomicU64,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    reach: Option<UnboundedSender<Order>>,
    arranged: Option<(Arc<Layout>, CrossingSettings)>,
    is_locked: bool,
    is_capturing: bool,
    is_lent_by_the_service: bool,
    pointer_is_on: Option<ComputerId>,
    problem: Option<String>,
    talks: HashMap<ComputerId, Talk>,
    rival: Option<&'static str>,
    others: HashMap<ComputerId, UnboundedSender<ToOther>>,
    lines: HashMap<u64, UnboundedSender<Vec<u8>>>,
}

struct Talk {
    link: Option<usize>,
    task: JoinHandle<()>,
}

impl Drop for Talk {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl State {
    fn order(&self, order: Order) {
        if let Some(reach) = &self.reach {
            let _ = reach.send(order);
        }
    }

    fn stop_capturing(&mut self) {
        if self.is_capturing {
            self.is_capturing = false;
            self.order(Order::Capture(false));
        }
        self.talks.clear();
        self.others.clear();
    }
}

impl Sharing {
    pub fn new(
        instance: Instance,
        identity: Identity,
        network: Arc<Network>,
        choices: Arc<SharedChoices>,
        person: PersonWatch,
    ) -> Arc<Self> {
        Arc::new(Self {
            own: identity.id,
            instance,
            identity,
            network,
            choices,
            person,
            next_line: AtomicU64::new(1),
            state: Mutex::default(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn problem(&self) -> Option<String> {
        self.state().problem.clone()
    }

    pub fn reaches_administrator_programs(&self) -> bool {
        let state = self.state();
        state.reach.is_some() && state.is_lent_by_the_service
    }

    pub fn is_locked(&self) -> bool {
        self.state().is_locked
    }

    pub fn pointer_is_on(&self) -> Option<ComputerId> {
        self.state().pointer_is_on
    }

    pub async fn look_for_rivals(self: Arc<Self>) {
        loop {
            let is_on = self.choices.current().borrow().is_on;
            let rival = if is_on {
                spawn_blocking(program_that_shares_the_mouse)
                    .await
                    .ok()
                    .flatten()
            } else {
                None
            };
            self.state().rival = rival;
            sleep(PAUSE_BETWEEN_LOOKS_FOR_RIVALS).await;
        }
    }

    pub async fn follow_choices(self: Arc<Self>) {
        let (mut changes, mut links) = (self.choices.current(), self.network.links_made());
        loop {
            let is_on = changes.borrow_and_update().is_on;
            links.borrow_and_update();
            if is_on {
                self.reach_out().await;
                self.start_or_stop_capturing();
            } else {
                self.let_go();
            }
            tokio::select! {
                _ = changes.changed() => {}
                _ = links.changed() => {}
                () = sleep(PAUSE_BETWEEN_LOOKS) => {}
            }
        }
    }

    fn let_go(&self) {
        let mut state = self.state();
        state.stop_capturing();
        state.reach = None;
        state.arranged = None;
        state.lines.clear();
        state.problem = None;
    }

    async fn reach_out(self: &Arc<Self>) {
        if self.state().reach.is_some() {
            return;
        }
        let (orders, obeyed) = unbounded_channel();
        let (told, news) = unbounded_channel();
        let lent = self.borrow_from_the_service().await;
        let is_lent = lent.is_some();
        match lent {
            Some(pipe) => {
                tokio::spawn(pass_on(pipe, obeyed, told));
            }
            None => {
                let permissions = PermissionStore::of(&self.instance);
                let reach = Reach::new(told, move |computer| {
                    permissions
                        .permissions_of(computer)
                        .contains(&Permission::Share)
                });
                tokio::spawn(reach.follow(obeyed));
            }
        }
        {
            let mut state = self.state();
            state.reach = Some(orders);
            state.is_lent_by_the_service = is_lent;
        }
        tokio::spawn(Arc::clone(self).hear(news));
    }

    async fn borrow_from_the_service(
        &self,
    ) -> Option<tokio::net::windows::named_pipe::NamedPipeClient> {
        let service = Endpoint::service(&self.instance);
        let answer = ask(&service, &ServiceRequest::LendHands).await.ok()?;
        let ServiceReply::Hands(Ok(path)) = answer.reply else {
            return None;
        };
        if !answer.from.is_system() {
            return None;
        }
        let waiting = async {
            loop {
                match borrow_hands(&path) {
                    Ok(pipe) => return Some(pipe),
                    Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return None,
                    Err(_) => sleep(Duration::from_millis(50)).await,
                }
            }
        };
        timeout(TIME_FOR_THE_HELPER_TO_START, waiting).await.ok()?
    }

    async fn hear(self: Arc<Self>, mut news: UnboundedReceiver<News>) {
        while let Some(news) = news.recv().await {
            let mut state = self.state();
            match news {
                News::Send { to, message } => {
                    if let Some(other) = state.others.get(&to) {
                        let _ = other.send(message);
                    }
                }
                News::PointerIsOn(on) => {
                    state.pointer_is_on = on;
                    let is_away = on.is_some_and(|on| on != self.own);
                    self.person.is_at_another_computer(is_away);
                }
                News::Locked(is_locked) => state.is_locked = is_locked,
                News::Reply { line, bytes } => {
                    if let Some(line) = state.lines.get(&line) {
                        let _ = line.send(bytes);
                    }
                }
                News::Refused { line } => {
                    state.lines.remove(&line);
                }
                News::CannotCapture(problem) => {
                    state.is_capturing = false;
                    state.problem = Some(problem);
                }
            }
        }
        let mut state = self.state();
        state.reach = None;
        state.arranged = None;
        state.pointer_is_on = None;
        state.lines.clear();
        state.stop_capturing();
        self.person.is_at_another_computer(false);
    }

    fn start_or_stop_capturing(self: &Arc<Self>) {
        let layout = self.choices.shown();
        let is_main = layout.main == Some(self.own);
        let mut state = self.state();
        let rival = state.rival.filter(|_| is_main);
        let wanted = (
            Arc::clone(&layout),
            self.choices.current().borrow().crossing.clone(),
        );
        if state.arranged.as_ref() != Some(&wanted) {
            state.order(Order::Arrange {
                own: self.own,
                layout: layout.as_ref().clone(),
                crossing: wanted.1.clone(),
            });
            state.arranged = Some(wanted);
        }
        state.problem = rival
            .map(|rival| format!("{rival} is running here and shares the mouse. End it first"));
        if !is_main || rival.is_some() {
            return state.stop_capturing();
        }
        if !state.is_capturing {
            state.is_capturing = true;
            state.order(Order::Capture(true));
        }
        let pointer_is_on = state.pointer_is_on;
        state.talks.retain(|computer, talk| {
            let has_a_newer_link = self.network.link_to(*computer) != talk.link;
            let is_there = pointer_is_on == Some(*computer);
            !talk.task.is_finished() && (is_there || !has_a_newer_link)
        });
        for computer in self.network.computers() {
            let is_wanted = computer.connected && layout.computers.contains_key(&computer.id);
            if is_wanted && !state.talks.contains_key(&computer.id) {
                let talk = Talk {
                    link: self.network.link_to(computer.id),
                    task: tokio::spawn(Arc::clone(self).talk_to(computer.id)),
                };
                state.talks.insert(computer.id, talk);
            }
        }
    }

    async fn talk_to(self: Arc<Self>, computer: ComputerId) {
        let _ended = self.stay_in_touch_with(computer).await;
        {
            let mut state = self.state();
            state.others.remove(&computer);
            state.order(Order::Gone(computer));
        }
        sleep(PAUSE_BETWEEN_TRIES).await;
    }

    async fn stay_in_touch_with(&self, computer: ComputerId) -> io::Result<()> {
        let mut stream = self
            .network
            .share_with(computer)
            .await
            .map_err(|_| io::ErrorKind::PermissionDenied)?;
        let mut sealed = Sealed::by(&self.identity)?;
        let (send, receive) = stream.halves();
        let proving = async {
            while sealed.proven().is_none() {
                send.send(&sealed.to_send()?).await?;
                sealed.open(&receive.receive().await?)?;
            }
            send.send(&sealed.to_send()?).await
        };
        timeout(TIME_TO_PROVE, proving).await??;

        let (sender, mut outgoing) = unbounded_channel();
        {
            let mut state = self.state();
            state.others.insert(computer, sender);
            state.order(Order::Ready(computer));
        }
        let mut packets = Packets::default();
        let (arrived, mut incoming) = unbounded_channel();
        let reading = async {
            while let Ok(bytes) = receive.receive().await {
                if arrived.send(bytes).is_err() {
                    break;
                }
            }
        };
        tokio::pin!(reading);
        loop {
            tokio::select! {
                () = &mut reading => return Ok(()),
                first = outgoing.recv() => {
                    let Some(first) = first else {
                        return Ok(());
                    };
                    let mut waiting = vec![first];
                    while let Ok(next) = outgoing.try_recv() {
                        waiting.push(next);
                    }
                    for message in moves_together(waiting) {
                        sealed.put_in(&packed(&message)?)?;
                    }
                    send.send(&sealed.to_send()?).await?;
                }
                Some(bytes) = incoming.recv() => {
                    let opened = sealed.open(&bytes)?;
                    for message in packets.take::<ToMain>(&opened)? {
                        let ToMain::Reached { visit, to, at } = message;
                        self.state().order(Order::Reached {
                            from: computer,
                            visit,
                            to,
                            at,
                        });
                    }
                }
            }
        }
    }

    pub async fn be_shared_by(self: Arc<Self>, mut stream: ShareStream) {
        let line = self.next_line.fetch_add(1, Ordering::Relaxed);
        let (sender, mut replies) = unbounded_channel();
        {
            let mut state = self.state();
            if state.reach.is_none() {
                return;
            }
            state.lines.insert(line, sender);
            state.order(Order::Opened { line });
        }
        let (send, receive) = stream.halves();
        let (receiving, replying) = (
            async {
                while let Ok(bytes) = receive.receive().await {
                    self.state().order(Order::Received { line, bytes });
                }
            },
            async {
                while let Some(bytes) = replies.recv().await {
                    if send.send(&bytes).await.is_err() {
                        break;
                    }
                }
            },
        );
        tokio::select! {
            () = receiving => {}
            () = replying => {}
        }
        let mut state = self.state();
        state.lines.remove(&line);
        state.order(Order::Closed { line });
    }
}

async fn pass_on(
    pipe: tokio::net::windows::named_pipe::NamedPipeClient,
    mut orders: UnboundedReceiver<Order>,
    news: UnboundedSender<News>,
) {
    let (mut from_helper, mut to_helper) = tokio::io::split(pipe);
    let ordering = async {
        while let Some(order) = orders.recv().await {
            if write_message(&mut to_helper, &order).await.is_err() {
                break;
            }
        }
    };
    let hearing = async {
        while let Ok(heard) = read_message::<News>(&mut from_helper).await {
            if news.send(heard).is_err() {
                break;
            }
        }
    };
    tokio::select! {
        () = ordering => {}
        () = hearing => {}
    }
}

fn moves_together(messages: Vec<ToOther>) -> Vec<ToOther> {
    let mut together: Vec<ToOther> = Vec::new();
    for message in messages {
        match (together.last_mut(), &message) {
            (Some(ToOther::Move { right, down }), ToOther::Move { right: r, down: d }) => {
                *right = right.saturating_add(*r);
                *down = down.saturating_add(*d);
            }
            _ => together.push(message),
        }
    }
    together
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_moves_become_one_but_never_pass_a_click() {
        let step = |right| ToOther::Move { right, down: 1 };
        let click = ToOther::Wheel { up: 1, right: 0 };

        assert_eq!(
            moves_together(vec![step(1), step(2), click.clone(), step(3), step(4)]),
            [
                ToOther::Move { right: 3, down: 2 },
                click,
                ToOther::Move { right: 7, down: 2 }
            ]
        );
    }
}
