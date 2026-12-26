# Repository Guidelines

## Project Structure

`idasen-tui` is a Rust 2021 terminal application for controlling an IKEA Idåsen desk. `src/main.rs` initializes Bluetooth, sets up the terminal, and starts the app.

- `src/app/` contains application state, actions, and configuration. Background tasks live in `jobs/` and individual screens in `views/`.
- `src/bluetooth/` manages Bluetooth Low Energy devices. Keep desk-specific commands in `src/idasen/`.
- `src/tui/` contains reusable Ratatui widgets and layout helpers.
- `assets/screen.png` illustrates the interface in the README.

## Build and Development

Run these commands from the repository root with Rust and Cargo installed.

- `cargo check` checks compilation without building the executable.
- `cargo run` builds and launches the TUI. Bluetooth initialization runs at startup.
- `cargo build --release` produces `target/release/idasen-tui`.
- `cargo fmt --check` checks formatting. Use `cargo fmt` to apply fixes.
- `cargo clippy --all-targets` checks for common Rust mistakes.

## Coding Style

Use four-space indentation, `snake_case` for modules and functions, `UpperCamelCase` for types, and `SCREAMING_SNAKE_CASE` for constants. Follow the existing `src/app/views/positions/` pattern for new screens, with `mod.rs` for module declarations and `view.rs` for the implementation.

## Testing

Run `cargo test` with Rust’s built-in test harness. There is no minimum coverage threshold. Add unit tests beside the code in a `#[cfg(test)] mod tests` block. Name tests after observable behavior, such as `loads_saved_positions`. Use sample JSON to test configuration without touching `~/.idasen-tui.json`.

For interface changes, check forward and reverse Tab navigation. For Bluetooth changes, verify discovery and connection with a desk when available. Record which hardware checks you ran.

## Commits and Pull Requests

Use Conventional Commits with a short scope and an imperative subject, as in `fix(desk): reject truncated position packets`. Use `feat` for new behavior, `fix` for bug fixes, `refactor` for internal restructuring, `test` for test changes, and `docs` for documentation. Mark breaking changes with `!` before the colon and explain the migration in the body.

Keep each commit focused and independently buildable. Put prerequisites first and run `cargo test` at each step.

Describe the behavior change, link related issues, and list verification steps. Include a terminal screenshot for visible changes. Redact device MAC addresses from screenshots and configuration examples.
