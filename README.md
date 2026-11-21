# Neap

Lightweight, native, cross-platform desktop client for Tidal written in pure Rust.

## Workspace Structure

- `Neap` (root): Desktop GUI, Elm Architecture (MVU) coordinator, state machines, storage, and Technical Brutalism theme.
- `api`: Pure-Rust Tidal API client (`reqwest` + `rustls`), OAuth 2.0 Device Flow, catalog/search/playlist endpoints, and Serde models.
- `audio`: Dedicated playback thread, progressive buffering, `symphonia` decoders, and `rodio`/`cpal` audio output.

## Getting Started

Requires a stable [Rust](https://rustup.rs/) toolchain.

```bash
# Run in development mode
cargo run

# Build release binary
cargo build --release

# Format, lint, and run all workspace tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## License

Licensed under the GNU General Public License v3.0 ([GPL-3.0](LICENSE)).
