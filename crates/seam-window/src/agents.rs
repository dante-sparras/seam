use jiff::{Timestamp, tz::TimeZone};
use seam_core::LoggedAction;
use seam_ipc::AppRequest;
use windows_reactor::*;

use crate::{
    Message, Page, button,
    cards::{card, framed, heading, page, quiet, text},
    talk::Heard,
};

impl Page {
    pub fn agents_page(&self, heard: &Heard, context: &ViewContext<Self>) -> View {
        let hotkey = heard.this.stop_hotkey.as_deref();
        let hotkey = hotkey.map_or_else(String::new, |keys| format!(" {keys} does the same"));
        let here = if heard.agents.are_stopped {
            card(
                "\u{E71A}",
                "Agents are stopped on this computer",
                format!("They can neither look nor act.{hotkey}"),
                button(
                    context,
                    "Let them back",
                    "let-back",
                    Message::Tell(AppRequest::LetAgentsBack),
                ),
            )
        } else {
            let stop = Message::Tell(AppRequest::StopAgents { everywhere: false });
            card(
                "\u{E768}",
                "Agents may work on this computer",
                format!("As far as you allowed it.{hotkey}"),
                button(context, "Stop them here", "stop-here", stop),
            )
        };
        let everywhere = Message::Tell(AppRequest::StopAgents { everywhere: true });
        let mut rest = vec![
            here,
            card(
                "\u{E733}",
                "Stop agents on all computers",
                "Letting them back in is done on each computer",
                button(context, "Stop everywhere", "stop-everywhere", everywhere),
            ),
            heading("Working here now"),
        ];
        if heard.agents.at_work.is_empty() {
            rest.push(quiet("Nobody").into());
        }
        for agent in &heard.agents.at_work {
            let who = format!("{} on {}", agent.name, agent.computer_name);
            rest.push(card("\u{E99A}", who, "", quiet("")));
        }
        rest.push(heading("What agents did here"));
        if heard.log.is_empty() {
            rest.push(quiet("Nothing yet").into());
        } else {
            let lines: Vec<View> = heard.log.iter().map(line).collect();
            let list = StackPanel::new().spacing(6.0).children(lines);
            rest.push(framed(list).padding(Thickness::xy(18.0, 12.0)).into());
        }
        page(
            "Agents",
            "What agents on your other computers do on this one.",
            rest,
        )
    }
}

fn line(action: &LoggedAction) -> View {
    let time = action.time.parse::<Timestamp>().map_or_else(
        |_| action.time.clone(),
        |time| {
            let here = time.to_zoned_datetime(TimeZone::system());
            here.strftime("%Y-%m-%d %H:%M:%S").to_string()
        },
    );
    let target = action
        .target
        .as_ref()
        .map_or_else(String::new, |target| format!(", {target}"));
    let what = format!(
        "{} on {}: {}{target}: {}",
        action.agent, action.computer, action.action, action.result
    );
    Grid::new()
        .columns([GridLength::Pixel(150.0), GridLength::STAR])
        .children((
            quiet(time),
            text(what, 13.0)
                .grid_column(1)
                .text_wrapping(TextWrapping::Wrap),
        ))
        .into()
}
