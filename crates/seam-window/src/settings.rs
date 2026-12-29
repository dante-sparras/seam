use std::rc::Rc;

use seam_core::{ComputerId, Destination, KeyCombination, Side};
use seam_ipc::{AppRequest, ConfigChange, CrossingChange};
use windows_reactor::*;

use crate::{
    Field, Message, Page, button,
    cards::{card, heading, page, quiet, side_by_side, switch},
    talk::Heard,
};

const SIDES: [(Side, &str); 4] = [
    (Side::Left, "to the left"),
    (Side::Right, "to the right"),
    (Side::Above, "above"),
    (Side::Below, "below"),
];

fn words(side: Side) -> &'static str {
    let known = SIDES.iter().find(|(each, _)| *each == side);
    known.map_or("", |(_, words)| words)
}

impl Page {
    fn destinations(&self, heard: &Heard) -> Vec<(Destination, String)> {
        let sides = SIDES
            .iter()
            .map(|(side, words)| (Destination::Toward(*side), format!("The computer {words}")));
        let computers = heard.layout.computers.iter();
        let computers =
            computers.map(|(id, placed)| (Destination::Computer(*id), placed.name.to_string()));
        sides.chain(computers).collect()
    }

    pub fn changes_crossing(&mut self, change: &CrossingChange) -> bool {
        let Some(heard) = &mut self.heard else {
            return false;
        };
        let crossing = &mut heard.sharing.crossing;
        let before = crossing.clone();
        let changed = match change.clone() {
            CrossingChange::Delay { milliseconds } => crossing.wait(milliseconds),
            CrossingChange::DoubleTap(is_needed) => {
                crossing.needs_double_tap = is_needed;
                Ok(())
            }
            CrossingChange::LockKey(keys) => {
                let set = crossing.set_lock_key(keys);
                if set.is_ok() {
                    self.drafts.remove(&Field::LockKey);
                }
                set
            }
            CrossingChange::Hotkey { keys, to } => {
                let set = crossing.set_hotkey(keys, to);
                if set.is_ok() {
                    self.drafts.remove(&Field::HotkeyKeys);
                }
                set
            }
            CrossingChange::Clipboard(is_shared) => {
                crossing.shares_clipboard = is_shared;
                Ok(())
            }
        };
        if let Err(problem) = changed {
            self.trouble = Some(problem.to_string());
            return false;
        }
        *crossing != before
    }

    pub fn settings_page(&self, heard: &Heard, context: &ViewContext<Self>) -> View {
        let mut rest = vec![heading("The same on all computers")];
        rest.extend(self.shared_settings(heard, context));
        rest.push(heading(format!("Only on {}", heard.this.name)));
        rest.extend(self.own_settings(heard, context));
        page(
            "Settings",
            "How the mouse crosses, and how Seam behaves on this computer.",
            rest,
        )
    }

    fn field(
        &self,
        field: Field,
        name: &str,
        id: &str,
        now: &str,
        context: &ViewContext<Self>,
    ) -> View {
        TextBox::new()
            .automation_name(name)
            .automation_id(id)
            .placeholder_text("ctrl+alt+right")
            .width(200.0)
            .text(self.draft(field, now))
            .on_text_changed(
                context.callback(move |typed: Rc<str>| Message::Typed(field, typed.to_string())),
            )
            .into()
    }

    fn shared_settings(&self, heard: &Heard, context: &ViewContext<Self>) -> Vec<View> {
        let crossing = &heard.sharing.crossing;
        let delay = context.callback(|typed: Option<f64>| {
            let milliseconds = typed.unwrap_or(0.0).clamp(0.0, 2_000.0) as u16;
            Message::Crossing(CrossingChange::Delay { milliseconds })
        });
        let lock_key = crossing.lock_key.as_ref().map(ToString::to_string);
        let lock_key = lock_key.unwrap_or_default();
        let wanted = self.draft(Field::LockKey, &lock_key);
        let keys = wanted.trim().parse::<KeyCombination>().ok();
        let is_valid = wanted.trim().is_empty() || keys.is_some();
        let mut cards = vec![
            card(
                "\u{E916}",
                "Wait at the edge",
                "Milliseconds before the mouse crosses. 0 crosses at once",
                NumberBox::new()
                    .automation_name("Milliseconds to wait at the edge")
                    .automation_id("delay")
                    .minimum(0.0)
                    .maximum(2_000.0)
                    .small_change(50.0)
                    .value(f64::from(crossing.delay_milliseconds))
                    .on_value_changed(delay),
            ),
            card(
                "\u{E8B0}",
                "Touch the edge twice to cross",
                "Helps when you often reach the edge without wanting to cross",
                switch(
                    "Touch the edge twice to cross",
                    "double-tap",
                    crossing.needs_double_tap,
                )
                .on_toggled(
                    context.callback(|is_on| Message::Crossing(CrossingChange::DoubleTap(is_on))),
                ),
            ),
            card(
                "\u{E77F}",
                "Share the clipboard",
                "Text and pictures come along. What a password manager copies stays",
                switch(
                    "Share the clipboard",
                    "clipboard",
                    crossing.shares_clipboard,
                )
                .on_toggled(
                    context.callback(|is_on| Message::Crossing(CrossingChange::Clipboard(is_on))),
                ),
            ),
            card(
                "\u{E72E}",
                "Key that keeps the mouse where it is",
                "Press it again to let the mouse cross. Leave this empty for none",
                side_by_side((
                    self.field(Field::LockKey, "Lock key", "lock-key", &lock_key, context),
                    button(
                        context,
                        "Save",
                        "save-lock-key",
                        Message::Crossing(CrossingChange::LockKey(keys)),
                    )
                    .is_enabled(is_valid && wanted.trim() != lock_key),
                )),
            ),
        ];
        cards.push(self.new_hotkey(heard, context));
        for hotkey in &crossing.hotkeys {
            let to = match &hotkey.to {
                Destination::Computer(id) => self.known_name(*id),
                Destination::Toward(side) => format!("the computer {}", words(*side)),
            };
            let remove = CrossingChange::Hotkey {
                keys: hotkey.keys.clone(),
                to: None,
            };
            cards.push(card(
                "\u{E765}",
                hotkey.keys.to_string(),
                format!("Crosses to {to}"),
                button(
                    context,
                    "Remove",
                    &format!("remove-hotkey-{}", hotkey.keys),
                    Message::Crossing(remove),
                ),
            ));
        }
        cards
    }

