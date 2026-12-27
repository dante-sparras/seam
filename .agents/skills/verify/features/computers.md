# computers

A person or an agent sees the computers, and where the person is.

- Code: [computers.rs](../../../../crates/seam-cli/src/computers.rs), [watch.rs](../../../../crates/seam-input/src/watch.rs), [raw_input.rs](../../../../crates/seam-input/src/raw_input.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-computers.ps1`

## Sub-features

- `seam computers` lists this computer and the paired ones, whether each is connected, and what each may do to this one.
- It says whether the person is active on each, or for how long they have been idle. After 3 seconds without input they are idle.
- It says which one has the shared pointer. Until crossing exists, that is the one the person used last. When the person is idle and a computer is unknown, nobody can say, and `--json` gives null.
- `--json` gives the same with ids, and says why something is unknown.

## How to get to it (user POV)

Run `seam computers` in a terminal.

## Driving it with PowerShell

The driver checks the list before and after pairing, without the `see` permission, and after the other computer has gone. CI, where nobody uses the computer, also moves the mouse as an agent and as a person, and checks that only the person counts.

## Gotchas

- A paired computer tells where the person is only to those that may `see` it.
- Input counts as the person's unless Seam sent it for an agent. Input from Synergy, remote desktop or another automation tool counts as the person's, so that agents wait. Touch, pen and input to administrator windows also count.
- Input that cannot be told apart, such as touch, is not counted while a background action of an agent runs, because cua-driver makes some clicks as a pen.
- Input that reaches two computers within a second, as with Synergy, counts here.
- Another person signed in to the same computer is not noticed.
- Two copies on one computer share its input, so both show the same person.
