# cua-driver runs as a pinned separate program

Background actions, agent cursors and reading UI elements come from [cua-driver](https://github.com/trycua/cua/tree/main/libs/cua-driver), which is MIT-licensed and already does them on Windows. Seam ships one pinned version and runs it as a separate program in the signed-in user's session on each computer. It releases almost daily, so a pin keeps an upstream change from breaking Seam, and a separate program keeps it out of the SYSTEM service.

cua-driver only accepts local connections and cannot see or click UAC prompts. Seam carries commands between computers, and Seam's own service handles the secure desktop.

Each agent gets its own running copy. One copy handles one action at a time and cannot take an action back, so a shared one would let a slow agent hold up the others, and an action that Seam gave up on could still happen later. When an action takes too long, Seam ends that agent's copy.

## Considered Options

- **One copy for all agents:** we did this first, and dropped it, because a click that had timed out still happened later.
- **Link its Rust SDK into Seam:** fewer processes, but a crash in it would take Seam down, and each update would mean rebuilding Seam.
- **Use the copy the user installed:** nothing to ship, but its version and settings would be out of Seam's control.
