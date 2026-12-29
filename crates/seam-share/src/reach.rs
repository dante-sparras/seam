use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use seam_core::{ComputerId, CrossingSettings, KeyCombination, Layout, Modifier};
use seam_input::virtual_key_of;
use seam_keys::Sealed;
use seam_screen::{PhysicalPixels, is_ordinary_desktop_shown};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender},
    time::interval,
};

use crate::{
    capture::Capture,
    main_side::{Effect, Keys, MainSide},
    other_side::OtherSide,
    packets::{Packets, packed},
    windows_input::{Hands, pointer},
    wire::{Spot, ToMain, ToOther},
};

const TIME_BETWEEN_CHECKS: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Order {
    Arrange {
        own: ComputerId,
        layout: Layout,
        crossing: CrossingSettings,
    },
    Capture(bool),
    Ready(ComputerId),
    Gone(ComputerId),
    Reached {
        from: ComputerId,
        visit: u32,
        to: ComputerId,
        at: Spot,
    },
    Opened {
        line: u64,
    },
    Received {
        line: u64,
        bytes: Vec<u8>,
    },
    Closed {
        line: u64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum News {
    Send { to: ComputerId, message: ToOther },
    PointerIsOn(Option<ComputerId>),
    Reply { line: u64, bytes: Vec<u8> },
    Refused { line: u64 },
    CannotCapture(String),
    Locked(bool),
}

type MayShare = Box<dyn Fn(ComputerId) -> bool + Send>;

pub struct Reach {
    news: UnboundedSender<News>,
    may_share: MayShare,
    own: Option<ComputerId>,
    layout: Layout,
    crossing: CrossingSettings,
    capturing: Option<Capturing>,
    lines: HashMap<u64, Line>,
    shows_the_secure_desktop: bool,
}

struct Capturing {
    main: Arc<Mutex<MainSide>>,
    capture: Capture,
}

struct Line {
    sealed: Sealed,
    from: Option<ComputerId>,
    packets: Packets,
    other: OtherSide,
    hands: Hands,
}

impl Reach {
    pub fn new(
        news: UnboundedSender<News>,
        may_share: impl Fn(ComputerId) -> bool + Send + 'static,
    ) -> Self {
        Self {
            news,
            may_share: Box::new(may_share),
            own: None,
            layout: Layout::default(),
            crossing: CrossingSettings::default(),
            capturing: None,
            lines: HashMap::new(),
            shows_the_secure_desktop: false,
        }
    }

    pub async fn follow(mut self, mut orders: UnboundedReceiver<Order>) {
        let mut check = interval(TIME_BETWEEN_CHECKS);
        loop {
            tokio::select! {
                order = orders.recv() => match order {
                    Some(order) => self.obey(order),
                    None => return,
                },
                _ = check.tick() => self.check_permissions(),
            }
        }
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Arrange {
                own,
                layout,
                crossing,
            } => {
                self.own = Some(own);
                self.layout = layout.clone();
                self.crossing = crossing;
                for line in self.lines.values_mut() {
                    line.other.follow(&self.crossing);
                }
                self.act(|main| {
                    main.follow(&self.crossing, keys_of);
                    main.arrange(layout)
                });
                self.check_permissions();
            }
            Order::Capture(true) => self.start_capturing(),
            Order::Capture(false) => self.stop_capturing(),
            Order::Ready(computer) => self.act(|main| {
                main.is_ready(computer);
                Vec::new()
            }),
            Order::Gone(computer) => self.act(|main| main.is_gone(computer)),
            Order::Reached {
                from,
                visit,
                to,
                at,
            } => self.act(|main| main.reached(from, visit, to, at)),
            Order::Opened { line } => {
                let (Some(own), Ok(sealed)) = (self.own, Sealed::for_anyone()) else {
                    return self.refuse(line);
                };
                let mut other = OtherSide::new(own);
                other.follow(&self.crossing);
                let opened = Line {
                    sealed,
                    from: None,
                    packets: Packets::default(),
                    other,
                    hands: Hands::default(),
                };
                self.lines.insert(line, opened);
            }
            Order::Received { line, bytes } => {
                if self.receive(line, &bytes).is_err() {
                    self.refuse(line);
                }
            }
            Order::Closed { line } => self.close(line),
        }
    }

    fn start_capturing(&mut self) {
        let (Some(own), None) = (self.own, &self.capturing) else {
            return;
        };
        let main = Arc::new(Mutex::new(MainSide::new(own)));
        {
            let mut main = lock(&main);
            main.follow(&self.crossing, keys_of);
            main.arrange(self.layout.clone());
        }
        let locked = self.news.clone();
        let news = self.news.clone();
        let sent = self.news.clone();
        let watched = Arc::clone(&main);
        let capture = Capture::start(
            Arc::clone(&main),
            move |to, message| {
                let _ = sent.send(News::Send { to, message });
            },
            move |_| {
                let on = lock(&watched).pointer_is_on();
                let _ = news.send(News::PointerIsOn(Some(on)));
            },
            move |is_locked| {
                let _ = locked.send(News::Locked(is_locked));
            },
        );
        match capture {
            Ok(capture) => {
                self.capturing = Some(Capturing { main, capture });
                self.tell(News::PointerIsOn(Some(own)));
            }
            Err(error) => self.tell(News::CannotCapture(error.to_string())),
        }
    }

    fn stop_capturing(&mut self) {
        self.act(MainSide::everyone_is_gone);
        if self.capturing.take().is_some() {
            self.tell(News::PointerIsOn(None));
        }
    }

    fn act(&self, act: impl FnOnce(&mut MainSide) -> Vec<Effect>) {
        if let Some(capturing) = &self.capturing {
            let effects = act(&mut lock(&capturing.main));
            let has_moved_on = effects.iter().any(|effect| {
                matches!(
                    effect,
                    Effect::Send(_, ToOther::Enter { .. } | ToOther::Leave)
                )
            });
            capturing.capture.perform(effects);
            if has_moved_on {
                let on = lock(&capturing.main).pointer_is_on();
                self.tell(News::PointerIsOn(Some(on)));
            }
        }
    }

    fn receive(&mut self, id: u64, bytes: &[u8]) -> io::Result<()> {
        let refused = || io::Error::from(io::ErrorKind::PermissionDenied);
        let line = self.lines.get_mut(&id).ok_or_else(refused)?;
        let opened = line.sealed.open(bytes)?;
        if line.from.is_none()
            && let Some(from) = line.sealed.proven()
        {
            let is_welcome = self.layout.main == Some(from)
                && !self.shows_the_secure_desktop
                && (self.may_share)(from);
            if !is_welcome {
                return Err(refused());
            }
            line.from = Some(from);
        }
        for message in line.packets.take::<ToOther>(&opened)? {
            let told = {
                let _physical_pixels = PhysicalPixels::on_this_thread();
                let is_out_of_reach = self.shows_the_secure_desktop;
                let pointer = pointer().filter(|_| !is_out_of_reach).ok_or_else(refused)?;
                let acts = line.other.receive(message, &self.layout, pointer);
                line.hands.perform(acts)
            };
            for message in told {
                line.sealed.put_in(&packed::<ToMain>(&message)?)?;
            }
        }
        let bytes = line.sealed.to_send()?;
        if !bytes.is_empty() {
            self.tell(News::Reply { line: id, bytes });
        }
        Ok(())
    }

    fn check_permissions(&mut self) {
        self.shows_the_secure_desktop = !is_ordinary_desktop_shown();
        let unwelcome: Vec<_> = self
            .lines
            .iter()
            .filter(|(_, line)| {
                line.from.is_some_and(|from| {
                    self.shows_the_secure_desktop
                        || self.layout.main != Some(from)
                        || !(self.may_share)(from)
                })
            })
            .map(|(id, _)| *id)
            .collect();
        for line in unwelcome {
            self.refuse(line);
        }
    }

    fn refuse(&mut self, line: u64) {
        self.close(line);
        self.tell(News::Refused { line });
    }

    fn close(&mut self, line: u64) {
        if let Some(mut line) = self.lines.remove(&line) {
            line.hands.perform(line.other.let_go());
        }
    }

    fn tell(&self, news: News) {
        let _ = self.news.send(news);
    }
}

impl Drop for Reach {
    fn drop(&mut self) {
        self.stop_capturing();
        let lines: Vec<_> = self.lines.keys().copied().collect();
        for line in lines {
            self.close(line);
        }
    }
}

fn keys_of(keys: &KeyCombination) -> Option<Keys> {
    let has = |modifier| keys.modifiers.contains(&modifier);
    Some(Keys {
        key: virtual_key_of(keys).ok()?,
        ctrl: has(Modifier::Ctrl),
        alt: has(Modifier::Alt),
        shift: has(Modifier::Shift),
        win: has(Modifier::Win),
    })
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use seam_keys::Identity;
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;
    use crate::geometry::tests::{LAPTOP, desk, monitor};

    struct Caller {
        sealed: Sealed,
        id: ComputerId,
        _folder: tempfile::TempDir,
    }

    fn caller() -> Caller {
        let folder = tempfile::tempdir().unwrap();
        let identity = Identity::load_or_create(folder.path()).unwrap();
        Caller {
            sealed: Sealed::by(&identity).unwrap(),
            id: identity.id,
            _folder: folder,
        }
    }

    fn desk_of(main: ComputerId) -> Layout {
        let mut layout = desk();
        let one = vec![monitor(1, 0, (1920, 1080), (0, 500, 300))];
        layout.put_in(main, "main".parse().unwrap(), one);
        layout.choose_main(main).unwrap();
        layout
    }

    fn shake_hands(
        caller: &mut Caller,
        reach: &mut Reach,
        news: &mut UnboundedReceiver<News>,
    ) -> bool {
        reach.obey(Order::Opened { line: 1 });
        for _ in 0..4 {
            let bytes = caller.sealed.to_send().unwrap();
            if !bytes.is_empty() {
                reach.obey(Order::Received { line: 1, bytes });
            }
            while let Ok(news) = news.try_recv() {
                match news {
                    News::Reply { bytes, .. } => {
                        caller.sealed.open(&bytes).unwrap();
                    }
                    News::Refused { .. } => return false,
                    _ => {}
                }
            }
        }
        reach.lines[&1].from == Some(caller.id)
    }

    fn reach(may: bool, layout: Layout) -> (Reach, UnboundedReceiver<News>) {
        let (sender, news) = unbounded_channel();
        let mut reach = Reach::new(sender, move |_| may);
        reach.obey(Order::Arrange {
            own: LAPTOP,
            layout,
            crossing: CrossingSettings::default(),
        });
        (reach, news)
    }

    #[test]
    fn only_the_approved_main_computer_is_let_in() {
        let mut main = caller();
        let (mut open, mut news) = reach(true, desk_of(main.id));
        assert!(shake_hands(&mut main, &mut open, &mut news));

        let mut main = caller();
        let (mut unapproved, mut news) = reach(false, desk_of(main.id));
        assert!(!shake_hands(&mut main, &mut unapproved, &mut news));

        let mut stranger = caller();
        let (mut other_main, mut news) = reach(true, desk());
        assert!(!shake_hands(&mut stranger, &mut other_main, &mut news));
    }

    #[test]
    fn input_that_is_not_sealed_by_the_main_computer_ends_the_line() {
        let mut main = caller();
        let (mut open, mut news) = reach(true, desk_of(main.id));
        assert!(shake_hands(&mut main, &mut open, &mut news));

        let forged = packed(&ToOther::Leave).unwrap();
        open.obey(Order::Received {
            line: 1,
            bytes: forged,
        });

        assert!(open.lines.is_empty());
        assert!(matches!(news.try_recv(), Ok(News::Refused { line: 1 })));
    }

    #[test]
    fn a_new_main_computer_ends_the_line_of_the_old_one() {
        let mut main = caller();
        let (mut open, mut news) = reach(true, desk_of(main.id));
        assert!(shake_hands(&mut main, &mut open, &mut news));

        open.obey(Order::Arrange {
            own: LAPTOP,
            layout: desk(),
            crossing: CrossingSettings::default(),
        });

        assert!(open.lines.is_empty());
    }
}
