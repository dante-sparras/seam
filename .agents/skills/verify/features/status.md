# status

A person or an agent sees whether Seam's app and service are running on this computer.

- Code: [status.rs](../../../../crates/seam-cli/src/status.rs), [registration.rs](../../../../crates/seam-service/src/registration.rs), [pipe tests](../../../../crates/seam-ipc/tests/pipe.rs)
- Driver: `pwsh -NoProfile -File scripts/drive-status.ps1`

## Sub-features

- `seam status` prints one line for the app and one for the service.
- `seam status --json` prints a `state` for each: `running`, with the version, the process and whether it runs as SYSTEM, `not_running`, or `unknown`, with the `problem`.
- `--instance <name>` asks another copy of Seam on the same computer.
- `seam-service install` and `seam-service uninstall` add and remove the SYSTEM service.

## How to get to it (user POV)

Run `seam status` in a terminal.

## Driving it with PowerShell

The driver starts two copies with their own names, checks the status of each, stops one app and checks that nothing else changed. It runs the services in the terminal, as the current user.

`scripts/drive-status.ps1 -InstalledService` does the same with real SYSTEM services, then uninstalls them. It needs an administrator, and CI runs it. Run it yourself only in a virtual machine.

## Gotchas

- `as_system` is false for a service started with `seam-service console`.
- A program that has the right name but runs as another account shows the state `unknown` with a `problem`, and so does one that does not answer in time.
