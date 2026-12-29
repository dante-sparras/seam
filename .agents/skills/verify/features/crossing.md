# crossing

The person decides how the shared pointer crosses, once for all computers.

- Code: [crossing.rs](../../../../crates/seam-core/src/crossing.rs), [gate.rs](../../../../crates/seam-share/src/gate.rs), [main_side.rs](../../../../crates/seam-share/src/main_side.rs), [CLI](../../../../crates/seam-cli/src/crossing.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-crossing.ps1`

## Sub-features

- `seam crossing` shows the settings. `--json` gives them as JSON.
- `seam crossing delay <milliseconds>` makes the pointer wait at the edge, for up to 2 seconds. `double-tap on` makes it cross only when it touches the edge twice within half a second. Both are off at first.
- `seam crossing lock-key <keys>` chooses the key that keeps the pointer on its computer until it is pressed again. It is Scroll Lock at first, and `none` turns it off.
- `seam crossing hotkey <keys> <where>` crosses to a computer by name, or to the one at the `left`, `right`, `up` or `down`. `none` removes the hotkey. There are none at first.
- `seam crossing clipboard off` keeps the clipboard of each computer apart.
- A change on one computer reaches the others at once, or when they connect again. The latest change wins.

## How to get to it (user POV)

Pair two computers and run `seam crossing` on both.

## Driving it with PowerShell

The driver changes every setting from both sides and checks that both show the same. [The driver of sharing](sharing.md) presses the hotkeys and the lock key and waits at the edge for real, in CI only.

## Gotchas

- Hotkeys and the lock key work on the keyboard of the main computer.
- A hotkey crosses to the middle of the first monitor. It does nothing while a mouse button is held.
- A hotkey crosses also while the pointer is locked or held by a program, because the person asked for it.
- The other computer never sees the keys of a hotkey, only the modifiers that are held.
