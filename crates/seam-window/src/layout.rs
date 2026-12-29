use std::time::Duration;

use seam_core::{ComputerId, Layout, Millimeters, Permission, Placed};
use seam_ipc::LayoutChange;
use windows_reactor::*;

use crate::{
    Message, Page, button,
    cards::{card, framed, heading, page, question, quiet, switch, text},
    talk::Heard,
};

const DESK_HEIGHT: f64 = 330.0;
const MARGIN: f64 = 44.0;
const MENU: f64 = 220.0;
const SMALLEST_SCALE: f64 = 0.02;
const LARGEST_SCALE: f64 = 0.5;
const STEP: i32 = 20;
const LEAST_MOVE: f64 = 6.0;

#[derive(Clone, Copy)]
pub struct Frame {
    scale: f64,
    left: f64,
    top: f64,
}

pub struct Drag {
    pub computer: ComputerId,
    from: (f64, f64),
    start: (f64, f64),
    at: (f64, f64),
    frame: Frame,
}

impl Drag {
    pub fn follow(&mut self, info: &PointerEventInfo) {
        self.at = (
            self.start.0 + (info.window_x - self.from.0) / self.frame.scale,
            self.start.1 + (info.window_y - self.from.1) / self.frame.scale,
        );
    }

    pub fn has_moved(&self) -> bool {
        let way = (self.at.0 - self.start.0).hypot(self.at.1 - self.start.1);
        way * self.frame.scale > LEAST_MOVE
    }

    pub fn place(&self) -> (i32, i32) {
        (self.at.0.round() as i32, self.at.1.round() as i32)
    }
}

fn bounds(areas: impl Iterator<Item = Millimeters> + Clone) -> Millimeters {
    let left = areas.clone().map(|area| area.left).min().unwrap_or(0);
    let top = areas.clone().map(|area| area.top).min().unwrap_or(0);
    Millimeters {
        left,
        top,
        width: areas.clone().map(|area| area.right()).max().unwrap_or(1) - left,
        height: areas.map(|area| area.bottom()).max().unwrap_or(1) - top,
    }
}

fn areas_of(layout: &Layout) -> Vec<Millimeters> {
    let all = layout.computers.values().flat_map(Placed::areas);
    all.map(|(_, area)| area).collect()
}

fn own_areas(placed: &Placed) -> Vec<Millimeters> {
    placed
        .monitors
        .iter()
        .map(|each| each.millimeters)
        .collect()
}

impl Page {
    fn frame(&self, layout: &Layout) -> Frame {
        if let Some(drag) = &self.drag {
            return drag.frame;
        }
        let width = (self.size.width - MENU - 82.0).clamp(300.0, 1000.0);
        let all = bounds(areas_of(layout).into_iter());
        let (wide, high) = (f64::from(all.width), f64::from(all.height));
        let scale = ((width - 2.0 * MARGIN) / wide)
            .min((DESK_HEIGHT - 2.0 * MARGIN) / high)
            .clamp(SMALLEST_SCALE, LARGEST_SCALE);
        Frame {
            scale,
            left: (width - wide * scale) / 2.0 - f64::from(all.left) * scale,
            top: (DESK_HEIGHT - high * scale) / 2.0 - f64::from(all.top) * scale,
        }
    }

    pub fn pick_up(&mut self, computer: ComputerId, info: &PointerEventInfo) {
        self.selected = Some(computer);
        let Some(heard) = &self.heard else {
            return;
        };
        let Some(placed) = heard.layout.computers.get(&computer) else {
            return;
        };
        if info.is_left_button_pressed {
            let start = (f64::from(placed.left), f64::from(placed.top));
            self.drag = Some(Drag {
                computer,
                from: (info.window_x, info.window_y),
                start,
                at: start,
                frame: self.frame(&heard.layout),
            });
        }
    }

    pub fn nudged(&self, computer: ComputerId, right: i32, down: i32) -> Option<LayoutChange> {
        let layout = &self.heard.as_ref()?.layout;
        let placed = layout.computers.get(&computer)?;
        let size = bounds(own_areas(placed).into_iter());
        let steps = [
            (STEP * right, STEP * down),
            (size.width * right * 3 / 2, size.height * down * 3 / 2),
        ];
        steps.into_iter().find_map(|(right, down)| {
            let (left, top) = (placed.left + right, placed.top + down);
            let landing = layout.landing(computer, left, top).ok()?;
            (landing != (placed.left, placed.top)).then_some(LayoutChange::MoveTo {
                computer,
                left,
                top,
            })
        })
    }

