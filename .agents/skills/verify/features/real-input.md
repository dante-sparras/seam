# real-input

An agent uses the real mouse and keyboard of a paired computer, but only while the person there is idle.

- Code: [CLI](../../../../crates/seam-cli/src/real.rs), [rules](../../../../crates/seam-input/src/real.rs), [plan](../../../../crates/seam-input/src/plan.rs), [Windows input](../../../../crates/seam-input/src/hands.rs), [config](../../../../crates/seam-app/src/config.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-real-input.ps1`

## Sub-features

- `seam real click` and `seam real scroll` move the real pointer to `--at X,Y`, a position in a picture from `seam screenshot`.
- `seam real type` types into whatever has the focus. Without a text it reads standard input.
- `seam real press` presses a key or a combination, such as `ctrl+shift+s` or `alt+tab`.
- When the person is active it fails with `user is active`. `--wait <seconds>` waits for them to be idle instead, for at most 60 seconds.
- The person stops it by touching anything.
- `[agents] idle_seconds` in `config.toml`, in `%LOCALAPPDATA%\Seam\<instance>`, says how long the person has to be idle. It is 3 until they change it.

All of it needs `control`.

## How to get to it (user POV)

Pair two computers and allow `control` on the one to work on. On the other, run `seam real press --on <the first> win`.

## Driving it with PowerShell

The driver only checks the refusal, except in CI, because it takes over the mouse and keyboard. There it types, clicks, scrolls and presses combinations in a test window, touches the mouse in the middle of a long text, stops an agent that is waiting, and repeats a click at 150% scaling.

The rules are also tested without a real mouse or keyboard, in `crates/seam-input/src/real.rs`.

## Gotchas

- A text is sent 8 characters at a time, and a click or combination as one unit. The person stops it between units, so nothing stays held down.
- When the person takes over, or the focus moves to another window, part of a text may have been typed. The answer says so.
- A slow program can go on showing letters for a moment after the agent has stopped, because Windows had already handed them over.
- When the agent's computer drops off the network, the other one can go on for up to 9 seconds.
- Neither real input nor background control can answer Seam's own question about permissions.
- Windows that run as administrator, the lock screen and administrator prompts are refused.
- Ctrl+Alt+Delete is refused, and Windows ignores Win+L from a program.
- The pointer stays where the agent put it.
