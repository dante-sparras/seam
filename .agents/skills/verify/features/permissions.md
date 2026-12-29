# permissions

A person decides, on each computer, what every paired computer may do to it.

- Code: [permissions.rs](../../../../crates/seam-core/src/permissions.rs), [CLI](../../../../crates/seam-cli/src/permissions.rs), [remote.rs](../../../../crates/seam-net/src/remote.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-permissions.ps1`

## Sub-features

- `seam allow <computer> <permission>...` lets a paired computer do something to this one, after an administrator approves it and says yes to Seam's own question. The permissions are `see`, `control` and `secure-desktop` for agents, and `share` for the shared mouse, keyboard and clipboard.
- `seam deny <computer> <permission>...` takes it back, also after approval.
- `seam unpair <computer>` takes away all of them, so pairing it again gives it nothing. When the approval is refused, the computer is unpaired all the same, and the command says how to take them away later.
- `seam check <computer> <permission>` asks a paired computer whether it lets this one do something. It ends with exit code 1 when it does not.
- `seam status` shows the start of this computer's key, to compare with the question.
- `seam computers` shows what each paired computer may do to this one.
- All of them take `--json`.

## How to get to it (user POV)

Pair two computers, and install the service on the one to be controlled. There, run `seam allow <the other> see`, and approve the prompt.

## Driving it with PowerShell

The driver pairs a desktop with a laptop, and checks that the desktop may do nothing at first and is told what to run. The rest depends on who runs it:

- A normal user is refused when trying to change a permission.
- An administrator, as in CI, installs the service, answers the question with no and with yes, denies again, and restarts the laptop in between. Windows shows an administrator no approval prompt, so that prompt is never driven.

The last line says which half was skipped.

## Gotchas

- On a computer where Windows gives administrator rights without asking, `control` is as much as every permission. The question warns about it.
- Permissions belong to a computer's key, not its name. A computer that is reinstalled has a new key and starts with none.
- Uninstalling the service removes the permissions too.
- Permissions can only be changed while the service is installed, because only its copy in Program Files is safe to run as an administrator.
