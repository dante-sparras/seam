use windows_reactor::*;

pub fn text(what: impl AsRef<str>, size: f64) -> TextBlock {
    TextBlock::new().text(what).font_size(size)
}

pub fn quiet(what: impl AsRef<str>) -> TextBlock {
    text(what, 12.0)
        .opacity(0.75)
        .text_wrapping(TextWrapping::Wrap)
}

pub fn heading(what: impl AsRef<str>) -> View {
    text(what, 14.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .automation_heading_level(AutomationHeadingLevel::Level2)
        .margin(Thickness::new(2.0, 18.0, 0.0, 4.0))
        .into()
}

pub fn framed(content: impl Into<View>) -> Border {
    Border::new()
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(6.0)
        .content(content)
}

pub fn card(
    glyph: &str,
    title: impl AsRef<str>,
    about: impl AsRef<str>,
    control: impl Into<View>,
) -> View {
    let words = StackPanel::new()
        .grid_column(1)
        .vertical_alignment(VerticalAlignment::Center)
        .children((
            text(title, 14.0).text_wrapping(TextWrapping::Wrap),
            quiet(about),
        ));
    let row = Grid::new()
        .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
        .column_spacing(18.0)
        .children((
            FontIcon::new()
                .glyph(glyph)
                .font_size(18.0)
                .vertical_alignment(VerticalAlignment::Center),
            words,
            Border::new()
                .grid_column(2)
                .vertical_alignment(VerticalAlignment::Center)
                .content(control),
        ));
    framed(row)
        .min_height(64.0)
        .padding(Thickness::xy(18.0, 12.0))
        .into()
}

pub fn switch(name: &str, id: &str, is_on: bool) -> ToggleSwitch {
    ToggleSwitch::new()
        .is_on(is_on)
        .min_width(0.0)
        .automation_name(name)
        .automation_id(id)
        .on_content("On")
        .off_content("Off")
}

pub fn side_by_side(children: impl IntoViews) -> View {
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children(children)
        .into()
}

pub fn question(title: &str, about: &str, answers: Vec<View>) -> View {
    let words = (
        text(title, 14.0)
            .font_weight(FontWeight::SEMI_BOLD)
            .text_wrapping(TextWrapping::Wrap),
        quiet(about),
        side_by_side(answers),
    );
    Border::new()
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::Accent)
        .border_thickness(Thickness::uniform(1.5))
        .corner_radius(6.0)
        .padding(Thickness::xy(18.0, 14.0))
        .automation_live_setting(AutomationLiveSetting::Polite)
        .content(StackPanel::new().spacing(8.0).children(words))
        .into()
}

pub fn page(title: &str, about: &str, rest: Vec<View>) -> View {
    let mut children: Vec<View> = vec![
        text(title, 28.0)
            .font_weight(FontWeight::SEMI_BOLD)
            .automation_heading_level(AutomationHeadingLevel::Level1)
            .into(),
        text(about, 14.0)
            .opacity(0.75)
            .text_wrapping(TextWrapping::Wrap)
            .margin(Thickness::new(0.0, 0.0, 0.0, 12.0))
            .into(),
    ];
    children.extend(rest);
    let column = StackPanel::new()
        .margin(Thickness::new(40.0, 20.0, 40.0, 40.0))
        .spacing(4.0)
        .max_width(1000.0)
        .children(children);
    ScrollViewer::new().content(column).into()
}
