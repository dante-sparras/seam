use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{ComputerId, Key, KeyCombination, Modifier, Side};

const LONGEST_DELAY: u16 = 2_000;
const MOST_HOTKEYS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Destination {
    Computer(ComputerId),
    Toward(Side),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossingHotkey {
    pub keys: KeyCombination,
    pub to: Destination,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossingSettings {
    pub delay_milliseconds: u16,
    pub needs_double_tap: bool,
    pub lock_key: Option<KeyCombination>,
    pub hotkeys: Vec<CrossingHotkey>,
    pub shares_clipboard: bool,
}

#[derive(Clone, Debug, Error, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrossingError {
    #[error("a delay is at most {LONGEST_DELAY} milliseconds")]
    TooLong,
    #[error("a hotkey needs at least one of ctrl, alt and win, or a function key")]
    TooPlain,
    #[error("a key that is needed for typing cannot keep the mouse where it is")]
    LockTooPlain,
    #[error("there are already {MOST_HOTKEYS} hotkeys")]
    TooMany,
}

impl Default for CrossingSettings {
    fn default() -> Self {
        Self {
            delay_milliseconds: 0,
            needs_double_tap: false,
            lock_key: "scrolllock".parse().ok(),
            hotkeys: Vec::new(),
            shares_clipboard: true,
        }
    }
}

impl CrossingSettings {
    pub fn wait(&mut self, milliseconds: u16) -> Result<(), CrossingError> {
        if milliseconds > LONGEST_DELAY {
            return Err(CrossingError::TooLong);
        }
        self.delay_milliseconds = milliseconds;
        Ok(())
    }

    pub fn set_lock_key(&mut self, keys: Option<KeyCombination>) -> Result<(), CrossingError> {
        if !keys.as_ref().is_none_or(is_fine_as_a_lock) {
            return Err(CrossingError::LockTooPlain);
        }
        self.lock_key = keys;
        Ok(())
    }

    pub fn set_hotkey(
        &mut self,
        keys: KeyCombination,
        to: Option<Destination>,
    ) -> Result<(), CrossingError> {
        self.hotkeys.retain(|hotkey| !hotkey.keys.is_same_as(&keys));
        let Some(to) = to else {
            return Ok(());
        };
        if !is_hard_to_press_by_accident(&keys) {
            return Err(CrossingError::TooPlain);
        }
        if self.hotkeys.len() >= MOST_HOTKEYS {
            return Err(CrossingError::TooMany);
        }
        self.hotkeys.push(CrossingHotkey { keys, to });
        Ok(())
    }

    pub fn is_sound(&self) -> bool {
        let are_hotkeys_fine = self
            .hotkeys
            .iter()
            .all(|hotkey| is_hard_to_press_by_accident(&hotkey.keys));
        self.delay_milliseconds <= LONGEST_DELAY
            && self.hotkeys.len() <= MOST_HOTKEYS
            && are_hotkeys_fine
            && self.lock_key.as_ref().is_none_or(is_fine_as_a_lock)
    }
}

fn is_fine_as_a_lock(keys: &KeyCombination) -> bool {
    let is_hardly_used = matches!(keys.key, Key::ScrollLock | Key::Pause | Key::Insert);
    is_hardly_used || is_hard_to_press_by_accident(keys)
}

fn is_hard_to_press_by_accident(keys: &KeyCombination) -> bool {
    let is_function_key = matches!(keys.key, Key::Function(_));
    let is_strong = |modifier: &Modifier| *modifier != Modifier::Shift;
    is_function_key || keys.modifiers.iter().any(is_strong)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn keys(written: &str) -> KeyCombination {
        written.parse().unwrap()
    }

    #[test]
    fn it_crosses_at_once_and_has_no_hotkeys_until_the_person_wants_them() {
        let usual = CrossingSettings::default();

        assert_eq!(
            (usual.delay_milliseconds, usual.needs_double_tap),
            (0, false)
        );
        assert_eq!(usual.lock_key.as_ref().unwrap().to_string(), "scrolllock");
        assert!(usual.hotkeys.is_empty() && usual.shares_clipboard && usual.is_sound());
    }

    #[test]
    fn a_hotkey_is_replaced_and_removed_however_it_is_written() {
        let mut settings = CrossingSettings::default();
        let (left, right) = (
            Destination::Toward(Side::Left),
            Destination::Toward(Side::Right),
        );
        settings.set_hotkey(keys("ctrl+alt+a"), Some(left)).unwrap();
        settings
            .set_hotkey(keys("Alt+Control+A"), Some(right))
            .unwrap();
        assert_eq!(settings.hotkeys.len(), 1);
        assert_eq!(settings.hotkeys[0].to, right);

        settings.set_hotkey(keys("ctrl+alt+a"), None).unwrap();
        assert!(settings.hotkeys.is_empty());
    }

    #[test]
    fn keys_that_are_needed_for_typing_are_refused() {
        let mut settings = CrossingSettings::default();
        for plain in ["a", "shift+a", "return"] {
            let refused = settings.set_hotkey(keys(plain), Some(Destination::Toward(Side::Left)));
            assert_eq!(refused, Err(CrossingError::TooPlain), "{plain}");
        }
        assert_eq!(settings.wait(2_001), Err(CrossingError::TooLong));

        let locks = settings.set_lock_key(Some(keys("e")));
        assert_eq!(locks, Err(CrossingError::LockTooPlain));
        settings.lock_key = Some(keys("e"));
        assert!(!settings.is_sound());
        settings.set_lock_key(Some(keys("ctrl+pause"))).unwrap();
        assert!(settings.is_sound());
    }
}
