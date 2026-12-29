use std::{
    collections::HashMap,
    io,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use seam_clipboard::WindowsClipboard;
use seam_core::{ComputerId, CrossingSettings, Instance, Layout, Obstacle, PermissionStore};
use seam_input::PersonWatch;
use seam_ipc::{
    Endpoint, ServiceReply, ServiceRequest, ask, borrow_hands, current_session, read_message,
    write_message,
};
use seam_net::{
    ClipboardRequest, Identity, Network, RemoteAnswer, RemoteRequest, Sealed, ShareStream,
};
use seam_share::{
    News, Order, Packets, Reach, Rules, ToMain, ToOther, packed, program_that_shares_the_mouse,
};
use tokio::{
    sync::{
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
        watch,
    },
    task::{JoinHandle, spawn_blocking},
    time::{sleep, timeout},
};

use crate::{
    choices::SharedChoices,
    clipboard::{Copied, Shelf, packed as packed_clipboard, unpacked},
    oversight::Oversight,
};

const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_secs(1);
const PAUSE_BETWEEN_TRIES: Duration = Duration::from_secs(2);
const PAUSE_BETWEEN_LOOKS_FOR_RIVALS: Duration = Duration::from_secs(3);
const PAUSE_BEFORE_ASKING_THE_SERVICE_AGAIN: Duration = Duration::from_secs(10);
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
    pointer: watch::Sender<Option<ComputerId>>,
    shelf: Arc<Shelf<WindowsClipboard>>,
    shared_the_clipboard: AtomicBool,
    oversight: Arc<Oversight>,
}

#[derive(Default)]
struct State {
    session: u64,
    reach: Option<UnboundedSender<Order>>,
    ask_the_service_again_at: Option<Instant>,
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
        self.is_locked = false;
        if self.is_capturing {
            self.is_capturing = false;
            self.order(Order::Capture(false));
        }
        let all: Vec<_> = self.talks.keys().copied().collect();
        self.end_talks(&all);
    }

    fn end_talks(&mut self, with: &[ComputerId]) {
        for computer in with {
            self.talks.remove(computer);
            self.others.remove(computer);
            self.order(Order::Gone(*computer));
        }
    }

    fn start_over(&mut self) {
        *self = Self {
            session: self.session + 1,
            rival: self.rival,
            ..Self::default()
        };
    }
}

