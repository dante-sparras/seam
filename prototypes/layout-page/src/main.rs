#![windows_subsystem = "windows"]

mod desk;
mod variants;

use desk::Desk;
use std::rc::Rc;
use windows_reactor::*;

#[derive(Clone, Copy)]
pub struct Frame {
    pub scale: f64,
    pub left: f64,
    pub top: f64,
}

pub struct Drag {
    pub moving: usize,
    from: (f64, f64),
    start: (f64, f64),
    pub at: (f64, f64),
    frame: Frame,
}

#[derive(Clone)]
pub enum Message {
    Press(usize, PointerEventInfo),
    Move(PointerEventInfo),
    Release,
    LostCapture,
    Main(usize),
    Crosses(usize, bool),
    Sharing(bool),
    Undo,
    Nudge(usize, f64, f64),
    Pair(bool),
    Next(i32),
    Size(WindowSize),
    Scheme(ColorScheme),
    Tab(Option<Rc<str>>),
}

pub struct Page {
    pub desk: Desk,
    undo: Vec<Desk>,
    pub drag: Option<Drag>,
    pub selected: usize,
    pub sharing: bool,
    pub variant: i32,
    pub size: WindowSize,
    pub dark: bool,
    pub pairing: bool,
}

pub const NAMES: [&str; 3] = ["A  Like Windows Settings", "B  Your desk", "C  Map with details"];

impl Page {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn frame(&self, width: f64, height: f64, margin: f64) -> Frame {
        if let Some(drag) = &self.drag {
            return drag.frame;
        }
        let bounds = self.desk.bounds();
        let scale = ((width - 2.0 * margin) / bounds.w).min((height - 2.0 * margin) / bounds.h).clamp(0.5, 5.0);
        Frame { scale, left: (width - bounds.w * scale) / 2.0 - bounds.x * scale, top: (if self.variant == 1 { (height * 0.74 - 34.0 - bounds.h * scale).max(80.0) } else { (height - bounds.h * scale) / 2.0 }) - bounds.y * scale }
    }

    fn change(&mut self, change: impl FnOnce(&mut Desk)) {
        let before = self.desk.clone();
        change(&mut self.desk);
        if before != self.desk {
            self.undo.push(before);
        }
    }
}

impl Component for Page {
    type Input = ();
    type Message = Message;

    fn create(_: &(), _: &ComponentContext<Self>) -> Self {
        let variant = std::env::args().nth(1).and_then(|v| "ABC".find(&v)).unwrap_or(0) as i32;
        Self { desk: Desk::example(), undo: Vec::new(), drag: None, selected: 1, sharing: false, variant, size: WindowSize { width: 1120.0, height: 760.0 }, dark: true, pairing: false }
    }

    fn update(&mut self, message: Message, _: &ComponentContext<Self>) {
        note(&message);
        match message {
            Message::Press(moving, info) => {
                self.selected = moving;
                if info.is_left_button_pressed {
                    let (width, height, margin) = variants::canvas(self);
                    let start = (self.desk.computers[moving].x, self.desk.computers[moving].y);
                    let frame = self.frame(width, height, margin);
                    self.drag = Some(Drag { moving, from: (info.window_x, info.window_y), start, at: start, frame });
                }
            }
            Message::Move(info) => {
                if let Some(drag) = &mut self.drag {
                    drag.at.0 = drag.start.0 + (info.window_x - drag.from.0) / drag.frame.scale;
                    drag.at.1 = drag.start.1 + (info.window_y - drag.from.1) / drag.frame.scale;
                }
            }
            Message::Release | Message::LostCapture => {
                if let Some(Drag { moving, at, start, .. }) = self.drag.take() {
                    let has_moved = (at.0 - start.0).hypot(at.1 - start.1) > 1.0;
                    if has_moved {
                        self.change(|desk| desk.drop_at(moving, at.0, at.1));
                    }
                }
            }
            Message::Main(main) => self.change(|desk| desk.main = main),
            Message::Crosses(i, crosses) => self.change(|desk| desk.computers[i].crosses = crosses),
            Message::Sharing(sharing) => self.sharing = sharing,
            Message::Undo => {
                if let Some(before) = self.undo.pop() {
                    self.desk = before;
                }
            }
            Message::Nudge(i, x, y) => {
                self.selected = i;
                let (w, h) = self.desk.computers[i].size();
                let at = (self.desk.computers[i].x, self.desk.computers[i].y);
                let small = self.desk.snapped(i, at.0 + 3.0 * x, at.1 + 3.0 * y);
                let far = if small == at { (at.0 + w * x * 1.5, at.1 + h * y * 1.5) } else { (at.0 + 3.0 * x, at.1 + 3.0 * y) };
                self.change(|desk| desk.drop_at(i, far.0, far.1));
            }
            Message::Pair(pairing) => self.pairing = pairing,
            Message::Next(step) => self.variant = (self.variant + step).rem_euclid(3),
            Message::Size(size) => self.size = size,
            Message::Scheme(scheme) => self.dark = scheme == ColorScheme::Dark,
            Message::Tab(_) => {}
        }
    }

