# Wiki

This page indexes the project's knowledge.

- [Spec](spec.md): what v1 does, the order it is built in, and when it is done
- [Glossary](GLOSSARY.md): the words this project uses, and the ones it avoids

## Decisions

- [0001](adr/0001-build-from-scratch-with-a-separate-path-for-agents.md): built from scratch, with agents on their own path instead of the shared pointer
- [0002](adr/0002-a-system-service-reaches-the-secure-desktop.md): a SYSTEM service handles the login screen and UAC, split from the app from the start
- [0003](adr/0003-cua-driver-runs-as-a-pinned-separate-program.md): background control comes from a pinned cua-driver, run as a separate program
- [0004](adr/0004-written-in-rust.md): Rust, not the C# of winland and winshell
- [0005](adr/0005-mit-licensed-with-no-gpl-code.md): MIT, so no code comes from the GPL alternatives
- [0006](adr/0006-each-computer-grants-permissions-and-agent-names-prove-nothing.md): permissions belong to the controlled computer, and an agent's name is only a label
- [0007](adr/0007-no-sign-in-feature.md): no sign-in feature and no password handling
- [0008](adr/0008-computers-talk-over-quic-and-are-their-keys.md): one QUIC connection between paired computers, whose keys are their identities
- [0009](adr/0009-the-shared-mouse-and-keyboard-need-their-own-permission.md): a computer approves the shared mouse and keyboard once, apart from pairing and from agents
- [0010](adr/0010-the-window-is-built-with-windows-reactor.md): real Windows 11 controls through a preview library, in a program of its own
- [0011](adr/0011-the-service-lends-hands-that-obey-only-the-main-computer.md): the shared mouse reaches administrator programs through a helper that trusts only the main computer

## Agent setup

- [Issue tracker](agents/issue-tracker.md): how to read, create, link and close issues
- [Triage labels](agents/triage-labels.md): the label for each triage role
- [Domain docs](agents/domain.md): how to use the glossary and the decisions
