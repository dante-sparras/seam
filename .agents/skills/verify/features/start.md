# start

Seam runs without anyone thinking of it: it starts at sign-in, sits in the tray, and goes on when the terminal that started it closes.

- Code: [start.rs](../../../../crates/seam-cli/src/start.rs), [detached.rs](../../../../crates/seam-cli/src/detached.rs), [sign_in.rs](../../../../crates/seam-app/src/sign_in.rs), [tray](../../../../crates/seam-tray/src/lib.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-start.ps1`

## Sub-features

- `seam start` starts the app and says when it runs, or why it does not. The app goes on when the terminal or agent that started it ends. Options after `--` go to `seam-app`.
- The person's own copy starts when they sign in to Windows. `[app] start_at_sign_in = false` in `config.toml` turns that off, within 2 seconds, or at the next sign-in when Seam is not running. It starts there with the options it was last started with. A copy with another instance name does so only with `true`.
- `seam status` says how it starts, and why the last start failed when it is not running.
- A blue icon in the tray shows that Seam runs. It is red while agents are stopped. A click opens the window. Its menu opens the window, turns sharing on and off, stops agents, lets them back, and quits Seam. A copy with another instance name shows one only with `--tray-icon`.
- Quitting tells the other computers at once.

## How to get to it (user POV)

Run `seam start`, and look in the tray. Windows can hide new icons behind the arrow. Sign out and in again.

## Driving it with PowerShell

The driver starts a copy from a terminal and ends everything that belongs to that terminal. It checks the reason when the port is taken, the registration at sign-in, the icon, and that another computer notices the end at once. In CI it also uses the menu of the icon, by sending keys to it, because Windows does not give it the keyboard without a real click. It does not sign out and in.

## Gotchas

- The app has no window of its own. Started by hand in a terminal, it still writes its errors there, but the terminal does not wait for it.
- Task Manager's "Startup apps" can also turn it off. Seam does not change that choice, and `seam status` does not know of it.
- When it fails at sign-in, nothing shows it on the screen. `seam status` tells the reason.
- `seam start` needs the desktop of the signed-in person. Over SSH, or in a terminal of another account, it refuses and says so.
