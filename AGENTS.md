# Repository Guidelines

## Project Structure & Architecture

This is a Rust 2024 desktop chess application. `src/main.rs` implements the Xilem interface, application state, and communication with the engine. `src/engine.rs` contains chess rules, search, and inline regression tests. Engine moves run on a background thread and reach the UI through a channel. Keep engine logic separate from presentation.

The bundled chess font is in `resources/fonts/noto_sans_symbols_2/`; `xilem-chess.png` is the README screenshot. Dependencies and optional features are defined in `Cargo.toml`.

## Build, Test, and Development Commands

- `cargo run --release` builds and runs the GUI with optimizations suitable for the engine.
- `cargo build` checks that the application builds in the development profile.
- `cargo test` runs Rust's built-in tests, including the engine regression tests.
- `cargo fmt --check` checks Rust formatting; use `cargo fmt` to format changes.
- `cargo clippy` runs lint checks; `CLAUDE.md` documents suppressions useful for the legacy engine.
- `cargo run --release --features useSystemFont` uses a system font; `salewskiChessDebug` enables engine debug output.

Xilem dependencies track their Git repository, so updates may require API adjustments. Building may require network access to fetch dependencies.

## Coding Style & Naming

Follow Rust conventions and existing local patterns: four-space indentation, `snake_case` for functions and variables, and `UpperCamelCase` for types. Use `rustfmt` for new or changed code. Preserve the engine's established conventions where a broad rewrite would obscure a focused change.

## Testing Guidelines

Place engine unit and regression tests in the `#[cfg(test)]` module in `src/engine.rs`, using descriptive `#[test]` function names. Run `cargo test` for logic changes. For UI changes, also run the application and exercise relevant controls, board interaction, and engine moves. No coverage threshold is documented.

## Commit & Pull Request Guidelines

Recent commits use short, informal, imperative descriptions, such as `fix for new grid widget`. Keep the subject concise and describe the change. Pull requests should explain the behavior changed and how it was tested, link any relevant issue, and include a screenshot for visible UI changes.
