#![allow(unsafe_code)]

use seam_core::{Key, KeyCombination, Modifier};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, HKL, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN, VK_MENU, VK_NEXT, VK_PAUSE, VK_PRIOR,
    VK_RETURN, VK_RIGHT, VK_SCROLL, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP, VkKeyScanExW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const SHIFT: u16 = 1;
const CTRL: u16 = 2;
const ALT: u16 = 4;

pub fn in_order_of_pressing(keys: &KeyCombination) -> Result<Vec<VIRTUAL_KEY>, String> {
    let mut modifiers = keys.modifiers.clone();
    let key = match keys.key {
        Key::Character(character) => {
            let (key, needed) = key_of(character)?;
            modifiers.extend(needed);
            key
        }
        Key::Function(number) => VIRTUAL_KEY(VK_F1.0 + u16::from(number) - 1),
        Key::Return => VK_RETURN,
        Key::Tab => VK_TAB,
        Key::Escape => VK_ESCAPE,
        Key::Space => VK_SPACE,
        Key::Backspace => VK_BACK,
        Key::Delete => VK_DELETE,
        Key::Insert => VK_INSERT,
        Key::Home => VK_HOME,
        Key::End => VK_END,
        Key::PageUp => VK_PRIOR,
        Key::PageDown => VK_NEXT,
        Key::Up => VK_UP,
        Key::Down => VK_DOWN,
        Key::Left => VK_LEFT,
        Key::Right => VK_RIGHT,
        Key::Win => VK_LWIN,
        Key::ScrollLock => VK_SCROLL,
        Key::Pause => VK_PAUSE,
    };
    modifiers.sort_unstable();
    modifiers.dedup();
    let modifiers = modifiers.into_iter().map(|modifier| match modifier {
        Modifier::Ctrl => VK_CONTROL,
        Modifier::Alt => VK_MENU,
        Modifier::Shift => VK_SHIFT,
        Modifier::Win => VK_LWIN,
    });
    Ok(modifiers.chain([key]).collect())
}

pub fn virtual_key_of(keys: &KeyCombination) -> Result<u16, String> {
    let keys = in_order_of_pressing(keys)?;
    keys.last()
        .map(|key| key.0)
        .ok_or_else(|| "there is no key in it".to_owned())
}

pub fn are_the_same_keys(one: &KeyCombination, other: &KeyCombination) -> bool {
    match (in_order_of_pressing(one), in_order_of_pressing(other)) {
        (Ok(one), Ok(other)) => one == other,
        _ => false,
    }
}

pub fn is_extended(key: VIRTUAL_KEY) -> bool {
    [
        VK_INSERT, VK_DELETE, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_UP, VK_DOWN, VK_LEFT,
        VK_RIGHT, VK_LWIN,
    ]
    .contains(&key)
}

fn layout_of_the_focused_window() -> HKL {
    let thread = unsafe { GetWindowThreadProcessId(GetForegroundWindow(), None) };
    unsafe { GetKeyboardLayout(thread) }
}

fn key_of(character: char) -> Result<(VIRTUAL_KEY, Vec<Modifier>), String> {
    let missing = || format!("the keyboard layout of that window has no key for {character}");
    let lower = character.to_lowercase().next().unwrap_or(character);
    let unit = u16::try_from(u32::from(lower)).map_err(|_| missing())?;
    let found = unsafe { VkKeyScanExW(unit, layout_of_the_focused_window()) };
    if found == -1 {
        return Err(missing());
    }
    let [key, needed] = found.to_le_bytes();
    let needed = [
        (SHIFT, Modifier::Shift),
        (CTRL, Modifier::Ctrl),
        (ALT, Modifier::Alt),
    ]
    .into_iter()
    .filter(|(bit, _)| u16::from(needed) & bit != 0)
    .map(|(_, modifier)| modifier)
    .collect();
    Ok((VIRTUAL_KEY(key.into()), needed))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn pressed(written: &str) -> Vec<VIRTUAL_KEY> {
        in_order_of_pressing(&written.parse().unwrap()).unwrap()
    }

    #[test]
    fn modifiers_come_before_the_key() {
        assert_eq!(
            pressed("shift+ctrl+s"),
            [VK_CONTROL, VK_SHIFT, VIRTUAL_KEY(b'S'.into())]
        );
        assert_eq!(pressed("S"), [VIRTUAL_KEY(b'S'.into())]);
        assert_eq!(pressed("alt+f4"), [VK_MENU, VIRTUAL_KEY(VK_F1.0 + 3)]);
        assert_eq!(pressed("win"), [VK_LWIN]);
    }

    #[test]
    fn the_same_keys_can_be_written_in_several_ways() {
        let same = |one: &str, other: &str| {
            are_the_same_keys(&one.parse().unwrap(), &other.parse().unwrap())
        };
        assert!(same("ctrl+alt+shift+escape", "Shift+Control+Alt+Esc"));
        assert!(same("ctrl+alt+S", "alt+ctrl+s"));
        assert!(!same("ctrl+alt+shift+escape", "ctrl+alt+escape"));
    }
}
