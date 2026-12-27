# screenshot

A person or an agent saves a picture of a paired computer's screen, and can use positions in it as positions to click.

- Code: [screenshot.rs](../../../../crates/seam-cli/src/screenshot.rs), [capture.rs](../../../../crates/seam-screen/src/capture.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-screenshot.ps1`

## Sub-features

- `seam screenshot --on <computer>` saves the primary monitor as a PNG in the current folder, and says which monitor it is and its size. `--to <file>` saves it elsewhere, and replaces a file that is there.
- `--monitor <number>` picks another monitor. The answer to `--json` lists them all, with their size and place.
- It needs the `see` permission on the other computer, and the agent's name from `--agent` or `SEAM_AGENT`, which the other computer logs.

## How to get to it (user POV)

Pair two computers and allow `see` on the one to look at. On the other, run `seam screenshot --on <the first> --agent <your name>`.

## Driving it with PowerShell

The driver pairs a desktop with a laptop, and checks that nothing is saved without permission. An administrator, as in CI, then allows it, puts a small window at a known position and checks its corners in the picture to the pixel. CI repeats that at 150% scaling.

As a normal user the driver stops after the refusal, because allowing needs an administrator. The Rust tests in `crates/seam-screen` still take a picture of every monitor, and keep it in memory.

## Gotchas

- The pointer is not in the picture.
- Monitor numbers change when monitors are plugged in or the primary one changes. Compare `left` and `top` to notice.
- Protected video shows as black.
- The lock screen, the login screen and administrator prompts give an error, not a picture.
- A driver that changes the display belongs in CI only.
