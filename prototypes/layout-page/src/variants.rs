use crate::desk::{Computer, Crossing};
use crate::{Frame, Message, Page};
use windows_reactor::*;

type Context = ViewContext<Page>;

const TITLE: f64 = 48.0;

pub fn canvas(page: &Page) -> (f64, f64, f64) {
    let (w, h) = (page.size.width, page.size.height - TITLE);
    match page.variant {
        0 => ((w - 220.0 - 80.0).min(1000.0), 330.0, 44.0),
        1 => (w, h, 150.0),
        _ => (w - 330.0, h - 60.0, 90.0),
    }
}

fn unkeyed(_: impl AsRef<str>, view: impl Into<View>) -> View {
    view.into()
}

fn layers(layers: [Vec<View>; 3]) -> View {
    let layer = |views: Vec<View>, id: &str| -> View { Canvas::new().automation_id(id).children(views).into() };
    let [under, blocks, over] = layers;
    Grid::new().children((layer(under, "under"), layer(blocks, "layout"), layer(over, "over"))).into()
}

fn text(what: impl AsRef<str>, size: f64) -> TextBlock {
    TextBlock::new().text(what).font_size(size)
}

fn row(children: impl IntoViews) -> StackPanel {
    StackPanel::new().orientation(Orientation::Horizontal).spacing(10.0).children(children)
}

fn sharing_switch(page: &Page, context: &Context) -> View {
    ToggleSwitch::new().is_on(page.sharing).automation_name("Share mouse and keyboard").on_content("On").off_content("Off").on_toggled(context.callback(Message::Sharing)).into()
}

fn blocks(page: &Page, context: &Context, frame: Frame, block: impl Fn(usize, &Computer) -> View) -> Vec<View> {
    (0..page.desk.computers.len())
        .map(|i| {
            let computer = &page.desk.computers[i];
            let dragged = page.drag.as_ref().filter(|d| d.moving == i);
            let (x, y) = dragged.map_or((computer.x, computer.y), |d| d.at);
            let mut border = Border::new()
                .automation_name(format!("{}{}", computer.name, if page.desk.main == i { ", main computer" } else { "" }))
                .automation_id(format!("computer-{}", computer.name))
                .capture_pointer_on_press(true)
                .pointer_cursor(InputSystemCursorShape::SizeAll)
                .background(Color::argb(1, 0, 0, 0))
                .on_pointer_pressed(context.callback(move |info| Message::Press(i, info)))
                .on_pointer_moved(context.callback(Message::Move))
                .on_pointer_released(context.callback(|_| Message::Release))
                .on_pointer_capture_lost(context.message(Message::LostCapture))
                .on_pointer_canceled(context.message(Message::Release))
                .is_tab_stop(true)
                .on_preview_key_down(arrow_keys(context, i))
                .translation(frame.left + x * frame.scale, frame.top + y * frame.scale)
                .opacity(if dragged.is_some() { 0.85 } else { 1.0 });
            if page.drag.is_none() {
                border = border.translation_transition(std::time::Duration::from_millis(180));
            }
            unkeyed(computer.name, border.content(block(i, computer)))
        })
        .collect()
}

fn arrow_keys(context: &Context, i: usize) -> RoutedCallback<KeyEventInfo> {
    let nudge = context.callback(move |(x, y)| Message::Nudge(i, x, y));
    RoutedCallback::new(move |info: KeyEventInfo| {
        let step = match info.key {
            VirtualKey::LEFT => (-1.0, 0.0),
            VirtualKey::RIGHT => (1.0, 0.0),
            VirtualKey::UP => (0.0, -1.0),
            VirtualKey::DOWN => (0.0, 1.0),
            _ => return false,
        };
        nudge.call(step);
        true
    })
}

fn landing(page: &Page, frame: Frame, color: impl Into<Brush> + Copy, radius: f64) -> Vec<View> {
    let Some(drag) = &page.drag else { return Vec::new() };
    let (x, y) = page.desk.snapped(drag.moving, drag.at.0, drag.at.1);
    let place = |m: &crate::desk::Rect| {
        Border::new().canvas_left(frame.left + (x + m.x) * frame.scale).canvas_top(frame.top + (y + m.y) * frame.scale).width(m.w * frame.scale).height(m.h * frame.scale).corner_radius(radius).border_brush(color).border_thickness(Thickness::uniform(2.0)).background(Color::argb(40, 128, 128, 128)).is_hit_test_visible(false)
    };
    page.desk.computers[drag.moving].monitors.iter().enumerate().map(|(n, m)| unkeyed(format!("landing-{n}"), place(m))).collect()
}

