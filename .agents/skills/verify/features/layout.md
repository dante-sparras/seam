# layout

The person arranges their computers as they stand on the desk and chooses the main one, once for all computers.

- Code: [layout.rs](../../../../crates/seam-core/src/layout.rs), [shared.rs](../../../../crates/seam-core/src/shared.rs), [choices.rs](../../../../crates/seam-app/src/choices.rs), [CLI](../../../../crates/seam-cli/src/layout.rs), [desk.rs](../../../../crates/seam-screen/src/desk.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-layout.ps1`

## Sub-features

- `seam layout` shows the computers with the real size of their monitors, and where they touch. `--json` gives places in millimeters.
- `seam layout move <computer> right-of <other>` moves a computer to a side of another. `--at X,Y` moves it to a place in centimeters. It always lands where it touches another computer, without overlapping any.
- `seam layout main <computer>` chooses the main computer.
- `seam layout leave-out <computer>` and `include` decide whether the shared pointer may cross to it.
- A change on one computer reaches the others at once, or when they connect again. The latest change wins.
- A new computer stands to the right of the others. A computer that is unpaired leaves the layout.

## How to get to it (user POV)

Pair two computers and run `seam layout` on both.

## Driving it with PowerShell

The driver pairs two copies, changes the layout from both sides, also while one is stopped, and checks that both show the same. Both copies are on one computer, so they have the same monitors. Rust tests cover monitors of different sizes and densities.

## Gotchas

- Nothing crosses yet. The layout only says where it will.
- A monitor reports its size itself. When it says nothing or nonsense, the size comes from its resolution and scaling.
- A computer that one computer unpaired leaves the layout. While a third one is still paired with it, it comes back at the right.
- A monitor that is off for a while moves the computers together, and they go back when it is on again. Only the person changes where they belong.
- `seam layout remove <computer>` takes out one that is gone for good.
