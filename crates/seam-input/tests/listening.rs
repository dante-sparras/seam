#![allow(clippy::unwrap_used, unsafe_code)]

use std::{thread::sleep, time::Duration};

use seam_core::USUAL_IDLE_TIME;
use seam_input::{MARK_OF_AN_AGENT, PersonWatch};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_MOVE,
    MOUSEINPUT, SendInput, VK_F24,
};

const LONG_ENOUGH_TO_BE_IDLE: Duration = Duration::from_millis(3_500);
const TIME_TO_ARRIVE: Duration = Duration::from_millis(500);

fn stay_in_place(mark: usize) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: MOUSEEVENTF_MOVE,
                dwExtraInfo: mark,
                ..Default::default()
            },
        },
    }
}

fn release_a_key_nobody_has(mark: usize) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_F24,
                dwFlags: KEYEVENTF_KEYUP,
                dwExtraInfo: mark,
                ..Default::default()
            },
        },
    }
}

fn send(input: INPUT) {
    assert_eq!(unsafe { SendInput(&[input], size_of::<INPUT>() as i32) }, 1);
    sleep(TIME_TO_ARRIVE);
}

#[test]
#[ignore = "sends input, and needs a computer that nobody is using"]
fn only_input_without_the_mark_of_an_agent_is_the_person() {
    let watch = PersonWatch::start().unwrap();
    for input in [stay_in_place, release_a_key_nobody_has] {
        sleep(LONG_ENOUGH_TO_BE_IDLE);
        assert!(
            !watch.presence(USUAL_IDLE_TIME).is_active(),
            "active before any input"
        );

        send(input(MARK_OF_AN_AGENT as usize));
        assert!(
            !watch.presence(USUAL_IDLE_TIME).is_active(),
            "active after an agent"
        );

        send(input(0));
        assert!(
            watch.presence(USUAL_IDLE_TIME).is_active(),
            "idle after the person"
        );
    }
}
