# window

The person arranges their computers, pairs them, decides what each may do, and watches agents in one window that looks like the Windows Settings app.

- Code: [seam-window](../../../../crates/seam-window/src/main.rs), [layout.rs](../../../../crates/seam-window/src/layout.rs), [computers.rs](../../../../crates/seam-window/src/computers.rs), [agents.rs](../../../../crates/seam-window/src/agents.rs), [settings.rs](../../../../crates/seam-window/src/settings.rs), [nameplate.rs](../../../../crates/seam-sign/src/nameplate.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-window.ps1`

## Sub-features

- **Layout:** drag a computer, or move it with the arrow keys. It snaps to the others, and Undo takes the change back. A click or Enter shows the computer's name on its real monitors. Below are the switch for sharing, the main computer, and the switch that leaves a computer out. After the first pairing it asks which computer is the main one.
- **Computers:** pair by name or address, or wait for another computer, and compare the code. Switches change what each computer may do here. Each change needs an administrator and Seam's own question. When the answer is no, the switch goes back.
- **Agents:** who works here now, what they did, a button that stops them here, and one that stops them on all computers.
- **Settings:** how the mouse crosses, the same on all computers, and the stop hotkey, the idle time and starting at sign-in for this computer. Comments in `config.toml` stay.
- A paired computer's agents can see the window in a screenshot, but cannot read its elements, click or type in it.

## How to get to it (user POV)

Click the icon in the tray, or run `seam window`.

## Driving it with PowerShell

The driver runs in CI only, because the window would open on the screen of the person. It presses buttons and switches through UI Automation, as a screen reader does, and drags with real mouse movement. It saves a picture of every page in `target/window`, which CI keeps as `agents-at-work`.

## Gotchas

- The window is a program of its own. Closing it stops nothing, and it shows that Seam is not running when the app ends.
- A second start brings the open window to the front.
- It asks the app for news every 0.7 seconds, so a change from another computer shows a moment later.
- What a program without Seam does on this computer is not limited. The rule for agents holds for those that come through Seam.
