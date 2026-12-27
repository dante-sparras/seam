# control

An agent reads, clicks and types in the windows of a paired computer, while the person there keeps their pointer and focus.

- Code: [CLI](../../../../crates/seam-cli/src/control.rs), [background.rs](../../../../crates/seam-control/src/background.rs), [cua_driver.rs](../../../../crates/seam-control/src/cua_driver.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-control.ps1`

## Sub-features

- `seam windows --on <computer>` lists windows with their ids. It needs `see`.
- `seam elements --on <computer> --window <id>` shows the buttons, fields and other elements, with an id for each. `--find <text>` narrows them down. It needs `see`.
- `seam click` clicks an `--element`, or a position `--at X,Y` in a picture from `seam screenshot`.
- `seam type` types into an `--element` or a `--window`. Without a text it reads standard input, which keeps the text out of the command line.
- `seam press` presses one key, and `seam scroll` scrolls, in an `--element` or a `--window`. These four need `control`.
- `--agent <name>`, or `SEAM_AGENT`, names the agent's cursor. One of them is required, because two agents with one name would disturb each other.

## How to get to it (user POV)

Pair two computers and allow `see` and `control` on the one to work on. On the other, run `seam windows --on <the first>`, then `seam elements`, then `seam click`.

## Driving it with PowerShell

As a normal user the driver only checks that nothing works without permission. An administrator, as in CI, then lets two agents work in two windows while a third window has the focus. It checks that the text, clicks, keys and scrolling arrived, and watches the pointer and the focus the whole time. CI also lets both agents work at once, repeats a round at 150% scaling, and keeps a picture as `target/agents-at-work.png`. No check reads the name at the cursor, so look at that picture after a change to it.

To try it against real windows without an administrator, run `scripts/fetch-cua-driver.ps1 -To target/debug/cua-driver`, then `cargo test -p seam-control -- --ignored`. It opens two small windows for a few seconds.

## Gotchas

- Scrolling a `--window` often does nothing, because the message reaches the window and not the list in it. Scroll the list's `--element`.
- An action that takes longer than 12 seconds is stopped, and the agent's element ids are gone.
- Element ids are good until the same agent reads the same window again.
- An agent's name shows at its cursor for 2 seconds when the cursor appears, and when the pointer is over it.
- "Sent" means that Windows took the action, not that the program reacted.
- Key combinations, and windows that ignore background input, are refused.
- Windows that run as administrator cannot be controlled yet.
- `cua-driver.json` pins the version and its hash. `scripts/fetch-cua-driver.ps1` puts it beside the programs.
