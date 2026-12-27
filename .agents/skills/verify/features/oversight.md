# oversight

The person at a computer sees when an agent controls it, stops every agent with one hotkey, and can read what agents did.

- Code: [oversight.rs](../../../../crates/seam-app/src/oversight.rs), [log.rs](../../../../crates/seam-app/src/log.rs), [sign](../../../../crates/seam-sign/src/lib.rs), [seam log](../../../../crates/seam-cli/src/log.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-oversight.ps1`

## Sub-features

- A red sign at the top of the primary monitor says how to stop agents, and names the ones that control the computer. It stays for 3 seconds after the last action.
- Ctrl+Alt+Shift+Esc stops every agent at once, also in the middle of something. They can neither look nor act until the person presses it again, also after a restart.
- `[agents] stop_hotkey` in `config.toml` changes the hotkey, within 2 seconds. It needs at least two of ctrl, alt, shift and win, and a letter or a named key. When the new hotkey cannot be used, the old one keeps working.
- `seam status` says whether agents may work, and whether the hotkey works.
- `seam log` shows the last things agents did, with the agent, its computer, the time and the result. An action is written down before it starts, so one that never ended shows as `started`, and one whose agent stopped waiting as `given up`.

## How to get to it (user POV)

Let an agent on a paired computer click something, and look at the top of the screen. Press the hotkey. Then run `seam log`.

## Driving it with PowerShell

The driver checks the status and the empty log. In CI it also lets an agent act, looks for the sign, presses the hotkey while an agent waits, restarts the app, and presses the hotkey again. It keeps a picture of the sign as `target/sign.png`.

## Gotchas

- The sign shows for control, not for looking.
- The log never has what an agent typed, which keys it pressed, what it searched for, or the text of an error, because an error can quote any of those.
- When the log cannot be written, agents can do nothing.
- While agents are stopped, the log gets one refusal from each computer, so that a busy agent cannot push older actions out of it. It keeps at least the last 5 MB.
- Agents cannot press the stop hotkey through Seam. A program that already runs as the person can still press it.
- Whether the person is active is not something an agent does. Computers that may see this one still learn it while agents are stopped, and it is not logged.
- Another program can already use the hotkey. `seam status` says so, and the sign then does not mention one. A mistake in `config.toml` leaves the hotkey as it was, or as the usual one after a start.
- Two copies of Seam on one computer need different hotkeys.