fn crossing_lines(page: &Page, frame: Frame, thick: f64, open: impl Into<Brush> + Copy, closed: Color) -> Vec<View> {
    if page.drag.is_some() {
        return Vec::new();
    }
    let line = |n: usize, c: &Crossing| {
        let across = |v: f64| frame.left + v * frame.scale;
        let down = |v: f64| frame.top + v * frame.scale;
        let half = thick / 2.0;
        unkeyed(
            format!("crossing-{n}"),
            Border::new().canvas_left(across(c.x1) - half).canvas_top(down(c.y1) - half + 3.0).width((c.x2 - c.x1) * frame.scale + thick).height(((c.y2 - c.y1) * frame.scale + thick - 6.0).max(thick)).corner_radius(half).background(if page.desk.is_open(c) { open.into() } else { Brush::from(closed) }).is_hit_test_visible(false),
        )
    };
    page.desk.crossings().iter().enumerate().map(|(n, c)| line(n, c)).collect()
}

fn monitors(computer: &Computer, frame: Frame, monitor: impl Fn(usize, f64, f64) -> View, over: View) -> View {
    let (w, h) = computer.size();
    let mut children: Vec<View> = computer
        .monitors
        .iter()
        .enumerate()
        .map(|(n, m)| {
            let (mw, mh) = (m.w * frame.scale, m.h * frame.scale);
            Border::new().canvas_left(m.x * frame.scale).canvas_top(m.y * frame.scale).width(mw).height(mh).content(monitor(n, mw, mh)).into()
        })
        .collect();
    children.push(Border::new().width(w * frame.scale).height(h * frame.scale).content(over).into());
    Canvas::new().width(w * frame.scale).height(h * frame.scale).children(children).into()
}