    pub fn layout_page(&self, heard: &Heard, context: &ViewContext<Self>) -> View {
        let mut rest = Vec::new();
        rest.extend(self.question_about_the_main_computer(heard, context));
        rest.extend(self.question_about_sharing_here(heard, context));
        rest.push(self.desk(heard, context));
        rest.push(self.sharing_card(heard, context));
        let selected = self
            .selected
            .and_then(|id| Some((id, heard.layout.computers.get(&id)?)));
        if let Some((id, placed)) = selected {
            rest.push(heading(placed.name.to_string()));
            rest.extend(self.cards_of(heard, id, placed, context));
        }
        page(
            "Layout",
            "Drag the computers to match your desk. The mouse crosses where they touch.",
            rest,
        )
    }

    fn question_about_the_main_computer(
        &self,
        heard: &Heard,
        context: &ViewContext<Self>,
    ) -> Option<View> {
        let is_open = heard.layout.main.is_none() && heard.layout.computers.len() > 1;
        if !is_open {
            return None;
        }
        let mut ids: Vec<_> = heard.layout.computers.keys().copied().collect();
        ids.sort_by_key(|id| *id != heard.this.id);
        let answers = ids.into_iter().map(|computer| {
            let is_here = computer == heard.this.id;
            let name = self.name_of(computer);
            let label = if is_here {
                format!("{name}, this computer")
            } else {
                name.clone()
            };
            let change = Message::Change(LayoutChange::ChooseMain { computer });
            let answer = button(context, &label, &format!("choose-main-{name}"), change);
            if is_here {
                answer.style(ButtonStyle::Accent).into()
            } else {
                answer.into()
            }
        });
        Some(question(
            "Which computer has the mouse and keyboard you want to share?",
            "You can choose another one later, from any of your computers.",
            answers.collect(),
        ))
    }

    fn question_about_sharing_here(
        &self,
        heard: &Heard,
        context: &ViewContext<Self>,
    ) -> Option<View> {
        let main = heard.layout.main.filter(|main| *main != heard.this.id)?;
        let known = heard.computers.iter().find(|each| each.id == main)?;
        if !heard.sharing.is_on || known.may.contains(&Permission::Share) {
            return None;
        }
        let run = Message::Run(vec!["allow".into(), main.to_string(), "share".into()]);
        let allow = button(context, "Let it in", "allow-share", run)
            .style(ButtonStyle::Accent)
            .is_enabled(self.busy == 0);
        Some(question(
            &format!(
                "Let the mouse and keyboard of {} cross to this computer?",
                known.name
            ),
            "This includes the clipboard. An administrator has to approve it.",
            vec![allow.into()],
        ))
    }

    fn sharing_card(&self, heard: &Heard, context: &ViewContext<Self>) -> View {
        let waiting: Vec<_> = heard
            .not_approved_there
            .iter()
            .map(|id| self.name_of(*id))
            .collect();
        let about = if let Some(problem) = &heard.sharing.problem {
            format!("It does not work now: {problem}")
        } else if !waiting.is_empty() {
            format!(
                "Still has to be approved on {}. Open Seam there",
                waiting.join(", ")
            )
        } else if heard.sharing.is_locked {
            "The pointer stays where it is, until you press the lock key again".to_owned()
        } else if heard.sharing.is_on && !heard.sharing.reaches_administrator_programs {
            "The mouse crosses between your computers, but not in programs that run as administrator"
                .to_owned()
        } else {
            "The mouse crosses between your computers".to_owned()
        };
        card(
            "\u{E962}",
            "Share mouse and keyboard",
            about,
            switch("Share mouse and keyboard", "share", heard.sharing.is_on)
                .on_toggled(context.callback(Message::Share)),
        )
    }

    fn cards_of(
        &self,
        heard: &Heard,
        computer: ComputerId,
        placed: &Placed,
        context: &ViewContext<Self>,
    ) -> Vec<View> {
        let is_main = heard.layout.main == Some(computer);
        let main: View = if is_main {
            quiet("This is the main computer").into()
        } else {
            let change = Message::Change(LayoutChange::ChooseMain { computer });
            button(context, "Make main", "make-main", change).into()
        };
        let crosses = context.callback(move |crosses: bool| {
            Message::Change(LayoutChange::LeaveOut {
                computer,
                is_left_out: !crosses,
            })
        });
        vec![
            card(
                "\u{E7F4}",
                "Main computer",
                "Its mouse and keyboard are the ones that are shared",
                main,
            ),
            card(
                "\u{E8AB}",
                "The mouse can cross to it",
                "Turn this off for a computer that only agents use",
                switch("The mouse can cross to it", "crosses", !placed.is_left_out)
                    .is_enabled(!is_main)
                    .on_toggled(crosses),
            ),
        ]
    }

