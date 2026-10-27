# Neap

Lightweight, native, cross-platform desktop client for Tidal.

## Workspace Structure

- `Neap` (root): Desktop GUI built with [Iced](https://github.com/iced-rs/iced).
- `api`: Tidal API client and authentication flow.
- `audio`: Audio decoding and playback engine.

## Getting Started

Requires a stable [Rust](https://rustup.rs/) toolchain.

```bash
# Run in development mode
cargo run

# Build release binary
cargo build --release
```

## License

Licensed under the GNU General Public License v3.0 ([GPL-3.0](LICENSE)).