pub fn settings(page: &Page, context: &Context) -> View {
    let (w, h, margin) = canvas(page);
    let frame = page.frame(w, h, margin);
    let accent = ThemeBrush::Accent;
    let block = |i: usize, c: &Computer| {
        let selected = page.selected == i;
        let screen = |_: usize, _: f64, _: f64| -> View {
            let b = Border::new().margin(Thickness::uniform(1.5)).corner_radius(6.0).border_thickness(Thickness::uniform(if selected { 2.0 } else { 1.0 }));
            let b = if selected { b.border_brush(ThemeBrush::Accent) } else { b.border_brush(if page.dark { Color::rgb(110, 110, 110) } else { Color::rgb(150, 150, 150) }) };
            if page.dark { b.background(Color::rgb(62, 62, 66)).into() } else { b.background(Color::rgb(232, 232, 236)).into() }
        };
        let status = if !c.online { "Off" } else if page.desk.main == i { "Main computer" } else if !c.crosses { "Left out" } else { "" };
        let label = StackPanel::new().horizontal_alignment(HorizontalAlignment::Center).vertical_alignment(VerticalAlignment::Center).children((
            text(c.name, 14.0).font_weight(FontWeight::SEMI_BOLD).horizontal_alignment(HorizontalAlignment::Center),
            text(status, 11.0).opacity(0.75).horizontal_alignment(HorizontalAlignment::Center),
        ));
        Border::new().opacity(if c.online { 1.0 } else { 0.45 }).content(monitors(c, frame, screen, label.into())).into()
    };
    let (under, blocks, mut over) = (Vec::new(), blocks(page, context, frame, block), landing(page, frame, accent, 6.0));
    over.extend(crossing_lines(page, frame, 4.0, accent, Color::rgb(130, 130, 130)));

    let card = |glyph: &str, title: &str, about: &str, control: View| -> View {
        Border::new().background(ThemeBrush::CardBackground).border_brush(ThemeBrush::CardStroke).border_thickness(Thickness::uniform(1.0)).corner_radius(6.0).padding(Thickness::xy(18.0, 12.0)).content(
            Grid::new().columns([GridLength::Auto, GridLength::STAR, GridLength::Auto]).column_spacing(18.0).children((
                FontIcon::new().glyph(glyph).font_size(18.0).vertical_alignment(VerticalAlignment::Center),
                StackPanel::new().grid_column(1).vertical_alignment(VerticalAlignment::Center).children((text(title, 14.0), text(about, 12.0).opacity(0.7).text_wrapping(TextWrapping::Wrap))),
                Border::new().grid_column(2).vertical_alignment(VerticalAlignment::Center).content(control),
            )),
        ).into()
    };
    let i = page.selected;
    let chosen = &page.desk.computers[i];
    let is_main = page.desk.main == i;
    let content = ScrollViewer::new().content(StackPanel::new().margin(Thickness::new(40.0, 20.0, 40.0, 80.0)).spacing(4.0).max_width(1000.0).children((
        text("Layout", 28.0).font_weight(FontWeight::SEMI_BOLD),
        text("Drag computers to match your desk. The mouse crosses where they touch.", 14.0).opacity(0.75).margin(Thickness::new(0.0, 0.0, 0.0, 12.0)),
        Border::new().background(ThemeBrush::CardBackground).border_brush(ThemeBrush::CardStroke).border_thickness(Thickness::uniform(1.0)).corner_radius(6.0).height(h).content(Grid::new().children((
            layers([under, blocks, over]),
            Button::new().horizontal_alignment(HorizontalAlignment::Right).vertical_alignment(VerticalAlignment::Bottom).margin(Thickness::uniform(12.0)).is_enabled(page.can_undo()).automation_id("undo").on_click(context.message(Message::Undo)).content("Undo"),
            Button::new().horizontal_alignment(HorizontalAlignment::Left).vertical_alignment(VerticalAlignment::Bottom).margin(Thickness::uniform(12.0)).automation_id("pair").on_click(context.message(Message::Pair(true))).content("Pair a computer").content_dialog(
                ContentDialog::new().title("Pair a computer").primary_button_text("They match").close_button_text("They differ").is_open(page.pairing).on_closed(context.callback(|_| Message::Pair(false))).content("Does the other computer show the same code?   182 561   (made up)"),
            ),
        ))),
        card("\u{E962}", "Share mouse and keyboard", "Lets the mouse cross between your computers", sharing_switch(page, context)),
        text(chosen.name, 14.0).font_weight(FontWeight::SEMI_BOLD).margin(Thickness::new(2.0, 14.0, 0.0, 4.0)),
        card("\u{E7F4}", "Main computer", "Its mouse and keyboard are the ones that are shared", if is_main { text("This is the main computer", 13.0).opacity(0.7).into() } else { Button::new().is_enabled(chosen.online).automation_id("make-main").on_click(context.message(Message::Main(i))).content("Make main").into() }),
        card("\u{E8AB}", "The mouse can cross to it", "Turn this off for a computer that only agents use", ToggleSwitch::new().is_on(chosen.crosses).is_enabled(!is_main).automation_name("The mouse can cross to it").on_content("On").off_content("Off").on_toggled(context.callback(move |on| Message::Crosses(i, on))).into()),
    )));
    let item = |tag: &str, name: &str, glyph: &str| NavigationViewItem::new().tag(tag).is_selected(tag == "layout").icon(Icon::font(glyph)).content(name);
    NavigationView::new().pane_display_mode(NavigationViewPaneDisplayMode::Left).open_pane_length(220.0).is_settings_visible(false).is_pane_toggle_button_visible(false).is_back_button_visible(NavigationViewBackButtonVisible::Collapsed)
        .menu_items((item("layout", "Layout", "\u{E7F4}"), item("computers", "Computers", "\u{E977}"), item("agents", "Agents", "\u{E99A}")))
        .footer_menu_items((item("settings", "Settings", "\u{E713}"),))
        .on_selected_tag_changed(context.callback(Message::Tab))
        .content(content)
        .into()
}

