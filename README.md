# Neap

Lightweight, native, cross-platform desktop client for Tidal written in pure Rust.

## Key Features

- **Native & Ultra-Lightweight:** Built with [Iced](https://github.com/iced-rs/iced) (`wgpu`) and pure-Rust audio decoding (`symphonia` + `rodio`/`cpal`), targeting **< 40 MB RAM at idle** with zero OpenSSL or native C codec dependencies.
- **Tidal Authentication:** OAuth 2.0 Device Authorization Flow (RFC 8628) with automatic token refresh and persistent session storage.
- **Full Library Browsing (`Collection`):**
  - **Tracks, Albums, Artists, Playlists & Folders** with server-side sorting, infinite scroll pagination, virtualized grids, and sliding-window off-thread cover caching.
  - Multi-artist crediting with individual clickable artist links and **hover image previews** (`120x120 px` square album covers / circular artist portraits) across all track tables.
- **Global Catalog Search (`Search`):**
  - **Top results** horizontal cards plus dedicated paginated **Albums**, **Tracks**, **Artists**, and **Playlists** tabs with live count reconciliation and queue playback.
- **Track Context Menu & Playlist Management:**
  - Right-click any track row or click **`...`** in the bottom playback bar to like/unlike, jump to album/artist, queue **Play next** (grid rows), or **Add to playlist**.
  - Adjacent **Add to playlist** submenu featuring **Create new playlist** (staying on the current view), **Show all playlists** (searchable modal dialog), top 8 recent user playlists, and a **Duplicate** confirmation modal (`Cancel` / `Add Anyway`).
- **Playback Queue & Animated Reordering:**
  - Dedicated **Queue** view (`Playing now`, priority `Next in queue`, and virtualized `Next from <context>`) with click-to-play and press-and-drag reordering anywhere on track cards, framerate-independent sibling animations, edge auto-scrolling, and full queue persistence across restarts (`queue.json`).
- **Settings & Navigation History:**
  - Multi-tab **Settings** (`Streaming`, `General`, `Account`, `About`) with audio quality tier selector (accessible directly by clicking the playback bar quality badge), smooth scrolling toggle, and playback restoration control, plus Back/Forward navigation history in the top bar.
- **Playback Bar & Session Persistence:**
  - Lossless / Hi-Res FLAC & AAC progressive streaming with HTTP Range seeking, gap-safe pre-buffering, Fisher-Yates shuffle, 3-state repeat (`Off` / `All` / `Once`), inline favorite heart, queue toggle, and track options buttons.
  - Persists volume, mute state, quality tier, shuffle/repeat modes, collection sorts, window geometry, the full playback queue, and the **last played track + exact millisecond offset** across restarts.
- **Framerate-Independent Smooth Scrolling:** Custom `SmoothScroll` widget smoothing discrete mouse-wheel ticks while passing precision touchpad gestures 1:1.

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
