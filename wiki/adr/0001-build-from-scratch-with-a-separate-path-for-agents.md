# Build from scratch, with a separate path for agents

Seam is built from scratch, and agents reach a computer directly instead of through the shared pointer. Every existing tool is built around one pointer that is on one computer at a time, so an agent using it takes the mouse from the person. Changing that means changing the core, which is the part a fork would be kept for.

## Considered Options

- **Fork Deskflow:** mature, but a large C++ codebase whose maintainers have declined [API](https://github.com/deskflow/deskflow/issues/9606) and [command line](https://github.com/deskflow/deskflow/issues/10163) switching.
- **Fork TwinDesk:** already has edge crossing, login screen input, a CLI and agent screenshots. It is also an Electron app of roughly 460,000 lines, counting tests and translations, that changes daily and is mostly about phones, files and media.
- **Fork Lan Mouse:** small and in Rust, but has no login screen support.