const WALLPAPERS: [&str; 3] = [
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 90" preserveAspectRatio="none"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#1b2a6b"/><stop offset=".55" stop-color="#2f7cf6"/><stop offset="1" stop-color="#7fd0ff"/></linearGradient></defs><rect width="160" height="90" fill="url(#g)"/><path d="M0 70 C40 40 80 95 160 45 V90 H0Z" fill="#fff" fill-opacity=".14"/><path d="M0 82 C60 55 100 100 160 65 V90 H0Z" fill="#fff" fill-opacity=".16"/></svg>"##,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 100" preserveAspectRatio="none"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#4b1d6b"/><stop offset=".6" stop-color="#d1477a"/><stop offset="1" stop-color="#ffb36b"/></linearGradient></defs><rect width="160" height="100" fill="url(#g)"/><circle cx="118" cy="38" r="15" fill="#fff" fill-opacity=".35"/><path d="M0 78 L45 50 L80 76 L115 58 L160 84 V100 H0Z" fill="#2a0f3d" fill-opacity=".55"/></svg>"##,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 90" preserveAspectRatio="none"><rect width="160" height="90" fill="#17181c"/></svg>"##,
];

pub fn desk(page: &Page, context: &Context) -> View {
    let (w, h, margin) = canvas(page);
    let frame = page.frame(w, h, margin);
    let white = Color::rgb(255, 255, 255);
    let glow = Color::rgb(255, 214, 92);
    let block = |i: usize, c: &Computer| {
        let selected = page.selected == i;
        let screen = |_: usize, mw: f64, mh: f64| -> View {
            let stand: View = if c.is_laptop {
                Border::new().canvas_left(-mw * 0.09).canvas_top(mh).width(mw * 1.18).height(9.0).corner_radius(CornerRadius::new(2.0, 2.0, 8.0, 8.0)).background(Color::rgb(150, 153, 160)).into()
            } else {
                Border::new().canvas_left(mw / 2.0 - 13.0).canvas_top(mh).width(26.0).height(26.0).background(Color::rgb(74, 77, 86)).into()
            };
            let foot: View = if c.is_laptop { Border::new().width(0.0).height(0.0).into() } else { Border::new().canvas_left(mw / 2.0 - 42.0).canvas_top(mh + 24.0).width(84.0).height(6.0).corner_radius(3.0).background(Color::rgb(90, 94, 104)).into() };
            Canvas::new().width(mw).height(mh).children((
                stand,
                foot,
                Border::new().width(mw).height(mh).corner_radius(7.0).background(Color::rgb(12, 12, 14)).border_brush(if selected { white } else { Color::rgb(58, 60, 68) }).border_thickness(Thickness::uniform(if selected { 2.0 } else { 1.0 })).padding(Thickness::uniform(4.0)).content(
                    Border::new().corner_radius(4.0).content(Image::new().stretch(Stretch::Fill).source_svg(EncodedImage::from_static(WALLPAPERS[i].as_bytes()))),
                ),
            )).into()
        };
        let mut lines: Vec<View> = vec![text(c.name, 15.0).font_weight(FontWeight::SEMI_BOLD).foreground(white).horizontal_alignment(HorizontalAlignment::Center).into()];
        let badge = if !c.online { "Off" } else if page.desk.main == i { "Your mouse and keyboard" } else if !c.crosses { "Agents only" } else { "" };
        if !badge.is_empty() {
            lines.push(Border::new().corner_radius(9.0).background(Color::argb(150, 0, 0, 0)).padding(Thickness::xy(9.0, 2.0)).margin(Thickness::new(0.0, 5.0, 0.0, 0.0)).horizontal_alignment(HorizontalAlignment::Center).content(text(badge, 11.0).foreground(white)).into());
        }
        Border::new().opacity(if c.online { 1.0 } else { 0.6 }).content(monitors(c, frame, screen, StackPanel::new().horizontal_alignment(HorizontalAlignment::Center).vertical_alignment(VerticalAlignment::Center).children(lines).into())).into()
    };
    let (under, blocks, mut over) = (Vec::new(), blocks(page, context, frame, block), landing(page, frame, white, 7.0));
    over.extend(crossing_lines(page, frame, 7.0, glow, Color::argb(90, 255, 255, 255)));

    let pill = || Border::new().background(Color::argb(235, 32, 34, 42)).border_brush(Color::rgb(70, 74, 86)).border_thickness(Thickness::uniform(1.0)).corner_radius(14.0).padding(Thickness::xy(16.0, 8.0));
    let nav = |glyph: &str, name: &str, on: bool| -> View { Button::new().style(ButtonStyle::Subtle).automation_name(name).content(StackPanel::new().width(62.0).spacing(3.0).children((FontIcon::new().glyph(glyph).font_size(18.0).foreground(if on { glow } else { white }), text(name, 11.0).foreground(if on { glow } else { white }).horizontal_alignment(HorizontalAlignment::Center)))).into() };
    let i = page.selected;
    let c = &page.desk.computers[i];
    let is_main = page.desk.main == i;
    Grid::new().background(Color::rgb(24, 26, 34)).children((
        Border::new().vertical_alignment(VerticalAlignment::Bottom).height(h * 0.26).background(Color::rgb(58, 44, 36)),
        Border::new().vertical_alignment(VerticalAlignment::Bottom).height(3.0).margin(Thickness::new(0.0, 0.0, 0.0, h * 0.26)).background(Color::rgb(92, 70, 56)),
        layers([under, blocks, over]),
        pill().horizontal_alignment(HorizontalAlignment::Center).vertical_alignment(VerticalAlignment::Top).margin(Thickness::uniform(16.0)).content(row((text("Share mouse and keyboard", 14.0).foreground(white).vertical_alignment(VerticalAlignment::Center), sharing_switch(page, context), Button::new().is_enabled(page.can_undo()).automation_id("undo").on_click(context.message(Message::Undo)).content("Undo")))),
        pill().padding(Thickness::xy(6.0, 8.0)).horizontal_alignment(HorizontalAlignment::Left).vertical_alignment(VerticalAlignment::Center).margin(Thickness::uniform(16.0)).content(StackPanel::new().spacing(4.0).children((nav("\u{E7F4}", "Layout", true), nav("\u{E977}", "Computers", false), nav("\u{E99A}", "Agents", false), nav("\u{E713}", "Settings", false)))),
        pill().horizontal_alignment(HorizontalAlignment::Right).vertical_alignment(VerticalAlignment::Top).margin(Thickness::uniform(16.0)).width(270.0).content(StackPanel::new().spacing(8.0).children((
            text(c.name, 18.0).font_weight(FontWeight::SEMI_BOLD).foreground(white),
            text(c.pixels, 12.0).foreground(Color::rgb(180, 184, 196)),
            Button::new().is_enabled(!is_main && c.online).horizontal_alignment(HorizontalAlignment::Stretch).automation_id("make-main").on_click(context.message(Message::Main(i))).content(if is_main { "This is the main computer" } else { "Use this mouse and keyboard" }),
            row((ToggleSwitch::new().is_on(c.crosses).is_enabled(!is_main).automation_name("The mouse can cross to it").on_content(text("Mouse can cross to it", 13.0).foreground(white)).off_content(text("Only agents use it", 13.0).foreground(white)).on_toggled(context.callback(move |on| Message::Crosses(i, on))),)),
        ))),
    )).into()
}

