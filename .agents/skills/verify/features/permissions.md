# permissions

A person decides, on each computer, what every paired computer may do to it.

- Code: [permissions.rs](../../../../crates/seam-core/src/permissions.rs), [CLI](../../../../crates/seam-cli/src/permissions.rs), [remote.rs](../../../../crates/seam-net/src/remote.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-permissions.ps1`

## Sub-features

- `seam allow <computer> <permission>...` lets a paired computer do something to this one, after an administrator approves it. The permissions are `see`, `control` and `secure-desktop`.
- `seam deny <computer> <permission>...` takes it back, also after approval.
- `seam check <computer> <permission>` asks a paired computer whether it lets this one do something. It ends with exit code 1 when it does not.
- `seam computers` shows what each paired computer may do to this one.
- All of them take `--json`.

## How to get to it (user POV)

Pair two computers. On the one to be controlled, run `seam allow <the other> see`, and approve the prompt.

## Driving it with PowerShell

The driver pairs a desktop with a laptop, and checks that the desktop may do nothing at first and is told what to run. The rest depends on who runs it:

- A normal user is refused when trying to change a permission.
- An administrator, as in CI, allows and denies each permission, and restarts the laptop in between.

The last line says which half was skipped.

## Gotchas

- Permissions belong to a computer's key, not its name. A computer that is reinstalled has a new key and starts with none.
- Uninstalling the service removes the permissions too.
- A damaged permissions file allows nothing.