    fn desk(&self, heard: &Heard, context: &ViewContext<Self>) -> View {
        let frame = self.frame(&heard.layout);
        let blocks: Vec<View> = heard
            .layout
            .computers
            .iter()
            .map(|(id, placed)| self.block(heard, *id, placed, frame, context))
            .collect();
        let mut over = self.landing(heard, frame);
        over.extend(self.crossings(heard, frame));
        let undo = button(context, "Undo", "undo", Message::Undo)
            .horizontal_alignment(HorizontalAlignment::Right)
            .vertical_alignment(VerticalAlignment::Bottom)
            .margin(Thickness::uniform(12.0))
            .is_enabled(self.can_undo());
        framed(Grid::new().children((
            Canvas::new().automation_id("desk").children(blocks),
            Canvas::new().children(over),
            undo,
        )))
        .height(DESK_HEIGHT)
        .into()
    }

    fn block(
        &self,
        heard: &Heard,
        id: ComputerId,
        placed: &Placed,
        frame: Frame,
        context: &ViewContext<Self>,
    ) -> View {
        let is_here = heard.this.id == id;
        let known = heard.computers.iter().find(|each| each.id == id);
        let is_on = is_here || known.is_some_and(|known| known.connected);
        let status = if !is_on {
            "Off"
        } else if heard.layout.main == Some(id) {
            "Main computer"
        } else if placed.is_left_out {
            "Left out"
        } else if is_here {
            "This computer"
        } else {
            ""
        };
        let dragged = self.drag.as_ref().filter(|drag| drag.computer == id);
        let (left, top) = dragged.map_or((f64::from(placed.left), f64::from(placed.top)), |drag| {
            drag.at
        });
        let areas = own_areas(placed);
        let all = bounds(areas.iter().copied());
        let is_selected = self.selected == Some(id);
        let screens = areas
            .iter()
            .map(|area| self.screen(area, &all, frame, is_selected));
        let label = StackPanel::new()
            .horizontal_alignment(HorizontalAlignment::Center)
            .vertical_alignment(VerticalAlignment::Center)
            .children((
                text(placed.name.to_string(), 14.0)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .horizontal_alignment(HorizontalAlignment::Center),
                text(status, 11.0)
                    .opacity(0.75)
                    .horizontal_alignment(HorizontalAlignment::Center),
            ));
        let (width, height) = (
            f64::from(all.width) * frame.scale,
            f64::from(all.height) * frame.scale,
        );
        let mut children: Vec<View> = screens.collect();
        children.push(
            Border::new()
                .width(width)
                .height(height)
                .content(label)
                .into(),
        );
        let name = [placed.name.to_string(), status.to_lowercase()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let block = Border::new()
            .automation_name(name)
            .automation_id(format!("computer-{}", placed.name))
            .automation_help_text(
                "Move it with the arrow keys. Enter shows its name on its monitors",
            )
            .capture_pointer_on_press(true)
            .pointer_cursor(InputSystemCursorShape::SizeAll)
            .background(Color::argb(1, 0, 0, 0))
            .on_pointer_pressed(context.callback(move |info| Message::Press(id, info)))
            .on_pointer_moved(context.callback(Message::Move))
            .on_pointer_released(context.callback(|_| Message::Release))
            .on_pointer_capture_lost(context.message(Message::Release))
            .on_pointer_canceled(context.message(Message::Release))
            .is_tab_stop(true)
            .on_preview_key_down(keys_of(context, id))
            .translation(
                frame.left + (left + f64::from(all.left)) * frame.scale,
                frame.top + (top + f64::from(all.top)) * frame.scale,
            )
            .opacity(match (is_on, dragged) {
                (false, _) => 0.45,
                (true, Some(_)) => 0.85,
                (true, None) => 1.0,
            });
        let block = if self.drag.is_none() {
            block.translation_transition(Duration::from_millis(180))
        } else {
            block
        };
        let content = Canvas::new().width(width).height(height).children(children);
        block.content(content).into()
    }

    fn screen(
        &self,
        area: &Millimeters,
        all: &Millimeters,
        frame: Frame,
        is_selected: bool,
    ) -> View {
        let (line, fill) = if self.is_dark {
            (Color::rgb(110, 110, 110), Color::rgb(62, 62, 66))
        } else {
            (Color::rgb(150, 150, 150), Color::rgb(232, 232, 236))
        };
        let glass = Border::new()
            .margin(Thickness::uniform(1.5))
            .corner_radius(6.0)
            .background(fill);
        let glass = if is_selected {
            glass
                .border_thickness(Thickness::uniform(2.0))
                .border_brush(ThemeBrush::Accent)
        } else {
            glass
                .border_thickness(Thickness::uniform(1.0))
                .border_brush(line)
        };
        Border::new()
            .canvas_left(f64::from(area.left - all.left) * frame.scale)
            .canvas_top(f64::from(area.top - all.top) * frame.scale)
            .width(f64::from(area.width) * frame.scale)
            .height(f64::from(area.height) * frame.scale)
            .content(glass)
            .into()
    }

    fn landing(&self, heard: &Heard, frame: Frame) -> Vec<View> {
        let Some(drag) = self.drag.as_ref().filter(|drag| drag.has_moved()) else {
            return Vec::new();
        };
        let (left, top) = drag.place();
        let Ok((left, top)) = heard.layout.landing(drag.computer, left, top) else {
            return Vec::new();
        };
        let areas = own_areas(&heard.layout.computers[&drag.computer]);
        areas
            .iter()
            .map(|area| {
                Border::new()
                    .canvas_left(frame.left + f64::from(left + area.left) * frame.scale)
                    .canvas_top(frame.top + f64::from(top + area.top) * frame.scale)
                    .width(f64::from(area.width) * frame.scale)
                    .height(f64::from(area.height) * frame.scale)
                    .corner_radius(6.0)
                    .border_brush(ThemeBrush::Accent)
                    .border_thickness(Thickness::uniform(2.0))
                    .background(Color::argb(40, 128, 128, 128))
                    .is_hit_test_visible(false)
                    .into()
            })
            .collect()
    }

    fn crossings(&self, heard: &Heard, frame: Frame) -> Vec<View> {
        const THICK: f64 = 4.0;
        if self.drag.is_some() {
            return Vec::new();
        }
        let layout = &heard.layout;
        let crosses = |id: &ComputerId| {
            layout
                .computers
                .get(id)
                .is_some_and(|placed| !placed.is_left_out)
        };
        let touches = layout.touches().into_iter();
        touches
            .filter(|touch| touch.from < touch.to)
            .filter_map(|touch| {
                let own = layout.computers.get(&touch.from)?;
                let (_, area) = own
                    .areas()
                    .find(|(number, _)| *number == touch.from_monitor)?;
                let length = f64::from(touch.ends - touch.starts) * frame.scale;
                let across = |at: i32| frame.left + f64::from(at) * frame.scale;
                let down = |at: i32| frame.top + f64::from(at) * frame.scale;
                let half = THICK / 2.0;
                let (left, top, width, height) = match touch.side {
                    seam_core::Side::Left => {
                        (across(area.left) - half, down(touch.starts), THICK, length)
                    }
                    seam_core::Side::Right => (
                        across(area.right()) - half,
                        down(touch.starts),
                        THICK,
                        length,
                    ),
                    seam_core::Side::Above => {
                        (across(touch.starts), down(area.top) - half, length, THICK)
                    }
                    seam_core::Side::Below => (
                        across(touch.starts),
                        down(area.bottom()) - half,
                        length,
                        THICK,
                    ),
                };
                let line = Border::new()
                    .canvas_left(left)
                    .canvas_top(top)
                    .width(width.max(1.0))
                    .height(height.max(1.0))
                    .corner_radius(half)
                    .is_hit_test_visible(false);
                let is_open = crosses(&touch.from) && crosses(&touch.to);
                Some(if is_open {
                    line.background(ThemeBrush::Accent).into()
                } else {
                    line.background(Color::rgb(130, 130, 130)).into()
                })
            })
            .collect()
    }
}

fn keys_of(context: &ViewContext<Page>, id: ComputerId) -> RoutedCallback<KeyEventInfo> {
    let sender = context.callback(|message: Message| message);
    RoutedCallback::new(move |info: KeyEventInfo| {
        let message = match info.key {
            VirtualKey::LEFT => Message::Nudge(id, -1, 0),
            VirtualKey::RIGHT => Message::Nudge(id, 1, 0),
            VirtualKey::UP => Message::Nudge(id, 0, -1),
            VirtualKey::DOWN => Message::Nudge(id, 0, 1),
            VirtualKey::ENTER | VirtualKey::SPACE => {
                sender.call(Message::Select(id));
                Message::ShowName(id)
            }
            _ => return false,
        };
        sender.call(message);
        true
    })
}