pub fn map(page: &Page, context: &Context) -> View {
    let (w, h, margin) = canvas(page);
    let frame = page.frame(w, h, margin);
    let (ink, faint, paper) = if page.dark { (Color::rgb(225, 230, 240), Color::rgb(48, 54, 66), Color::rgb(24, 27, 34)) } else { (Color::rgb(30, 36, 48), Color::rgb(214, 220, 230), Color::rgb(247, 249, 252)) };
    let (green, red) = (Color::rgb(38, 178, 108), Color::rgb(150, 156, 168));
    let mut under: Vec<View> = Vec::new();
    let step = 10.0 * frame.scale;
    let mut at = frame.left.rem_euclid(step);
    while at < w {
        under.push(unkeyed(format!("v{at:.1}"), Border::new().canvas_left(at).width(1.0).height(h).background(faint)));
        at += step;
    }
    let mut at = frame.top.rem_euclid(step);
    while at < h {
        under.push(unkeyed(format!("h{at:.1}"), Border::new().canvas_top(at).width(w).height(1.0).background(faint)));
        at += step;
    }
    let block = |i: usize, c: &Computer| {
        let selected = page.selected == i;
        let screen = |n: usize, _: f64, _: f64| -> View {
            let m = c.monitors[n];
            Border::new().background(if selected { Color::argb(70, 47, 124, 246) } else { paper }).border_brush(if selected { Color::rgb(47, 124, 246) } else { ink }).border_thickness(Thickness::uniform(if selected { 2.5 } else { 1.5 })).content(
                Grid::new().margin(Thickness::uniform(7.0)).children((
                    text(format!("{}", n + 1), 12.0).foreground(ink).horizontal_alignment(HorizontalAlignment::Left).vertical_alignment(VerticalAlignment::Top),
                    text(format!("{:.0} x {:.0} cm", m.w, m.h), 11.0).foreground(ink).opacity(0.7).horizontal_alignment(HorizontalAlignment::Right).vertical_alignment(VerticalAlignment::Bottom),
                )),
            ).into()
        };
        let name = if page.desk.main == i { format!("\u{2605} {}", c.name) } else { c.name.to_owned() };
        let name = text(name, 14.0).font_weight(FontWeight::SEMI_BOLD).foreground(ink).horizontal_alignment(HorizontalAlignment::Center).vertical_alignment(VerticalAlignment::Center);
        Border::new().opacity(if c.online { 1.0 } else { 0.45 }).content(monitors(c, frame, screen, name.into())).into()
    };
    let (blocks, mut over) = (blocks(page, context, frame, block), landing(page, frame, green, 0.0));
    over.extend(crossing_lines(page, frame, 8.0, green, red));

    let list: Vec<View> = page.desk.computers.iter().enumerate().map(|(i, c)| {
        let is_main = page.desk.main == i;
        Border::new().corner_radius(6.0).padding(Thickness::xy(12.0, 10.0)).background(ThemeBrush::CardBackground).border_brush(if page.selected == i { Color::rgb(47, 124, 246) } else { faint }).border_thickness(Thickness::uniform(1.5)).content(StackPanel::new().spacing(4.0).children((
            RadioButton::new().is_checked(is_main).is_enabled(c.online).group_name("main").on_checked(context.callback(move |_: Option<bool>| Message::Main(i))).content(text(format!("{}{}", c.name, if c.online { "" } else { "  (off)" }), 14.0).font_weight(FontWeight::SEMI_BOLD)),
            text(c.pixels, 12.0).opacity(0.7).margin(Thickness::new(28.0, 0.0, 0.0, 0.0)),
            CheckBox::new().is_checked(c.crosses).is_enabled(!is_main).on_is_checked_changed(context.callback(move |on: Option<bool>| Message::Crosses(i, on == Some(true)))).content(text("Mouse can cross to it", 13.0)),
        ))).into()
    }).collect();
    let name = |i: usize| page.desk.computers[i].name;
    let mut crossings: Vec<View> = page.desk.crossings().iter().map(|c| {
        let long = (c.x2 - c.x1).max(c.y2 - c.y1);
        row((Border::new().width(10.0).height(10.0).corner_radius(5.0).vertical_alignment(VerticalAlignment::Center).background(if page.desk.is_open(c) { green } else { red }), text(format!("{} \u{2194} {}", name(c.a), name(c.b)), 13.0), text(format!("{long:.0} cm"), 13.0).opacity(0.6))).into()
    }).collect();
    if crossings.is_empty() {
        crossings.push(text("Nothing touches", 13.0).into());
    }
    let tab = |name: &str| SelectorBarItem::new().text(name).is_selected(name == "Layout");
    Grid::new().rows([GridLength::Auto, GridLength::STAR]).columns([GridLength::STAR, GridLength::Pixel(330.0)]).children((
        SelectorBar::new().margin(Thickness::xy(16.0, 4.0)).items((tab("Layout"), tab("Computers"), tab("Agents"), tab("Settings"))),
        row((text("Share", 14.0).vertical_alignment(VerticalAlignment::Center), sharing_switch(page, context), Button::new().is_enabled(page.can_undo()).automation_id("undo").on_click(context.message(Message::Undo)).content("Undo"))).grid_column(1).margin(Thickness::xy(16.0, 8.0)),
        Border::new().grid_row(1).background(paper).content(layers([under, blocks, over])),
        ScrollViewer::new().grid_row(1).grid_column(1).content(StackPanel::new().margin(Thickness::uniform(16.0)).spacing(8.0).children((
            text("Main computer", 16.0).font_weight(FontWeight::SEMI_BOLD),
            StackPanel::new().spacing(8.0).children(list),
            text("Where the mouse crosses", 16.0).font_weight(FontWeight::SEMI_BOLD).margin(Thickness::new(0.0, 12.0, 0.0, 0.0)),
            StackPanel::new().spacing(6.0).children(crossings),
        ))),
    )).into()
}
