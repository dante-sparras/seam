#![windows_subsystem = "windows"]

mod agents;
mod cards;
mod computers;
mod layout;
mod settings;
mod talk;
mod win32;

use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};

use cards::text;
use clap::Parser;
use layout::Drag;
use seam_core::{ComputerId, Instance, Layout, Permission};
use seam_ipc::{AppRequest, ConfigChange, CrossingChange, LayoutChange, Pairing};
use talk::{Heard, Line, Wanted};
use windows_reactor::*;

const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(700);
const WIDTH: f64 = 1120.0;
const HEIGHT: f64 = 780.0;

#[derive(Parser)]
#[command(version, about = "The window of Seam")]
struct Arguments {
    #[arg(long, env = "SEAM_INSTANCE", default_value = "default")]
    instance: Instance,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Layout,
    Computers,
    Agents,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    PairWith,
    LockKey,
    HotkeyKeys,
    StopHotkey,
}

#[derive(Clone)]
pub enum Message {
    Shown,
    Look,
    Heard(Box<Result<Heard, String>>, u64),
    Done(Result<(), String>),
    LayoutDone(Result<(), String>, Option<Box<Undo>>),
    Dismiss,
    Tab(Tab),
    Size(WindowSize),
    Scheme(ColorScheme),
    Press(ComputerId, PointerEventInfo),
    Move(PointerEventInfo),
    Release,
    Nudge(ComputerId, i32, i32),
    Select(ComputerId),
    ShowName(ComputerId),
    Undo,
    Change(LayoutChange),
    Share(bool),
    Crossing(CrossingChange),
    Tell(AppRequest),
    Run(Vec<String>),
    Permit(ComputerId, Permission, bool),
    Capture(bool),
    Typed(Field, String),
    Destination(Option<usize>),
    AskToRemove(Option<ComputerId>),
}

type Job = Box<dyn FnOnce(&Line) -> Message + Send>;

#[derive(Clone)]
pub struct Undo {
    before: Layout,
    also_the_main_computer: bool,
}

impl Undo {
    fn of(before: &Layout, after: &Layout) -> Self {
        let mut changed = before.clone();
        changed
            .computers
            .retain(|computer, placed| after.computers.get(computer) != Some(placed));
        Self {
            before: changed,
            also_the_main_computer: before.main != after.main,
        }
    }
}

pub struct Page {
    line: Line,
    pub heard: Option<Heard>,
    pub trouble: Option<String>,
    is_reachable: bool,
    changes: u64,
    pub busy: usize,
    timer: Option<ComponentTimer>,
    undo: Vec<Undo>,
    waiting: VecDeque<Job>,
    pub drag: Option<Drag>,
    pub selected: Option<ComputerId>,
    pub tab: Tab,
    pub size: WindowSize,
    pub is_dark: bool,
    pub drafts: BTreeMap<Field, String>,
    pub destination: Option<usize>,
    pub asks_to_remove: Option<ComputerId>,
    pub is_pairing: bool,
}

pub fn title_of(instance: &Instance) -> String {
    if instance.is_default() {
        "Seam".to_owned()
    } else {
        format!("Seam ({instance})")
    }
}

impl Page {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn draft(&self, field: Field, otherwise: &str) -> String {
        let draft = self.drafts.get(&field).cloned();
        draft.unwrap_or_else(|| otherwise.to_owned())
    }

    fn look(&self, context: &ComponentContext<Self>) {
        let (line, changes) = (self.line.clone(), self.changes);
        let wanted = Wanted {
            log: self.tab == Tab::Agents,
            pairing: self.is_pairing,
        };
        context.spawn_background(move |_| Message::Heard(Box::new(line.listen(wanted)), changes));
    }

    fn act(
        &mut self,
        context: &ComponentContext<Self>,
        act: impl FnOnce(&Line) -> Result<(), String> + Send + 'static,
    ) {
        self.start(context, Box::new(move |line| Message::Done(act(line))));
    }

    fn start(&mut self, context: &ComponentContext<Self>, job: Job) {
        self.changes += 1;
        self.busy += 1;
        self.waiting.push_back(job);
        if self.busy == 1 {
            self.start_the_next(context);
        }
    }

