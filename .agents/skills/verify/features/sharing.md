# sharing

The person moves one mouse and keyboard from computer to computer by pushing the pointer past the edge where they touch.

- Code: [main_side.rs](../../../../crates/seam-share/src/main_side.rs), [other_side.rs](../../../../crates/seam-share/src/other_side.rs), [capture.rs](../../../../crates/seam-share/src/capture.rs), [windows_input.rs](../../../../crates/seam-share/src/windows_input.rs), [sharing.rs](../../../../crates/seam-app/src/sharing.rs), [clipboard.rs](../../../../crates/seam-app/src/clipboard.rs), [seam-clipboard](../../../../crates/seam-clipboard/src/win32.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-sharing.ps1`

## Sub-features

- `seam sharing on` turns it on for all computers, and `off` turns it off. It starts off. It refuses while Synergy, Deskflow or Input Leap shares the mouse there, and `seam sharing` says so.
- The mouse of the main computer crosses where another computer touches in `seam layout`, at the same height on the desk, and back. It keeps its speed on the desk, whatever the resolution.
- Only a computer that allowed it takes the mouse: `seam allow <main computer> share`. Taking that away brings the mouse home at once.
- Clicks, the wheel and keys go to the computer that has the pointer. With the same keyboard layout on both, keys arrive as they are. With another one, they arrive as the character they type.
- Nothing crosses while a button is held, or while a program holds or hides the pointer, as games and 3D views do.
- `seam computers` says which computer has the shared pointer. The person counts as active there, so agents can use the real mouse of the main computer meanwhile.
- Text and pictures that were copied go along when the pointer crosses, in both directions. What a program marks as secret, as password managers do, stays. `seam crossing clipboard off` keeps all of it apart.
- The stop hotkey stops agents on the computer that has the pointer.
- With Seam's service installed on both, it also works in programs that run as administrator. The main computer needs an approval for that: `seam sharing on --administrator-programs`. `seam sharing` says when it does not work.
- When the other computer is lost, the pointer comes home to the middle, and no key stays down.

## How to get to it (user POV)

Pair two computers, choose the main one and arrange them with `seam layout`, run `seam allow <main computer> share` on the other, and turn it on with `seam sharing on`.

## Driving it with PowerShell

The driver crosses for real, so that part runs in CI only. Both copies are on one computer and share its one pointer. That proves the way of a click from the mouse to the other side, but not two different screens or keyboard layouts. It also measures how fast the pointer follows.

## Gotchas

- Without the service, nothing crosses while a program that runs as administrator is in front, and the pointer comes home when one comes to the front.
- What was copied before Seam started, files, and formatting such as bold text stay where they are. Text may be up to 16 MB, and a picture up to 64 MB as PNG.
- The login screen, the lock screen and administrator prompts are out of reach. When the other computer shows one, the pointer comes home.
- The other computer can be silent for up to 9 seconds before it counts as lost.
- Its own mouse and keyboard keep working on the other computer, and never leave it.
