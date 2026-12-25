# Seam

One mouse and keyboard across your Windows computers, for you and your AI agents.

Seam is meant to replace [Synergy](https://symless.com/synergy): push the pointer past the edge of one screen and it continues on the next computer. Agents get their own way in, so they can see and control a computer you allow without taking your pointer.

**Status:** early development, and not usable yet. The [v1 spec](wiki/spec.md) says what is being built and in what order.

## Development

Seam needs Windows 11, [Rust](https://rustup.rs) with the MSVC build tools, and PowerShell 7.

```sh
cargo build
pwsh scripts/check.ps1
```

[AGENTS.md](AGENTS.md) has the conventions, and [the wiki](wiki/index.md) has the spec, the glossary and the decisions.

## License

[MIT](LICENSE)