    fn start_the_next(&mut self, context: &ComponentContext<Self>) {
        if let Some(job) = self.waiting.pop_front() {
            let line = self.line.clone();
            context.spawn_background(move |_| job(&line));
        }
    }

    fn change_layout(&mut self, change: LayoutChange, context: &ComponentContext<Self>) {
        let Some(heard) = &mut self.heard else {
            return;
        };
        let before = heard.layout.clone();
        let changed = match &change {
            LayoutChange::ChooseMain { computer } => heard.layout.choose_main(*computer),
            LayoutChange::LeaveOut {
                computer,
                is_left_out,
            } => heard.layout.leave_out(*computer, *is_left_out),
            LayoutChange::MoveTo {
                computer,
                left,
                top,
            } => heard.layout.move_to(*computer, *left, *top),
            LayoutChange::PutBack {
                before,
                also_the_main_computer,
            } => {
                heard.layout.put_back(before, *also_the_main_computer);
                Ok(())
            }
            _ => Ok(()),
        };
        heard.layout = heard.layout.settled();
        if changed.is_err() || heard.layout == before {
            return;
        }
        let is_an_undo = matches!(change, LayoutChange::PutBack { .. });
        let undo = (!is_an_undo).then(|| Undo::of(&before, &heard.layout));
        let job = move |line: &Line| {
            let done = line.tell(AppRequest::ChangeLayout(change));
            Message::LayoutDone(done, undo.map(Box::new))
        };
        self.start(context, Box::new(job));
    }

    fn take_in(&mut self, heard: Result<Heard, String>) {
        match heard {
            Ok(heard) => {
                self.is_reachable = true;
                let ends = matches!(heard.pairing, Pairing::Idle);
                if self.is_pairing && ends && self.busy == 0 {
                    self.is_pairing = false;
                }
                let is_there =
                    |computer: &ComputerId| heard.layout.computers.contains_key(computer);
                if !self.selected.as_ref().is_some_and(is_there) {
                    self.selected = Some(heard.this.id).filter(is_there);
                }
                self.heard = Some(heard);
            }
            Err(_) => self.is_reachable = false,
        }
    }
}

impl Component for Page {
    type Input = Instance;
    type Message = Message;

