# Seam

One mouse and keyboard across Windows computers, for a person and their agents.

- Before you build or change a feature, read [the v1 spec](wiki/spec.md). It sets the scope, the behavior and the milestones.
- Before you name something, use the words in [the glossary](wiki/GLOSSARY.md).
- Before you change the architecture, a dependency, permissions or the license, read the matching decision in [the wiki index](wiki/index.md).
- Write sharing code from documentation and observed behavior. Deskflow, Lan Mouse and TwinDesk are GPL, and Seam is MIT.

## Stack

Rust, for Windows 11, on the toolchain in `rust-toolchain.toml`.

```text
crates/
├── seam-core/      # what the others share: computers, instances, permissions
├── seam-ipc/       # how the programs on one computer talk: names, messages, named pipes
├── seam-net/       # how computers talk: identity, pairing, discovery, encrypted links
├── seam-keys/     # who a computer is: its key, and messages sealed with it
├── seam-screen/    # monitors and pictures of them
├── seam-control/   # background control through cua-driver
├── seam-sign/      # the sign on the screen and the stop hotkey
├── seam-window/   # the window: layout, computers, agents and settings, in windows-reactor
├── seam-tray/     # the icon in the tray and its menu
├── seam-clipboard/ # text and pictures on the clipboard, without secrets
├── seam-share/    # the shared mouse and keyboard: when it crosses, and the Windows parts
├── seam-input/     # the person's input told from an agent's, and real input for agents
├── seam-cli/       # seam.exe, what people and agents run
├── seam-app/       # runs as the signed-in person
└── seam-service/   # runs as SYSTEM, and does only what the app cannot
```

- Every program takes `--instance <name>`, so test copies stay apart from the person's own Seam. Always pass your own name when you start one, and start `seam-app` with `--listen 127.0.0.1:0`. Any other address announces it on the network and makes Windows ask about the firewall. Without an instance name, `seam-app` registers itself to start at sign-in.
- Run the service with `seam-service console`. `seam-service install` adds a real SYSTEM service, so run it only in CI or a virtual machine.
- cua-driver runs only through `crates/seam-control`, which decides what agents can reach. Its other tools can end programs and read the clipboard, so add a typed command for each new thing agents may do.
- What an agent can do with a command it can also do with a tool of `seam mcp`. Put the work in the module of the command and call it from `crates/seam-cli/src/mcp.rs`, so that both give the same answers. What only the person may decide, such as pairing and permissions, is never a tool.
- The window is a program of its own that only talks to `seam-app` and `seam.exe`, so `seam-app` never depends on `windows-reactor`. Look at its pictures from CI, in the artifact `agents-at-work`, when you change it. Do not open it on the person's screen without telling them.
- Everything an agent does goes through `Oversight::oversee` in `crates/seam-app`, which shows, stops and logs it. Describe a new action in `log.rs` without anything the agent typed.
- Real input goes through `RealInput::perform`, which waits for the person and stops for them. Send each click or key combination as one unit, so that nothing can stay held down.
- Input that Seam itself sends for an agent carries `MARK_OF_AN_AGENT` from `crates/seam-input`, and work that cua-driver does runs inside `PersonWatch::an_agent_acts`. Without these, the agent would look like the person.
- Input that crossed from the main computer carries `MARK_OF_THE_SHARED_POINTER` from `crates/seam-share`. It counts as the person, and is never captured again.
- When the shared pointer crosses is decided in `main_side.rs` and `other_side.rs`, without Windows, and tested there. The hooks in `capture.rs` hold up all input of the computer, so do nothing slow in them. `reach.rs` runs in the app, or as SYSTEM in the helper that the service lends ([0011](wiki/adr/0011-the-service-lends-hands-that-obey-only-the-main-computer.md)), so it trusts nothing the app tells it about who sent something.
- Unsafe code is denied by default. Keep it in small modules that wrap Win32, such as `crates/seam-ipc/src/win32.rs`.
- `seam allow` and `seam deny` need the installed service, and open an approval prompt on the person's screen. Run them only when the person asked for the change. The same goes for `seam unpair`, which opens that prompt when the computer had permissions.

## Before you finish

- Run `pwsh -NoProfile -File scripts/check.ps1`. CI runs the same script, and the `ci` check fails when it fails.
- Changed what a user sees? Drive it with the [verify skill](.agents/skills/verify/SKILL.md), and add or update its feature in `.agents/skills/verify/features/`.
- Say what you could not verify.

## Conventions

- Write no code comments. `scripts/comments.ps1 -VerifyNoChanges` fails on any comment in a file type it knows, except a directive that a tool reads, such as a shebang or `// @ts-check`. `scripts/comments.ps1` removes them. Put what a comment would say in a name or a test. A new directive that a tool needs belongs in the `$directives` list at the top of `scripts/comments.ps1`.
- Branches follow [Conventional Branch](https://conventionalbranch.org): `feat/<description>`, `fix/<description>`, `chore/<description>`, `hotfix/<description>`, `release/v<version>`.
- Pull request titles follow [Conventional Commits](https://www.conventionalcommits.org). The squash merge makes the title the commit on `main`. `scripts/conventional.ps1 -Title <title> -Branch <branch>` checks both, and CI runs it on every pull request.
- Merge only by squash. Turn on auto-merge with `gh pr merge --auto --squash`, and the pull request merges when the `ci` check passes.
- The scripts in `scripts/` are PowerShell 7, which every GitHub runner has. `scripts/test-scripts.ps1` tests them, and `scripts/check.ps1` runs those tests.

## Agent skills

### Issue tracker

Issues and specs are GitHub issues in `dante-sparras/seam`, managed with `gh`. See `wiki/agents/issue-tracker.md`.

### Triage labels

The five default roles, each label named after its role. See `wiki/agents/triage-labels.md`.

### Domain docs

Single-context: `wiki/GLOSSARY.md` and `wiki/adr/`. See `wiki/agents/domain.md`.