impl Sharing {
    pub fn new(
        instance: Instance,
        identity: Identity,
        network: Arc<Network>,
        choices: Arc<SharedChoices>,
        person: PersonWatch,
        oversight: Arc<Oversight>,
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
            pointer: watch::Sender::default(),
            shelf: Arc::new(Shelf::over(WindowsClipboard)),
            shared_the_clipboard: AtomicBool::default(),
            oversight,
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tell_where_the_pointer_is(&self, on: Option<ComputerId>) {
        let is_away = on.is_some_and(|on| on != self.own);
        self.person.is_at_another_computer(is_away);
        self.pointer.send_replace(on);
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
            let shares = self.shares_the_clipboard();
            if shares && !self.shared_the_clipboard.swap(shares, Ordering::Relaxed) {
                self.shelf.leave_what_is_there();
            }
            self.shared_the_clipboard.store(shares, Ordering::Relaxed);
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
        if state.reach.is_some() {
            state.start_over();
            self.tell_where_the_pointer_is(None);
        }
        state.problem = None;
    }

    fn may_use_the_service(&self) -> bool {
        let is_main = self.choices.current().borrow().layout.main == Some(self.own);
        !is_main || PermissionStore::of(&self.instance).may_capture()
    }

    async fn reach_out(self: &Arc<Self>) {
        let may_use_the_service = self.may_use_the_service();
        let has_reach = {
            let state = self.state();
            let is_away = state.pointer_is_on.is_some_and(|on| on != self.own);
            let is_too_early = state
                .ask_the_service_again_at
                .is_some_and(|again| Instant::now() < again);
            let is_as_wanted = state.is_lent_by_the_service == may_use_the_service;
            let must_wait = !state.is_lent_by_the_service && (is_too_early || is_away);
            if state.reach.is_some() && (is_as_wanted || must_wait) {
                return;
            }
            state.reach.is_some()
        };
        let lent = if may_use_the_service {
            self.borrow_from_the_service().await
        } else {
            None
        };
        let again = Instant::now() + PAUSE_BEFORE_ASKING_THE_SERVICE_AGAIN;
        if has_reach && may_use_the_service && lent.is_none() {
            self.state().ask_the_service_again_at = Some(again);
            return;
        }
        let (orders, obeyed) = unbounded_channel();
        let (told, news) = unbounded_channel();
        let session = {
            let mut state = self.state();
            state.start_over();
            state.reach = Some(orders);
            state.is_lent_by_the_service = lent.is_some();
            state.ask_the_service_again_at = Some(again);
            state.session
        };
        self.tell_where_the_pointer_is(None);
        match lent {
            Some(pipe) => {
                tokio::spawn(pass_on(pipe, obeyed, told));
            }
            None => {
                let reach = Reach::new(told, Rules::for_the_app(&self.instance));
                tokio::spawn(reach.follow(obeyed));
            }
        }
        tokio::spawn(Arc::clone(self).hear(session, news));
    }

    async fn borrow_from_the_service(
        &self,
    ) -> Option<tokio::net::windows::named_pipe::NamedPipeClient> {
        let session = current_session().ok()?;
        let service = Endpoint::service(&self.instance);
        let answer = ask(&service, &ServiceRequest::LendHands { session })
            .await
            .ok()?;
        let ServiceReply::Hands(Ok(path)) = answer.reply else {
            return None;
        };
        if !answer.from.is_system() {
            return None;
        }
        let waiting = async {
            loop {
                match borrow_hands(&path) {
                    Ok(mut pipe) => {
                        let greeting = read_message::<News>(&mut pipe).await;
                        return matches!(greeting, Ok(News::Hello)).then_some(pipe);
                    }
                    Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return None,
                    Err(_) => sleep(Duration::from_millis(50)).await,
                }
            }
        };
        timeout(TIME_FOR_THE_HELPER_TO_START, waiting).await.ok()?
    }

    async fn hear(self: Arc<Self>, session: u64, mut news: UnboundedReceiver<News>) {
        while let Some(news) = news.recv().await {
            let mut state = self.state();
            if state.session != session {
                return;
            }
            match news {
                News::Hello => {}
                News::Send { to, message } => {
                    let other = state.others.get(&to);
                    let is_sent = other.is_some_and(|other| other.send(message).is_ok());
                    if !is_sent {
                        state.order(Order::Gone(to));
                    }
                }
                News::PointerIsOn(on) => {
                    state.pointer_is_on = on;
                    self.tell_where_the_pointer_is(on);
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
        if state.session == session {
            state.start_over();
            self.tell_where_the_pointer_is(None);
        }
    }

    fn start_or_stop_capturing(self: &Arc<Self>) {
        let layout = self.choices.shown();
        let is_main = layout.main == Some(self.own);
        let mut state = self.state();
        let rival = state.rival.filter(|_| is_main);
        let mut crossing = self.choices.current().borrow().crossing.clone();
        crossing
            .hotkeys
            .retain(|hotkey| !self.oversight.is_stop_hotkey(&hotkey.keys));
        let is_stop_hotkey = |keys: &_| self.oversight.is_stop_hotkey(keys);
        crossing.lock_key = crossing.lock_key.filter(|keys| !is_stop_hotkey(keys));
        let wanted = (Arc::clone(&layout), crossing);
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
        let ended: Vec<_> = state
            .talks
            .iter()
            .filter(|(computer, talk)| {
                let has_a_newer_link = self.network.link_to(**computer) != talk.link;
                let is_there = pointer_is_on == Some(**computer);
                talk.task.is_finished() || (has_a_newer_link && !is_there)
            })
            .map(|(computer, _)| *computer)
            .collect();
        state.end_talks(&ended);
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

    pub async fn carry_the_clipboard(self: Arc<Self>) {
        let mut pointer = self.pointer.subscribe();
        let mut was_on = self.own;
        while pointer.changed().await.is_ok() {
            let is_on = pointer.borrow_and_update().unwrap_or(self.own);
            if is_on == was_on || !self.shares_the_clipboard() {
                was_on = is_on;
                continue;
            }
            self.bring_the_clipboard_from(was_on).await;
            was_on = is_on;
            if is_on != self.own
                && let Some(number) = self.shelf.offer_to(is_on)
            {
                let sharing = Arc::clone(&self);
                tokio::spawn(async move {
                    let offer = RemoteRequest::Clipboard(ClipboardRequest::Offered { number });
                    if sharing.network.ask(is_on, &offer).await.is_ok() {
                        sharing.shelf.is_put_on(is_on, number);
                    }
                });
            }
        }
    }

    async fn bring_the_clipboard_from(&self, was_on: ComputerId) {
        let shelf = Arc::clone(&self.shelf);
        if was_on == self.own {
            let _ = spawn_blocking(move || {
                if let Ok(copied) = shelf.copied_here() {
                    shelf.keep(copied, was_on);
                    shelf.has_arrived();
                }
            })
            .await;
            return;
        }
        let before = shelf.sequence();
        let request = RemoteRequest::Clipboard(ClipboardRequest::Copied);
        let Ok(answer) = self.network.ask(was_on, &request).await else {
            return;
        };
        let Some(contents) = unpacked(answer) else {
            return;
        };
        let has_arrived = spawn_blocking(move || {
            if shelf.is_latest(&contents) {
                return true;
            }
            let is_here = shelf.put_here(&contents, before).unwrap_or(false);
            if is_here {
                shelf.keep(Copied::New(contents), was_on);
            }
            is_here
        })
        .await;
        if has_arrived.unwrap_or(false) {
            let arrived = RemoteRequest::Clipboard(ClipboardRequest::Arrived);
            let _ = self.network.ask(was_on, &arrived).await;
        }
    }

    fn shares_the_clipboard(&self) -> bool {
        let choices = self.choices.current();
        let choices = choices.borrow();
        choices.is_on && choices.crossing.shares_clipboard
    }

    pub async fn share_clipboard(
        &self,
        with: ComputerId,
        request: ClipboardRequest,
    ) -> Result<RemoteAnswer, Obstacle> {
        let is_from_the_main_computer = self.choices.shown().main == Some(with);
        let is_ours_to_give = matches!(request, ClipboardRequest::Take { .. });
        if !self.shares_the_clipboard() || !(is_from_the_main_computer || is_ours_to_give) {
            return Err(Obstacle::failed("the clipboard is not shared"));
        }
        let shelf = Arc::clone(&self.shelf);
        match request {
            ClipboardRequest::Take { number } => {
                let contents = shelf.taken_by(with, number);
                Ok(packed_clipboard(contents.as_deref()))
            }
            ClipboardRequest::Arrived => {
                shelf.has_arrived();
                Ok(packed_clipboard(None))
            }
            ClipboardRequest::Copied => {
                let copied = spawn_blocking(move || shelf.copied_here()).await;
                match copied
                    .map_err(Obstacle::failed)?
                    .map_err(Obstacle::failed)?
                {
                    Copied::New(contents) => Ok(packed_clipboard(Some(&contents))),
                    Copied::NothingNew | Copied::NothingToShare => Ok(packed_clipboard(None)),
                }
            }
            ClipboardRequest::Offered { number } => {
                let before = shelf.sequence();
                let take = RemoteRequest::Clipboard(ClipboardRequest::Take { number });
                let taken = unpacked(self.network.ask(with, &take).await?);
                let contents = taken.ok_or(Obstacle::NoAnswer)?;
                let put = spawn_blocking(move || shelf.put_here(&contents, before)).await;
                let _is_there = put.map_err(Obstacle::failed)?.map_err(Obstacle::failed)?;
                Ok(packed_clipboard(None))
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
