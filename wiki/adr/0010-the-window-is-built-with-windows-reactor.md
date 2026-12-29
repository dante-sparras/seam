# The window is built with windows-reactor

Seam's window uses `windows-reactor`, Microsoft's Rust library for WinUI 3, because it is the only way to real Windows 11 controls from Rust, and the window should look like the Settings app. It is a preview, so the window is a program of its own, `seam-app` never depends on it, and its version is pinned. A [prototype](https://github.com/dante-sparras/seam/tree/chore/prototype-layout-page/prototypes/layout-page) showed that dragging, a change of scaling, UI Automation and running without an installed runtime work.

## Considered Options

- **Slint:** stable, all Rust and without a runtime of 59 MB, but it only imitates the Windows look, and asks for a badge or an About entry in an MIT program.
- **WinUI 3 in C#:** the same look and a stable version, but a second language.
- **Tauri, egui, iced, GPUI:** each has a look of its own. egui says so itself, and iced does not tell screen readers about its controls.

## Consequences

- Closing the window while a `ContentDialog` is open [crashes it](https://github.com/microsoft/windows-rs/issues/5440), so questions are asked in the page.
- WinUI writes events to Windows' own diagnostics, as `user32` and Direct2D do. Whether Windows sends them follows the person's Windows settings. The window itself opened no network connection.
- Releases carry the Windows App Runtime, and its fixes come only with a new version of Seam.