    fn known_name(&self, computer: ComputerId) -> String {
        self.name_of(computer)
    }

    fn new_hotkey(&self, heard: &Heard, context: &ViewContext<Self>) -> View {
        let destinations = self.destinations(heard);
        let keys = self.draft(Field::HotkeyKeys, "");
        let keys = keys.trim().parse::<KeyCombination>().ok();
        let to = self.destination.and_then(|index| destinations.get(index));
        let add = keys.zip(to).map(|(keys, (to, _))| {
            Message::Crossing(CrossingChange::Hotkey {
                keys,
                to: Some(*to),
            })
        });
        let is_ready = add.is_some();
        card(
            "\u{E765}",
            "New hotkey that crosses",
            "Such as ctrl+alt+right",
            side_by_side((
                self.field(
                    Field::HotkeyKeys,
                    "Keys of the new hotkey",
                    "hotkey-keys",
                    "",
                    context,
                ),
                ComboBox::new()
                    .automation_name("Where the new hotkey crosses to")
                    .automation_id("hotkey-to")
                    .items_source(destinations.iter().map(|(_, name)| name.as_str()))
                    .selected_index(self.destination)
                    .on_selection_changed(context.callback(Message::Destination)),
                button(
                    context,
                    "Add",
                    "add-hotkey",
                    add.unwrap_or(Message::Dismiss),
                )
                .is_enabled(is_ready),
            )),
        )
    }

    fn own_settings(&self, heard: &Heard, context: &ViewContext<Self>) -> Vec<View> {
        let this = &heard.this;
        let hotkey = this.stop_hotkey.clone().unwrap_or_default();
        let wanted = self.draft(Field::StopHotkey, &hotkey);
        let keys = wanted.trim().parse::<KeyCombination>().ok();
        let is_new = wanted.trim() != hotkey && keys.is_some();
        let save = keys.map_or(Message::Dismiss, |keys| {
            Message::Tell(AppRequest::ChangeConfig(ConfigChange::StopHotkey(keys)))
        });
        let idle = this.idle_seconds;
        let mut cards = Vec::new();
        for problem in [&this.config_problem, &this.stop_hotkey_problem]
            .into_iter()
            .flatten()
        {
            cards.push(
                InfoBar::new()
                    .severity(InfoBarSeverity::Warning)
                    .title("config.toml")
                    .message(problem)
                    .is_open(true)
                    .is_closable(false)
                    .into(),
            );
        }
        let starts = this.starts_at_sign_in;
        let captures = heard.may_capture;
        cards.extend([
            card(
                "\u{E7E8}",
                "Start Seam when I sign in",
                "Without it, start Seam yourself with: seam start",
                switch("Start Seam when I sign in", "start-at-sign-in", starts).on_toggled(
                    context.callback(move |is_on: bool| {
                        if is_on == starts {
                            return Message::Look;
                        }
                        Message::Tell(AppRequest::ChangeConfig(ConfigChange::StartAtSignIn(is_on)))
                    }),
                ),
            ),
            card(
                "\u{E71A}",
                "Hotkey that stops agents",
                "Press it again to let them back",
                side_by_side((
                    self.field(
                        Field::StopHotkey,
                        "Hotkey that stops agents",
                        "stop-hotkey",
                        &hotkey,
                        context,
                    ),
                    button(context, "Save", "save-stop-hotkey", save).is_enabled(is_new),
                )),
            ),
            card(
                "\u{E823}",
                "Seconds until agents may use the mouse",
                "How long you have to be away from the mouse and keyboard here",
                NumberBox::new()
                    .automation_name("Seconds until agents may use the mouse")
                    .automation_id("idle-seconds")
                    .minimum(1.0)
                    .maximum(3_600.0)
                    .small_change(1.0)
                    .value(idle as f64)
                    .on_value_changed(context.callback(move |typed: Option<f64>| {
                        let seconds = typed.unwrap_or(idle as f64).clamp(1.0, 3_600.0) as u64;
                        if seconds == idle {
                            return Message::Look;
                        }
                        Message::Tell(AppRequest::ChangeConfig(ConfigChange::IdleSeconds(seconds)))
                    })),
            ),
        ]);
        let is_main = heard.layout.main == Some(this.id);
        if is_main {
            cards.push(card(
                "\u{E7EF}",
                "Cross also from programs that run as administrator",
                "Seam's service then takes over the mouse and keyboard. An administrator has to approve it",
                switch(
                    "Cross also from programs that run as administrator",
                    "administrator-programs",
                    captures,
                )
                .is_enabled(self.busy == 0)
                .on_toggled(context.callback(Message::Capture)),
            ));
        } else {
            cards.push(quiet("").into());
        }
        cards
    }
}
