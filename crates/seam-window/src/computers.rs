use seam_core::Permission;
use seam_ipc::{AppRequest, Computer, Pairing};
use windows_reactor::*;

use crate::{
    Field, Message, Page, button,
    cards::{card, heading, page, question, quiet, side_by_side, switch, text},
    talk::Heard,
};

const CHANGEABLE: [(Permission, &str, &str, &str); 3] = [
    (
        Permission::Share,
        "\u{E962}",
        "Its mouse and keyboard may cross to this computer",
        "Includes the clipboard. Only a main computer needs it",
    ),
    (
        Permission::See,
        "\u{E890}",
        "It and its agents may see this screen",
        "Screenshots, the open windows, and where you are active",
    ),
    (
        Permission::Control,
        "\u{E7C9}",
        "Its agents may use this computer",
        "Click and type, in the background or while you are away from the mouse",
    ),
];

impl Page {
    pub fn computers_page(&self, heard: &Heard, context: &ViewContext<Self>) -> View {
        let mut rest = self.pairing(heard, context);
        if heard.computers.is_empty() {
            rest.push(quiet("No computer is paired yet.").into());
        }
        for computer in &heard.computers {
            rest.extend(self.cards_of_a_computer(computer, context));
        }
        page(
            "Computers",
            "Pair your computers, and decide what each may do here. Every change needs an administrator.",
            rest,
        )
    }

    fn pairing(&self, heard: &Heard, context: &ViewContext<Self>) -> Vec<View> {
        let mut cards = Vec::new();
        match &heard.pairing {
            Pairing::Compare { computer, code } => {
                let answer = |name: &str, id: &str, codes_match: bool| {
                    let request = AppRequest::AnswerPairing {
                        code: code.clone(),
                        codes_match,
                    };
                    button(context, name, id, Message::Tell(request))
                };
                let compared = text(code.as_str(), 32.0)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .automation_id("pairing-code");
                cards.push(question(
                    &format!("Does {computer} show the same code?"),
                    "If it does not, another computer is in between. Then say so.",
                    vec![
                        compared.into(),
                        answer("They match", "codes-match", true)
                            .style(ButtonStyle::Accent)
                            .into(),
                        answer("They differ", "codes-differ", false).into(),
                    ],
                ));
                return cards;
            }
            Pairing::Waiting { as_name } => cards.push(question(
                "Waiting for the other computer",
                &format!("Open Seam there, go to Computers, type {as_name} and choose Pair."),
                Vec::new(),
            )),
            Pairing::Connecting => cards.push(question("Connecting", "", Vec::new())),
            Pairing::Paired { computer } => cards.push(
                InfoBar::new()
                    .severity(InfoBarSeverity::Success)
                    .title(format!("Paired with {computer}"))
                    .is_open(true)
                    .is_closable(false)
                    .into(),
            ),
            Pairing::Failed { reason } => cards.push(
                InfoBar::new()
                    .severity(InfoBarSeverity::Warning)
                    .title("Not paired")
                    .message(reason)
                    .is_open(true)
                    .is_closable(false)
                    .into(),
            ),
            Pairing::Idle => {}
        }
        let name = self.draft(Field::PairWith, "");
        let request = AppRequest::PairWith {
            computer: name.trim().to_owned(),
        };
        cards.push(card(
            "\u{E703}",
            "Pair with another computer",
            "Its name, or its address. It has to wait for this one",
            side_by_side((
                TextBox::new()
                    .placeholder_text("Name")
                    .automation_name("Name of the other computer")
                    .automation_id("pair-name")
                    .width(180.0)
                    .text(&name)
                    .on_text_changed(context.callback(|typed: std::rc::Rc<str>| {
                        Message::Typed(Field::PairWith, typed.to_string())
                    })),
                button(context, "Pair", "pair", Message::Tell(request))
                    .is_enabled(!name.trim().is_empty()),
            )),
        ));
        cards.push(card(
            "\u{E823}",
            "Let another computer pair with this one",
            "This one waits for 2 minutes",
            button(
                context,
                "Wait",
                "pair-wait",
                Message::Tell(AppRequest::WaitToPair),
            ),
        ));
        cards
    }

    fn cards_of_a_computer(&self, computer: &Computer, context: &ViewContext<Self>) -> Vec<View> {
        let id = computer.id;
        let mut cards = vec![heading(format!(
            "{}{}",
            computer.name,
            if computer.connected { "" } else { ", off" }
        ))];
        for (permission, glyph, title, about) in CHANGEABLE {
            let is_allowed = computer.may.contains(&permission);
            let change =
                context.callback(move |is_on: bool| Message::Permit(id, permission, is_on));
            cards.push(card(
                glyph,
                title,
                about,
                switch(
                    &format!("{title}: {}", computer.name),
                    &format!("{}-{}", permission.name(), computer.name),
                    is_allowed,
                )
                .is_enabled(self.busy == 0)
                .on_toggled(change),
            ));
        }
        if self.asks_to_remove == Some(id) {
            let remove = Message::Run(vec!["unpair".to_owned(), id.to_string()]);
            cards.push(question(
                &format!("Remove {}?", computer.name),
                "It can then do nothing here any more, until you pair it again.",
                vec![
                    button(context, "Remove", "remove-yes", remove)
                        .style(ButtonStyle::Accent)
                        .into(),
                    button(context, "Keep", "remove-no", Message::AskToRemove(None)).into(),
                ],
            ));
        } else {
            cards.push(card(
                "\u{E74D}",
                format!("Remove {}", computer.name),
                format!("Its key starts with {}", id.start()),
                button(
                    context,
                    "Remove",
                    &format!("remove-{}", computer.name),
                    Message::AskToRemove(Some(id)),
                ),
            ));
        }
        cards
    }
}
