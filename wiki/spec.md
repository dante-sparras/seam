# v1 spec

Seam replaces Synergy for daily use on Windows 11, and lets agents see and control the same computers. The [glossary](GLOSSARY.md) defines the terms.

So far `seam status`, pairing, the connection between paired computers, permissions, screenshots, background control, real input, the list of computers, the sign, stop hotkey and log, and the MCP server are built. When code and this page disagree about a finished milestone, the code is right and this page needs fixing.

## Scope

| In v1 | Not in v1 |
| --- | --- |
| Windows 11, any number of computers | macOS and Linux, though the network protocol must not assume Windows |
| Crossing, and text and image clipboard | File dragging, audio, phones |
| Agents seeing and controlling computers | Running commands or transferring files for agents |
| Login screen, lock screen and UAC | Signing in, or storing passwords ([0007](adr/0007-no-sign-in-feature.md)) |
| A window with a tray icon, and a config file | Arranging the monitors of one computer, which Windows does |

Seam uses no account, cloud service or telemetry. cua-driver sends telemetry by default, so Seam turns it off in the copy it runs.

## Sharing the mouse and keyboard

Sharing behaves like Synergy. Where this page is silent, match Synergy, using the [Deskflow documentation](https://github.com/deskflow/deskflow/blob/master/docs/Configuration.md) as the description of its behavior. Its code is GPL and must not be copied ([0005](adr/0005-mit-licensed-with-no-gpl-code.md)).

- **Main computer:** the person chooses one computer whose mouse and keyboard are shared. The others keep their own mouse and keyboard, which work only there. When the main computer is off or away, no other one takes over by itself, but the person can choose another on any computer.
- **Approval:** each computer asks once before the mouse and keyboard of a main computer may cross to it ([0009](adr/0009-the-shared-mouse-and-keyboard-need-their-own-permission.md)). Moving computers in the layout needs no approval.
- **Layout:** one arrangement for all computers. It can be changed on any of them and reaches the others. When two were changed while they were not connected, the latest change wins. Computers always touch another one, without gaps or overlaps. A newly paired computer is placed to the right of the others, and the first pairing asks which computer is the main one.
- **Left out:** a switch per computer keeps the shared pointer from crossing to it. Agents can still use it.
- **Edges:** crossing happens as soon as the pointer reaches a part of an edge where another computer touches. A delay or a double tap can be set, and both are off by default.
- **Lock:** Scroll Lock on the main computer keeps the shared pointer on its current computer until pressed again. Another key can be chosen. The shared pointer also never crosses while a program holds the pointer in its window, as games and 3D views do.
- **Programs run as administrator:** the shared pointer and keyboard work in them, and can cross while one is in front. The service makes that possible, only for the person's own input.
- **On and off:** one switch turns sharing on, and it starts off. It does not turn on while Synergy shares the mouse, and says why.
- **Keys:** a key arrives as the character it types on the main computer's keyboard layout. Shortcuts keep their modifiers.
- **Clipboard:** text and images follow the shared pointer when it crosses, except what a password manager marks as secret. It is part of what the person approves, is on by default, and can be turned off.
- **Hotkeys:** hotkeys can cross to a named computer or in a direction. None is set by default.
- **Lost connection:** a computer that stays silent for 9 seconds counts as gone. Held keys are released on both sides, and the shared pointer returns to the middle of the main computer.

## The window

Seam starts when the person signs in, sits in the tray, and keeps running when its window is closed. The window looks like a Windows 11 app and follows the person's light or dark mode and accent color. It has these pages:

- **Layout:** every computer as one block that shows its monitors at their real physical size, or by resolution and scaling when a monitor does not report its size. The person drags the blocks, which snap to each other, and chooses the main computer. The switch for sharing is here and in the tray. A change applies when the block is dropped, and can be undone. Clicking a block shows the computer's name on its real monitors. Computers that are off are grey.
- **Computers:** pair and remove computers, and see and change what each may do here. Changing that still needs an administrator and Seam's own question.
- **Agents:** who is working now, a button that stops them here, one that stops them on all computers, and the log. Letting agents back in is done on each computer.
- **Settings:** the crossing delay and hotkeys, sharing the clipboard, the stop hotkey, the idle time, and starting at sign-in. See [Config](#config) for where each is kept.

The window is a program of its own, so that a crash in it stops neither the shared pointer nor agents. Agents that go through Seam can see the window, but never click or type in it.

## Agents

### What they can do

An agent names the computer it means in every command. It can:

1. List the computers, and see which one has the shared pointer and where the person is active. A computer tells this only to those that may see it.
2. Take a screenshot of one monitor, with one pixel for each pixel of the monitor. A position in the picture is the position to click on that monitor, whatever its scaling. Monitors are numbered from 1, with the primary one first and the rest from left to right.
3. Read the UI elements of a window.
4. Click, type, scroll and press keys.
5. Move the shared pointer to a computer.

The CLI is the main interface, with JSON output on every command. An MCP server, `seam mcp`, offers the same commands and returns screenshots as images. It shrinks them to what models see in full, and turns a position in such a picture into the right one on the monitor. Text to type can come from standard input.

### Working at the same time as the person

- Background actions are the default. The person and several agents can work at once, on different computers or on the same one.
- Each agent has its own named agent cursor. An agent has to give a name.
- Some actions need real input, such as key combinations, covered windows and some browser clicks. Real input waits until the person has been idle on that computer for 3 seconds, or fails with a `user is active` error. The idle time is configurable. Real input also stops as soon as the person touches anything, or the permission is taken away. Failed input is never queued, because it could land on a changed screen.
- Moving the shared pointer follows the same idle rule.

### Permissions

- The controlled computer decides, for each paired computer: see, control, and reach the secure desktop. All three start off.
- Changing a permission needs an administrator's approval on the controlled computer. Permissions are stored outside the config file, in a part of the registry that only administrators can change. `seam allow` and `seam deny` ask for the approval, and a change applies at once.
- After the Windows prompt, `seam allow` asks its own question, which names the computer, the permissions and the start of the computer's key. The Windows prompt cannot show those, and neither a normal program nor an agent can answer the question. It warns when Windows gives programs administrator rights without asking, because `control` then means everything.
- A refusal says which permission is missing, on which computer, and what to run there.
- Once allowed, an agent is not asked again for each action.
- Any program running as the signed-in user on an allowed computer can act as an agent ([0006](adr/0006-each-computer-grants-permissions-and-agent-names-prove-nothing.md)).
- A visible sign shows while an agent is in control. The stop hotkey, Ctrl+Alt+Shift+Esc until the person changes it, ends all agents at once on the computer that has the shared pointer. They can neither look nor act until the person presses it again. Computers that may see this one still learn whether the person is active.
- A log records each action with its agent, computer and time. It never records typed text, and agents can do nothing when it cannot be written.

## Pairing and network

Two computers are paired once by comparing a short code on both screens. After that they connect directly over an encrypted connection and check each other's identity every time. They find each other on the local network, or connect to a typed address, such as one on a VPN. If the codes differ on the two screens, someone is in between, and the person says no.

Unpairing a computer closes its connection at once, without approval. An administrator then approves taking away its permissions, so that pairing it again starts from nothing. Without that approval the computer stays cut off, and the person is told how to take them away later.

A computer waits to be paired only while the person asks it to, for at most two minutes.

## Config

What belongs to one computer is in `config.toml` in `%LOCALAPPDATA%\Seam\<instance>`: the stop hotkey, the idle time and starting at sign-in. It is reloaded when it is saved. A mistake in it is reported, not guessed around. Seam keeps comments and formatting when it changes a value itself.

```toml
[agents]
idle_seconds = 3
```

What is the same on all computers is in a file that Seam keeps equal itself: the layout, the main computer, the crossing delay and hotkeys, and whether the clipboard is shared. It is changed in the window or by a command, not by hand.

## Milestones

1. **Agents on the desktop.** Pair two computers, then list, screenshot, click and type through the CLI and MCP. The service and the app are separate from the start.
2. **Sharing the mouse and keyboard.** Crossing, hotkeys and clipboard, with the window, the tray icon and starting at sign-in.
3. **Secure desktop.** See and control the login screen, the lock screen and UAC prompts. Until then, the shared pointer cannot use a computer that shows one of these.
4. **Replacing Synergy.** Installer and updates, shipped through GitHub Releases with a PowerShell install script. Releases are unsigned.

## Testing

- CI runs two copies of Seam against each other on one Windows runner. It also changes the runner's display to 150% scaling, to check positions. The runner has a signed-in desktop that programs can see and control, but both copies share its one pointer. Tests that need two pointers use virtual machines.
- The secure desktop is tested in Hyper-V virtual machines on the desktop computer, never on the computer someone is using.
- The laptop is only for final checks, after asking.

## Done

v1 is done when both are true:

- Seam has been used daily for a week with Synergy uninstalled on both computers.
- The measured delay of the shared pointer is no worse than Synergy's on the same network. Synergy is measured before it is removed.

## Open questions

- Which toolkit draws the window? A throwaway layout page in `windows-reactor` decides it, tested across monitors at 100% and 150%, and checked for telemetry. Slint is the fallback.
- What answers other computers while nobody is signed in? The connection lives in the app, which runs only while the person is signed in. Settle in milestone 3.
- How does background control reach windows run as administrator? cua-driver cannot when it runs as a normal user. Settle in milestone 3.