    fn create(instance: &Instance, context: &ComponentContext<Self>) -> Self {
        let page = Self {
            line: Line {
                instance: instance.clone(),
            },
            heard: None,
            trouble: None,
            is_reachable: true,
            changes: 0,
            busy: 0,
            timer: None,
            undo: Vec::new(),
            waiting: VecDeque::new(),
            drag: None,
            selected: None,
            tab: Tab::Layout,
            size: WindowSize {
                width: WIDTH,
                height: HEIGHT,
            },
            is_dark: true,
            drafts: BTreeMap::new(),
            destination: Some(1),
            asks_to_remove: None,
            is_pairing: false,
        };
        page.look(context);
        let _is_told = context.run_window(|window| {
            win32::give_icon(window.as_raw());
            Message::Shown
        });
        page
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Shown => {}
            Message::Look => self.look(context),
            Message::Heard(heard, changes) => {
                let is_out_of_date = changes != self.changes || self.drag.is_some();
                if !is_out_of_date {
                    self.take_in(*heard);
                }
                self.timer = Some(context.set_timeout(PAUSE_BETWEEN_LOOKS, Message::Look));
            }
            Message::LayoutDone(done, undo) => {
                if done.is_ok() {
                    self.undo.extend(undo.map(|undo| *undo));
                }
                self.update(Message::Done(done), context);
            }
            Message::Done(done) => {
                self.busy = self.busy.saturating_sub(1);
                self.changes += 1;
                if let Err(problem) = done {
                    self.trouble = Some(problem);
                }
                self.start_the_next(context);
            }
            Message::Dismiss => self.trouble = None,
            Message::Tab(tab) => {
                self.tab = tab;
                self.trouble = None;
            }
            Message::Size(size) => self.size = size,
            Message::Scheme(scheme) => self.is_dark = scheme == ColorScheme::Dark,
            Message::Press(computer, info) => self.pick_up(computer, &info),
            Message::Move(info) => {
                if let Some(drag) = &mut self.drag {
                    drag.follow(&info);
                }
            }
            Message::Release => {
                let Some(drag) = self.drag.take() else {
                    return;
                };
                if drag.has_moved() {
                    let (left, top) = drag.place();
                    let change = LayoutChange::MoveTo {
                        computer: drag.computer,
                        left,
                        top,
                    };
                    self.change_layout(change, context);
                } else {
                    let computer = drag.computer;
                    self.act(context, move |line| {
                        line.tell(AppRequest::ShowName { computer })
                    });
                }
            }
            Message::Nudge(computer, right, down) => {
                self.selected = Some(computer);
                if let Some(change) = self.nudged(computer, right, down) {
                    self.change_layout(change, context);
                }
            }
            Message::Select(computer) => self.selected = Some(computer),
            Message::ShowName(computer) => {
                self.act(context, move |line| {
                    line.tell(AppRequest::ShowName { computer })
                });
            }
            Message::Undo => {
                if let Some(Undo {
                    before,
                    also_the_main_computer,
                }) = self.undo.pop()
                {
                    let change = LayoutChange::PutBack {
                        before,
                        also_the_main_computer,
                    };
                    self.change_layout(change, context);
                }
            }
            Message::Change(change) => self.change_layout(change, context),
            Message::Share(is_on) => {
                let Some(heard) = &mut self.heard else {
                    return;
                };
                if heard.sharing.is_on != is_on {
                    heard.sharing.is_on = is_on;
                    self.act(context, move |line| {
                        line.tell(AppRequest::TurnSharing { is_on })
                    });
                }
            }
            Message::Crossing(change) => {
                if self.changes_crossing(&change) {
                    self.act(context, move |line| {
                        line.tell(AppRequest::ChangeCrossing(change))
                    });
                }
            }
            Message::Tell(request) => {
                let starts_pairing = matches!(
                    request,
                    AppRequest::WaitToPair
                        | AppRequest::PairWith { .. }
                        | AppRequest::AnswerPairing { .. }
                );
                if starts_pairing {
                    self.is_pairing = true;
                }
                if let (AppRequest::ChangeConfig(change), Some(heard)) = (&request, &mut self.heard)
                {
                    match change {
                        ConfigChange::StartAtSignIn(is_on) => heard.this.starts_at_sign_in = *is_on,
                        ConfigChange::IdleSeconds(seconds) => heard.this.idle_seconds = *seconds,
                        ConfigChange::StopHotkey(_) => {
                            self.drafts.remove(&Field::StopHotkey);
                        }
                    }
                }
                self.act(context, move |line| line.tell(request));
            }
            Message::Run(arguments) => {
                self.asks_to_remove = None;
                self.act(context, move |line| line.run_seam(&arguments));
            }
            Message::Permit(computer, permission, is_allowed) => {
                let known = self.heard.as_mut().and_then(|heard| {
                    let mut computers = heard.computers.iter_mut();
                    computers.find(|each| each.id == computer)
                });
                let Some(known) = known else {
                    return;
                };
                let has_changed = if is_allowed {
                    known.may.insert(permission)
                } else {
                    known.may.remove(&permission)
                };
                if has_changed {
                    let word = if is_allowed { "allow" } else { "deny" };
                    let subject = [computer.to_string(), permission.name().to_owned()];
                    self.act(context, move |line| {
                        line.run_seam(&[&[word.to_owned()], &subject[..]].concat())
                    });
                }
            }
            Message::Capture(is_on) => {
                let Some(heard) = &mut self.heard else {
                    return;
                };
                if heard.may_capture != is_on {
                    heard.may_capture = is_on;
                    let word = if is_on { "on" } else { "off" };
                    self.act(context, move |line| {
                        line.run_seam(
                            &["sharing", word, "--administrator-programs"].map(str::to_owned),
                        )
                    });
                }
            }
            Message::Typed(field, typed) => {
                self.drafts.insert(field, typed);
            }
            Message::Destination(chosen) => self.destination = chosen,
            Message::AskToRemove(computer) => self.asks_to_remove = computer,
        }
    }

    fn view(&self, instance: &Instance, context: &mut ViewContext<Self>) -> View {
        context.window_title(title_of(instance));
        context.on_window_size(context.callback(Message::Size));
        context.on_color_scheme(context.callback(Message::Scheme));
        context.window_visuals(
            WindowVisuals::new()
                .backdrop(SystemBackdrop::Mica)
                .client_size(WIDTH, HEIGHT)
                .constraints(WindowConstraints {
                    min_width: Some(760.0),
                    min_height: Some(560.0),
                    max_width: None,
                    max_height: None,
                }),
        );
        let bar = TitleBar::new().title(title_of(instance));
        Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .children((bar, Border::new().grid_row(1).content(self.menu(context))))
            .into()
    }
}

