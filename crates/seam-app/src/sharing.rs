use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use seam_core::{ComputerId, Permission, PermissionStore};
use seam_input::PersonWatch;
use seam_net::{Network, ShareStream};
use seam_screen::PhysicalPixels;
use seam_share::{
    Capture, Effect, Hands, MainSide, OtherSide, ToMain, ToOther, pointer,
    program_that_shares_the_mouse,
};
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    task::JoinHandle,
    time::{interval, sleep},
};

use crate::choices::SharedChoices;

const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_secs(1);
const PAUSE_BETWEEN_TRIES: Duration = Duration::from_secs(2);
const TIME_BETWEEN_PERMISSION_CHECKS: Duration = Duration::from_secs(1);

type Senders = Arc<Mutex<HashMap<ComputerId, UnboundedSender<ToOther>>>>;

pub struct Sharing {
    own: ComputerId,
    network: Arc<Network>,
    choices: Arc<SharedChoices>,
    person: PersonWatch,
    active: Mutex<Option<Active>>,
    problem: Mutex<Option<String>>,
}

#[derive(Clone)]
struct Line {
    main: Arc<Mutex<MainSide>>,
    capture: Arc<Capture>,
    senders: Senders,
}

struct Active {
    line: Line,
    lines: HashMap<ComputerId, JoinHandle<()>>,
}

impl Line {
    fn main(&self) -> MutexGuard<'_, MainSide> {
        lock(&self.main)
    }

    fn act(&self, act: impl FnOnce(&mut MainSide) -> Vec<Effect>) {
        let effects = act(&mut self.main());
        self.capture.perform(effects);
    }
}

impl Sharing {
    pub fn new(
        own: ComputerId,
        network: Arc<Network>,
        choices: Arc<SharedChoices>,
        person: PersonWatch,
    ) -> Arc<Self> {
        Arc::new(Self {
            own,
            network,
            choices,
            person,
            active: Mutex::default(),
            problem: Mutex::default(),
        })
    }

    pub fn problem(&self) -> Option<String> {
        lock(&self.problem).clone()
    }

    pub fn pointer_is_on(&self) -> Option<ComputerId> {
        let active = lock(&self.active);
        active
            .as_ref()
            .map(|active| active.line.main().pointer_is_on())
    }

    pub async fn follow_choices(self: Arc<Self>) {
        let (mut changes, mut links) = (self.choices.current(), self.network.links_made());
        loop {
            changes.borrow_and_update();
            links.borrow_and_update();
            let started = self.start_or_stop();
            *lock(&self.problem) = started.err();
            tokio::select! {
                _ = changes.changed() => {}
                _ = links.changed() => {}
                () = sleep(PAUSE_BETWEEN_LOOKS) => {}
            }
        }
    }

    fn start_or_stop(self: &Arc<Self>) -> Result<(), String> {
        let shared = self.choices.current().borrow().clone();
        let should_share = shared.is_on && shared.layout.main == Some(self.own);
        let rival = should_share.then(program_that_shares_the_mouse).flatten();
        let mut active = lock(&self.active);
        if !should_share || rival.is_some() {
            if let Some(ended) = active.take() {
                ended.end();
            }
            return rival.map_or(Ok(()), |rival| {
                Err(format!(
                    "{rival} is running here and shares the mouse. End it first"
                ))
            });
        }
        if active.is_none() {
            *active = Some(self.start().map_err(|error| error.to_string())?);
        }
        if let Some(active) = active.as_mut() {
            active
                .line
                .act(|main| main.arrange(self.choices.shown().as_ref().clone()));
            active.lines.retain(|_, line| !line.is_finished());
            for computer in self.network.computers() {
                let is_wanted = shared.layout.computers.contains_key(&computer.id);
                if computer.connected && is_wanted && !active.lines.contains_key(&computer.id) {
                    let line = active.line.clone();
                    let task = talk_to(Arc::clone(&self.network), computer.id, line);
                    active.lines.insert(computer.id, tokio::spawn(task));
                }
            }
        }
        Ok(())
    }

    fn start(&self) -> std::io::Result<Active> {
        let main = Arc::new(Mutex::new(MainSide::new(self.own)));
        let senders = Senders::default();
        let (outgoing, person) = (Arc::clone(&senders), self.person.clone());
        let capture = Capture::start(
            Arc::clone(&main),
            move |to, message| {
                if let Some(sender) = lock(&outgoing).get(&to) {
                    let _ = sender.send(message);
                }
            },
            move |is_away| person.is_at_another_computer(is_away),
        )?;
        Ok(Active {
            line: Line {
                main,
                capture: Arc::new(capture),
                senders,
            },
            lines: HashMap::new(),
        })
    }
}

impl Active {
    fn end(self) {
        self.line.act(MainSide::everyone_is_gone);
        for line in self.lines.into_values() {
            line.abort();
        }
    }
}

async fn talk_to(network: Arc<Network>, computer: ComputerId, line: Line) {
    let Ok(mut stream) = network.share_with(computer).await else {
        return sleep(PAUSE_BETWEEN_TRIES).await;
    };
    let (sender, mut outgoing) = unbounded_channel();
    lock(&line.senders).insert(computer, sender);
    line.main().is_ready(computer);
    let _ended = stay_in_touch(&mut stream, &mut outgoing, computer, &line).await;
    lock(&line.senders).remove(&computer);
    line.act(|main| main.is_gone(computer));
}

async fn stay_in_touch(
    stream: &mut ShareStream,
    outgoing: &mut UnboundedReceiver<ToOther>,
    computer: ComputerId,
    line: &Line,
) -> std::io::Result<()> {
    let (send, receive) = stream.halves();
    let sending = async {
        while let Some(first) = outgoing.recv().await {
            let mut waiting = vec![first];
            while let Ok(next) = outgoing.try_recv() {
                waiting.push(next);
            }
            for message in moves_together(waiting) {
                send.send(&message).await?;
            }
        }
        Ok(())
    };
    let receiving = async {
        loop {
            let ToMain::Reached { to, at } = receive.receive().await?;
            line.act(|main| main.reached(computer, to, at));
        }
    };
    tokio::select! {
        ended = sending => ended,
        ended = receiving => ended,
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

pub async fn be_shared_by(
    from: ComputerId,
    own: ComputerId,
    mut stream: ShareStream,
    choices: Arc<SharedChoices>,
    permissions: Arc<PermissionStore>,
) {
    let mut other = OtherSide::new(own);
    let mut hands = Hands::default();
    let is_welcome = || {
        let is_main = choices.current().borrow().layout.main == Some(from);
        is_main
            && permissions
                .permissions_of(from)
                .contains(&Permission::Share)
    };
    let mut check = interval(TIME_BETWEEN_PERMISSION_CHECKS);
    let (send, receive) = stream.halves();
    loop {
        let message: ToOther = tokio::select! {
            message = receive.receive() => match message {
                Ok(message) => message,
                Err(_) => break,
            },
            _ = check.tick() => {
                if is_welcome() {
                    continue;
                }
                break;
            }
        };
        if matches!(message, ToOther::Enter { .. }) && !is_welcome() {
            break;
        }
        let told = {
            let _physical_pixels = PhysicalPixels::on_this_thread();
            let layout = choices.shown();
            hands.perform(other.receive(message, &layout, pointer()))
        };
        for message in told {
            if send.send(&message).await.is_err() {
                break;
            }
        }
    }
    hands.perform(other.let_go());
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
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