    fn view(&self, _: &(), context: &mut ViewContext<Self>) -> View {
        context.window_title("Seam (prototype)");
        context.on_window_size(context.callback(Message::Size));
        context.on_color_scheme(context.callback(Message::Scheme));
        context.window_visuals(WindowVisuals::new().backdrop(SystemBackdrop::Mica).client_size(1120.0, 760.0).constraints(WindowConstraints { min_width: Some(900.0), min_height: Some(640.0), max_width: None, max_height: None }));
        let page = match self.variant {
            0 => variants::settings(self, context),
            1 => variants::desk(self, context),
            _ => variants::map(self, context),
        };
        Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .children((TitleBar::new().title("Seam").subtitle("Prototype"), Border::new().grid_row(1).content(page), switcher(self, context)))
            .into()
    }
}

fn note(message: &Message) {
    use std::io::Write;
    let Some(file) = std::env::var_os("PROTOTYPE_LOG") else { return };
    let line = match message {
        Message::Press(i, p) => format!("press {i} left={} captured={:?}/{} at {:.0},{:.0}", p.is_left_button_pressed, p.capture_succeeded, p.is_captured, p.window_x, p.window_y),
        Message::Move(p) => format!("move left={} captured={} at {:.0},{:.0}", p.is_left_button_pressed, p.is_captured, p.window_x, p.window_y),
        Message::Release => "release".to_owned(),
        Message::LostCapture => "lost capture".to_owned(),
        _ => return,
    };
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(file, "{line}");
    }
}

fn switcher(page: &Page, context: &mut ViewContext<Page>) -> View {
    let white = Color::rgb(255, 255, 255);
    let arrow = |glyph: &str, step: i32, name: &str| {
        Button::new().style(ButtonStyle::Subtle).automation_name(name).on_click(context.message(Message::Next(step))).content(TextBlock::new().text(glyph).foreground(white).font_size(16.0))
    };
    Border::new()
        .grid_row(1)
        .horizontal_alignment(HorizontalAlignment::Center)
        .vertical_alignment(VerticalAlignment::Bottom)
        .margin(Thickness::new(0.0, 0.0, 0.0, 14.0))
        .background(Color::rgb(20, 20, 24))
        .border_brush(Color::rgb(230, 180, 40))
        .border_thickness(Thickness::uniform(1.5))
        .corner_radius(22.0)
        .padding(Thickness::xy(8.0, 4.0))
        .content(StackPanel::new().orientation(Orientation::Horizontal).spacing(6.0).children((
            arrow("\u{2190}", -1, "Previous design"),
            TextBlock::new().text(NAMES[page.variant as usize]).foreground(white).width(210.0).margin(Thickness::new(0.0, 7.0, 0.0, 0.0)),
            arrow("\u{2192}", 1, "Next design"),
        )))
        .into()
}

fn main() {
    App::run_component::<Page>(()).unwrap();
}