impl Page {
    fn menu(&self, context: &mut ViewContext<Self>) -> View {
        let item = |tab: Tab, tag: &str, name: &str, glyph: &str| {
            NavigationViewItem::new()
                .tag(tag)
                .automation_id(format!("page-{tag}"))
                .is_selected(self.tab == tab)
                .icon(Icon::font(glyph))
                .content(name)
        };
        let content = match (&self.heard, self.is_reachable) {
            (Some(heard), true) => match self.tab {
                Tab::Layout => self.layout_page(heard, context),
                Tab::Computers => self.computers_page(heard, context),
                Tab::Agents => self.agents_page(heard, context),
                Tab::Settings => self.settings_page(heard, context),
            },
            (None, true) => ProgressRing::new().is_active(true).into(),
            (_, false) => cards::page(
                "Seam is not running",
                "This window shows it again as soon as it runs. To start it, run: seam start",
                Vec::new(),
            ),
        };
        let trouble = InfoBar::new()
            .severity(InfoBarSeverity::Error)
            .title("That did not work")
            .message(self.trouble.as_deref().unwrap_or_default())
            .is_open(self.trouble.is_some())
            .automation_id("trouble")
            .margin(Thickness::new(40.0, 8.0, 40.0, 0.0))
            .max_width(1000.0)
            .on_closed(context.message(Message::Dismiss));
        let chosen = context.callback(|tag: Option<std::rc::Rc<str>>| {
            Message::Tab(match tag.as_deref() {
                Some("computers") => Tab::Computers,
                Some("agents") => Tab::Agents,
                Some("settings") => Tab::Settings,
                _ => Tab::Layout,
            })
        });
        NavigationView::new()
            .pane_display_mode(NavigationViewPaneDisplayMode::Left)
            .open_pane_length(220.0)
            .is_settings_visible(false)
            .is_pane_toggle_button_visible(false)
            .is_back_button_visible(NavigationViewBackButtonVisible::Collapsed)
            .menu_items((
                item(Tab::Layout, "layout", "Layout", "\u{E7F4}"),
                item(Tab::Computers, "computers", "Computers", "\u{E977}"),
                item(Tab::Agents, "agents", "Agents", "\u{E99A}"),
            ))
            .footer_menu_items((item(Tab::Settings, "settings", "Settings", "\u{E713}"),))
            .on_selected_tag_changed(chosen)
            .content(
                Grid::new()
                    .rows([GridLength::Auto, GridLength::STAR])
                    .children((trouble, Border::new().grid_row(1).content(content))),
            )
            .into()
    }

    pub fn name_of(&self, computer: ComputerId) -> String {
        let placed = self
            .heard
            .as_ref()
            .and_then(|heard| heard.layout.computers.get(&computer));
        placed.map_or_else(
            || computer.start().to_string(),
            |placed| placed.name.to_string(),
        )
    }
}

fn main() -> std::process::ExitCode {
    let arguments = Arguments::parse();
    let title = title_of(&arguments.instance);
    if !win32::is_first_window_called(&title) {
        win32::bring_to_front(&title);
        return std::process::ExitCode::SUCCESS;
    }
    match App::run_component::<Page>(arguments.instance) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => std::process::ExitCode::FAILURE,
    }
}

pub fn button(context: &ViewContext<Page>, name: &str, id: &str, message: Message) -> Button {
    Button::new()
        .automation_id(id)
        .on_click(context.message(message))
        .content(text(name, 14.0))
}
