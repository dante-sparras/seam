---
name: verify
description: Prove that this project's user-facing features work by driving them the way a user does, through the feature map in features/. Use before you say a change a user can see works, and when you add, change, or remove something a user can do.
---

# Verify

`features/` maps every user-facing feature to a driver: a command that starts the real app, does what a user does, and checks what the user would see. CI runs every driver on every pull request, so a feature that breaks fails the `ci` check.

## Run the drivers

```sh
pwsh scripts/features.ps1
pwsh scripts/features.ps1 -Feature <id>
pwsh scripts/features.ps1 -List
```

The script first checks the map, then runs each driver from the repository root and prints `PASS <id>` or `FAIL <id>` with the end of the driver's output.

## Add a feature

A feature is something a user would name: a command, a page, an endpoint, a setting. When you add or change one:

1. Write `features/<id>.md`, where `<id>` is lowercase words joined by hyphens. Start it with these lines:

   ```markdown
   # <id>

   <One sentence on what the user gets.>

   - Code: [<file>](../../../../<path to the file>)
   - Driver: `<command>`
   ```

   Then add exactly these sections, in this order: `## Sub-features`, `## How to get to it (user POV)`, `## Driving it with <harness>`, and `## Gotchas`.
2. Link the file from `features/README.md`.
3. Write the driver. It runs under `pwsh -NoProfile -Command` from the repository root. It starts the app the way a user does, with its own data, ports and config, so that it never touches the user's own. It drives the feature through the surface the user touches, such as a terminal, a browser, or an HTTP client. It exits with a nonzero code when the result a user would see is wrong.

`scripts/features.ps1` fails while a feature file lacks a driver, a code link that exists, the four sections, or a link from the index.

## Prove a change

- Drive the real app the way a user does. A unit test or a call to an internal function does not prove a feature.
- Capture the action and the result: the command or the steps, the exit code, and the output or a screenshot. Check side effects too, such as files written or requests sent.
- Run every feature whose code you changed, and say which features you did not run.

## Clean up

Stop only what you started, and delete only the scratch data you made. Keep the evidence somewhere that the cleanup does not delete.
