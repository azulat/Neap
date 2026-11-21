# Neap — Agent & Developer Conventions

## 1. Project Overview & Philosophy

**Neap** is a native, ultra-lightweight, cross-platform desktop client for the **Tidal** music streaming service (conceptually inspired by projects like *Spotifast* for Spotify).

* **Core Mission:** Replace the official heavy Electron/Chromium-based client with an ultra-fast, memory-efficient native binary (target: **< 40 MB RAM at idle**).
* **Portability:** Effortless, friction-free compilation across Linux, Windows, and macOS without requiring external C/C++ system libraries (e.g. OpenSSL, external codecs).

---

## 2. Language & Documentation Policy

* **Strict English Requirement:** All source code, docstrings, code comments, commit messages, markdown documentation, issue descriptions, and configuration comments MUST be written exclusively in **English**.
* User-facing communication in paired-programming chat may follow the user's preferred language, but any content committed to repository files must adhere strictly to English.

---

## 3. Workspace Architecture

Neap uses a **Cargo Workspace** where the root package acts as the application entry point and orchestrates isolated library crates:

```text
Neap/
├── .agents/
│   └── AGENTS.md        # Architecture, conventions, and guidelines
├── Cargo.toml           # Root package ([package] neap) + [workspace]
├── src/
│   ├── main.rs          # Application bootstrap & runtime configuration
│   ├── app.rs           # Neap application coordinator (The Elm Architecture MVU)
│   ├── message.rs       # Strongly typed UI messages
│   ├── icons.rs         # Flyweight cached SVG icons
│   ├── pointer.rs       # Pointer cursor wrapper widget with full transparent delegation
│   ├── platform/        # Platform-specific optimizations (Win32 modal drag filter)
│   ├── storage/         # OS-agnostic config paths, atomic writes, UserSettings, and queue persistence
│   ├── state/           # Domain state machines (queue, playback, catalog, auth)
│   ├── views/           # Modular stateless view components & widgets (playback_bar, collection, favorites, albums, artists, playlists, queue, search, settings, sidebar, top_bar, auth, cards, context_menu, dropdown, hover_preview, modal, overlay, smooth_scroll, tab_nav)
│   └── theme.rs         # Technical Brutalism design tokens & widget styles
├── api/                 # Crate: HTTP client, OAuth 2.0 Device Flow, Tidal endpoints, Serde models
│   ├── Cargo.toml
│   └── src/lib.rs
└── audio/               # Crate: Dedicated playback thread, Symphonia decoders, Rodio/CPAL
    ├── Cargo.toml
    └── src/lib.rs
```

### Module Boundaries & Invariants:
1. **`api` crate:**
   * Pure data & network layer.
   * Handles Tidal API authentication (OAuth 2.0 Device Authorization RFC 8628), token storage/refresh, track metadata, and playback stream URLs.
   * **Must NEVER** depend on `audio`, `iced`, or UI modules.
2. **`audio` crate:**
   * Dedicated audio playback engine running on its own thread.
   * Consumes media containers and decodes FLAC/AAC purely in Rust via `symphonia`.
   * Outputs through `rodio` / `cpal` (WASAPI on Windows, CoreAudio on macOS, ALSA/PipeWire on Linux).
   * Communicates with other subsystems exclusively through `tokio::sync::mpsc` channels.
   * **Must NEVER** depend on `ui` or `iced`.
3. **Root executable (`neap` / `Neap`):**
   * Manages the Iced GUI event loop, user interaction, state machines, and styling.
   * Coordinates `api` network calls and `audio` commands/events.

---

## 4. Technology Stack & Multi-Platform Portability Rules

* **Rust Edition:** 2021 or later.
* **UI Framework:** `iced` (0.13+, `wgpu` backend, The Elm Architecture: State, Message, `update`, `view`).
  * Never use external visual DSLs; write pure, idiomatic Rust.
  * Non-blocking UI: The Iced main thread must **never** execute blocking network calls or slow file I/O. Asynchronous tasks must run via `Task::perform` or background worker tasks.
* **HTTP / Networking:** `reqwest` with strict `default-features = false` and `features = ["json", "rustls-tls"]`.
  * Avoid any native TLS or OpenSSL bindings.
* **Concurrency:** `tokio` (runtime, channels, asynchronous timers).
* **Audio Decoding:** `symphonia` with pure Rust decoders for FLAC, AAC, ISO MP4, and PCM.
* **Serialization:** `serde` and `serde_json`.
* **Error Handling:** Strongly typed errors with `thiserror` in library crates (`ApiError`, `AudioError`), and `anyhow` where clean top-level propagation is needed.
* **Logging:** `tracing` and `tracing-subscriber`.

---

## 5. Tidal API & Authentication Guidelines

1. **OAuth 2.0 Device Authorization Flow (RFC 8628):**
   * Emulates official TV client IDs (e.g. Fire TV `8SEZWa45rgj8sqTG` or Android TV `CzET4vdadNUFQ5JU`).
   * Requests device authorization at `/v1/oauth2/device_authorization` (with fallback to `/v1/oauth2/device/auth`).
   * Displays the verification URI (`link.tidal.com`) and user code to the user.
   * Non-blocking periodic polling to exchange for access/refresh tokens.
   * Stores sessions with expiration safety margins.
2. **Audio Streaming:**
   * Requests track playback info via `/v1/tracks/{track_id}/playbackinfopostpaywall` requesting `LOSSLESS` or `HI_RES_LOSSLESS` audio qualities.
   * Streams audio payloads directly into the Symphonia pipeline.

3. **Server-Side Library Sorting & Pagination:**
   * `/v1/users/{userId}/favorites/tracks` natively supports full server-side sorting through `order` and `orderDirection` query parameters:
     - `order=DATE`: Sorts by addition timestamp (`created`).
     - `order=NAME`: Sorts alphabetically by track title.
     - `order=ARTIST`: Sorts alphabetically by artist name.
     - `order=ALBUM`: Sorts alphabetically by album title.
     - `order=LENGTH`: Sorts numerically by track duration in seconds.
     - `orderDirection=DESC` / `orderDirection=ASC`.
   * **Re-fetch Invariant:** Never sort only the local 30-item slice on the client when ordering library tracks. Re-querying Tidal with the proper `order` & `orderDirection` guarantees the user sees the true top tracks from their entire collection (hundreds or thousands of tracks).
   * **Sort Change Sequence:** When sorting changes, reset pagination (`tracks_next_offset = 0`, `tracks_reached_end = false`), batch viewport snap to top (`scrollable::snap_to(Id::new(TRACKS_SCROLLABLE_ID), RelativeOffset::START)`), and dispatch `Message::LoadFavorites`.
   * **Date Added Formatting:** Parse ISO 8601 timestamps (`format_date_added`) into human-readable `{Mon} {DD}, {YYYY}` (e.g. `Oct 15, 2024`). Default library favorites sort is `DateAdded` descending (`DATE` / `DESC`).

---

## 6. Code Quality & Contribution Standards

* **Formatting:** Run `cargo fmt --all` prior to committing.
* **Clippy:** Run `cargo clippy --workspace --all-targets` and keep the codebase warning-free.
* **Testing:** Maintain comprehensive unit tests for serialization, deserialization, state machines, and session management (`cargo test --workspace`).

---

## 7. UI Style & Design System

The visual design system of Neap adheres strictly to **Technical Brutalism / Cyber-Acoustic Minimalist** principles.
See [`docs/STYLE_GUIDE.md`](../docs/STYLE_GUIDE.md) for full token definitions, colors, typography, and geometry:
* **Backgrounds:** Pitch-black OLED (`#000000`) base, `#080808` panels.
* **Accent:** Studio Teal (`#00BFA5`).
* **Geometry:** Strict `0px` to `2px` border radius (sharp, technical rack-mount studio aesthetic).
* **Typography:** `WenQuanYi Micro Hei Mono` (embedded TTC) for ultra-clean, lightweight technical monospace layout with Latin, Cyrillic, Japanese, and Chinese Unicode coverage.
* **Layout:** 3-zone classic architecture (Left Sidebar, Scrollable Content, Fixed Bottom Playback Bar).

### Key Layout & Sizing Invariants:
1. **Precision Vertical Row Centering Invariant:**
   * In Iced, `container(widget)` defaults to `alignment::Vertical::Top`. Placing text inside a row height of `38.0 px` requires exact vertical alignment to prevent top-clumping:
     - Every text cell container must explicitly declare `.center_y(Length::Fixed(20.0)).clip(true)`.
     - The inner row content must be wrapped in `container(track_content).width(Length::Fill).height(Length::Fill).center_y(Length::Fill)`.
     - The outer row button must configure `padding(Padding { top: 0.0, bottom: 0.0, left: 16.0, right: 16.0 })`.
     - This exact combination guarantees symmetrical `9.0 px` margins above and below the `20.0 px` text line box within the `38.0 px` row height.
2. **Zero-Wrap Text Invariant:**
   * Wrap-around within table rows or cards disrupts tabular geometry. To guarantee zero word-wrapping, `theme::truncate_text` replaces all standard ASCII spaces (` `) with Unicode Non-Breaking Spaces (`\u{00A0}` / UAX #14 class `GL`).
   * This forces `cosmic_text` to treat strings as single unbroken words and apply ellipsis truncation cleanly rather than splitting across multiple lines.
3. **Standard 6-Column Track Table:**
   * `#` (fixed `32.0 px`), `Title` (FillPortion), `Artist` (FillPortion), `Album` (FillPortion), `Date added` (fixed `120.0 px`), `Duration` (fixed `50.0 px`).
   * Column headers are interactive click targets displaying directional indicator arrows (`▲` / `▼`) when active.
4. **Album Detail View Proportions:**
   * Cover Art: Fixed `240x240 px` (sharp rectangular container).
   * Dual Action Buttons:
     - `Play` button: `116.0 px` width, Studio Teal background (`#00BFA5`), black text (`#000000`), bold play icon + label `Play`. High visual prominence.
     - `Shuffle` button: `116.0 px` width, Neutral dark background (`#161616`), text `#EDEDED`, border `1px solid #2D2D2D`, shuffle icon + label `Shuffle`. Lower visual prominence.
     - Spacing: `8.0 px` gap between buttons, exactly matching the `240.0 px` width of the album art (`116 + 8 + 116 = 240`).
5. **Section Typography Hierarchy:**
   * `Tracks` and `Albums` section headers are styled at `22 pt` (bold, `#EDEDED`) to establish clear hierarchy over table rows and cards.
6. **No All-Uppercase UI Text Invariant:**
   * Never render user-facing UI text in ALL CAPS (labels, status messages, error banners, badges, buttons, or headers), and never apply `.to_uppercase()` / `.to_ascii_uppercase()` to UI strings or catalog metadata.
   * Use natural Title Case or Sentence case for UI copy and preserve original catalog casing as returned by Tidal.

---

## 8. Audio Streaming & Buffering Engine Rules

1. **Pre-Buffering Threshold:**
   * Always pre-buffer at least **512 KB** (`initial_threshold`) before triggering `sink.play()`.
   * Never use tiny pre-buffers (< 256 KB) on lossless audio; FLAC drains ~100-150 KB/s, causing immediate CPAL/WASAPI buffer underruns if the network or background thread experiences even a 100 ms jitter.
   * 512 KB downloads in ~150 ms over standard broadband and gives a 4-5 second head start, guaranteeing zero stutter or audio dropouts during the buffering-to-playing transition.

2. **Non-Blocking Audio Command Channel:**
   * In `run_audio_thread`, `AudioCommand::PlayUrl` must **never** block the `tokio::select!` command loop while performing network requests, pre-buffering, or Symphonia decoding.
   * Playback initialization must be spawned into an independent, cancelable Tokio task (`active_playback`).
   * When a new `PlayUrl` or `Stop` command arrives, any prior `active_playback` task must be aborted immediately, ensuring instantaneous reactivity.

3. **Background Download Loop:**
   * Progressive chunk streaming must run in an asynchronous loop that correctly propagates EOF with `download_writer.finish()` and network errors with `download_writer.fail(err)`.

4. **Progress Timer Burst Prevention:**
   * Audio progress intervals must configure `progress_interval.set_missed_tick_behavior(MissedTickBehavior::Skip)` to avoid dumping bursts of position events into the UI channel after brief delays.

---

## 9. UI Thread Performance & Font Optimization Invariants

1. **Off-Thread Image Processing:**
   * Never pass uncompressed JPEG/PNG bytes to `image::Handle::from_bytes` on the main thread; doing so forces `iced_wgpu` to run CPU decompression during the frame drawing pass.
   * Always decompress images inside `tokio::task::spawn_blocking` using `image::load_from_memory`, convert to raw RGBA pixels, and provide `image::Handle::from_rgba` directly.
   * Request appropriate thumbnail sizes (e.g. `160x160` for 57px docks) to minimize network transfer, memory allocations, and GPU texture upload times.

2. **Font Weight & Text Shaping:**
   * Embed the compact `WenQuanYi Micro Hei Mono` TrueType Collection (~5.0 MB), which natively provides full Cyrillic (Russian), Japanese (Hiragana, Katakana, Kanji), Chinese (Simplified & Traditional ~40,000+ glyphs), and Latin Unicode coverage in a clean monospace font.
   * Standard `Shaping::Basic` evaluates in sub-microseconds and correctly renders Latin, Cyrillic, Japanese, and Chinese ideograms directly from the embedded font without missing-glyph tofu or complex fallback queries.
   * Use `theme::text_shaping(s)` to default to `Shaping::Basic` and dynamically enable `Shaping::Advanced` only if a string contains complex non-basic scripts (e.g. Arabic, emojis).

3. **Zero Synchronous Console Logging on the Main Thread:**
   * Keep `Neap::update` and `Neap::view` free of synchronous console writes (`println!`, verbose `tracing::info!`). On Windows, writing to PowerShell / conhost blocks the event loop by 5-15 ms per message.

4. **Graphics Backend Selection:**
   * On Windows, default to DirectX 12 (`WGPU_BACKEND=dx12`) unless explicitly overridden, avoiding Vulkan swapchain semaphore validation errors on integrated Intel graphics.

5. **Windows Window Dragging Lag Mitigation Invariant:**
   * On Windows, Iced/winit triggers synchronous `request_redraw()` inside `AboutToWait` on every pixel of `WindowEvent::Moved` during `SC_MOVE` modal loops.
   * Under DXGI waitable latency, presentation blocks the Windows message dispatch thread on VSync, causing severe cursor drag lag.
   * Neap installs a Win32 subclass filter in `src/platform/windows.rs` to intercept `WM_WINDOWPOSCHANGED` and set `SWP_NOMOVE` when moving (`SWP_NOSIZE`), stopping the redraw storm while allowing DWM to position the window at native refresh rate.

---

## 10. Domain State Machines & MVU Coordination

1. **State Isolation (`src/state/`):**
   * `AuthState` (`src/state/auth.rs`): Handles device authorization lifecycle, session loading, token persistence, and logout.
   * `CatalogState` (`src/state/catalog.rs`): Encapsulates primary navigation tabs (`NavTab::Collection`, `NavTab::Search`, `NavTab::Settings`), collection sub-tabs (`CollectionTab`: `Albums`, `Tracks`, `Artists`, `Playlists`, `MixesRadio`, `Videos`), settings sub-tabs (`SettingsTab`: `Streaming`, `General`, `Account`, `About`), `NavigationHistory` (`back_stack` / `forward_stack`), track collections, albums, sorting criteria, pagination offsets, queue drag/settle state (`QueueDragState`, `QueueDragSettle`), loading flags, and error states. Supports server-side library totals displayed per tab, infinite scroll pagination with debounced chunk loading, and smooth scroll snap resets.
   * `PlaybackState` (`src/state/playback.rs`): Stores current position, volume, cover art handle, playback status, and quality tier. Incorporates a 1 Hz throttle on position updates to prevent flooding the Iced event loop with widget diffing and layout passes.
   * `PlaybackQueue` (`src/state/queue.rs`): Self-contained, serializable queue management:
     - Maintains context `tracks`, `current_index`, priority `manual_queue`, `current_manual_track`, `context_label`, and `history` stack.
     - Pure Rust Fisher-Yates shuffle permutation without third-party crates, anchored to the currently playing track.
     - 3-state repeat mode (`Off`, `All`, `Once`). `RepeatMode::Once` seamlessly re-triggers the current track upon natural end, but allows manual skip forward via `NextTrack`.
     - Supports moving, removing, and clearing items across both `Manual` and `Context` sections, plus `sanitize_after_load()` to validate persisted snapshots.

2. **Decoupled Stateless Views (`src/views/`):**
   * All view modules (`playback_bar.rs`, `collection.rs`, `favorites.rs`, `albums.rs`, `artists.rs`, `playlists.rs`, `queue.rs`, `search.rs`, `settings.rs`, `sidebar.rs`, `top_bar.rs`, `auth.rs`, `cards.rs`, `context_menu.rs`, `dropdown.rs`, `hover_preview.rs`, `modal.rs`, `overlay.rs`, `smooth_scroll.rs`, `tab_nav.rs`) are pure view functions or focused wrapper widgets taking read-only state references and emitting strongly-typed `Message`s from `src/message.rs`.
   * `tab_nav.rs` renders single-line horizontal tab navigation bars (`Collection`, `Search`, `ArtistDetail > Discography`) with compact count formatting (`[1.2k]`, `[15k]`), `Length::Shrink` sizing, `WIDTH_SAFETY_MARGIN`, adaptive spacing/typography, and an always-unbounded horizontal `scrollable` host so labels and counts never wrap onto two lines.
   * `collection.rs` unifies library navigation under a single `Collection` header with `tab_nav` (`Tracks`, `Albums`, `Artists`, `Playlists` enabled; unimplemented tabs dimmed with `COLOR_TEXT_DISABLED`).
   * `queue.rs` provides the dedicated Queue view (`Playing now`, `Next in queue`, and virtualized `Next from <context>`):
     - `QueueCardHover` renders unified card hover chrome (subtle teal border + 2px left accent bar while keeping track numbers visible and inline `icon_hoverable` buttons borderless).
     - `CardPressOrDrag` distinguishes single-click playback from press-and-drag reordering anywhere on the card (`CARD_DRAG_THRESHOLD_PX = 5.0 px`).
     - `QueueDragList` drives framerate-independent sibling slide animations (`RedrawRequested`), elevated `with_layer` floating card rendering, settle glides, and edge auto-scrolling.
   * `settings.rs` & `top_bar.rs` provide the multi-tab Settings view (`Streaming`, `General`, `Account`, `About`) and Back/Forward history navigation controls.
   * `search.rs` renders global catalog search across 5 virtualized tabs: `Top results` (horizontal `64x64 px` cards interleaved across categories), `Albums`, `Tracks` (no `#` column, inline favorite hearts, clickable multi-artist & album hover links), `Artists`, and `Playlists`, with infinite scroll pagination (`SEARCH_PAGE_SIZE = 50`), `request_id` stale-response dropping, and active-tab sliding-window cover caching.
   * `hover_preview.rs` renders floating `120x120 px` square album covers and circular artist portraits on full-height row-cell hover across all track tables, backed by bounded FIFO caches (`MAX_HOVER_CACHED_COVERS = 24`) and on-demand `TidalClient::get_artist` lookup.
   * `smooth_scroll.rs` wraps vertical `scrollable` views to smoothly interpolate discrete `ScrollDelta::Lines` wheel ticks via `window::Event::RedrawRequested` (0% CPU at idle, 1:1 touchpad `ScrollDelta::Pixels` passthrough, instant momentum cancellation on reversal, drag, `snap_to`, or overlays).
   * `context_menu.rs` & `overlay.rs` share track actions across grid right-click menus and the bottom playback bar `...` popup (`OverlayPlacement::AbovePoint`, omitting `Play next`), including a viewport-safe adjacent `Add to playlist` submenu (`Create new playlist`, `Show all playlists`, top 8 recent user playlists), searchable `All Playlists` modal, and `Duplicate` confirmation modal (`Cancel` / `Add Anyway`).
   * `artists.rs` provides:
     - `view_artist_grid`: Responsive grid of circular artist avatars and centered names with virtualized sliding-window cover caching and infinite pagination.
     - `view_artist_detail`: Profile header with large circular avatar, sanitized biography, Popular Tracks 4-column table (`#`, `Title`, `Album`, `Duration`), and Discography album grid sorted by release date descending (showing title and year, omitting redundant artist name).
   * `playback_bar.rs` renders centered symmetric transport controls (`[Shuffle] [Prev] [Play/Pause] [Next] [Repeat]`), a `700 px` max-width progress slider, multi-artist metadata (`artists_display()`), inline favorite heart + `...` menu buttons, a Queue toggle button, and a quality badge that navigates directly to `Settings > Streaming`.
   * Favorite tracks rows in `favorites.rs` do not render trailing or prefix arrows (no `~>`), highlighting only the track number and title in Studio Teal.
   * Table headers in `favorites.rs` render interactive sortable columns (`Title`, `Artist`, `Album`, `Date added`, `Duration`) with direction indicator arrows.
   * Album detail in `albums.rs` renders high-resolution cover art (240x240 px) and dual Play / Shuffle action buttons, cleanly taking over the viewport with Back navigation returning to `Collection > Albums` or `ArtistDetail`.

3. **Persistence & Graceful Exit (`src/storage/settings.rs`, `src/storage/queue.rs`):**
   * `UserSettings` (`settings.json`) atomically persists volume, mute state, quality tier, shuffle/repeat modes, smooth scrolling, restore-on-launch preference, library sort columns/directions, window geometry, and the last played track + exact millisecond offset (`last_track`, `last_position_ms`).
   * `storage::queue` (`queue.json`) atomically persists full `PlaybackQueue` snapshots (serialized async writes via mutex on queue mutations, synchronous flush on exit, and cleared on logout).
   * `main.rs` sets `exit_on_close_request: false` so `Message::WindowCloseRequested` synchronously flushes final settings and queue state and stops audio cleanly before exiting; active playback also persists throttled checkpoints every 5 seconds and immediately on track change, pause, or seek.
   * On launch (when `restore_playback_on_launch` is enabled), the saved queue, current track, cover art, and offset restore in `Stopped` state (no unsolicited auto-play) and resume directly at the saved offset when Play is pressed.

4. **Flyweight Vector Icons (`src/icons.rs`):**
   * Static SVG handles are cached with `OnceLock<Handle>` in `cached_handle` to avoid heap allocations and XML re-parsing on every UI render pass.

5. **Transparent Cursor Delegation (`src/pointer.rs`):**
   * `WithPointer` wraps interactive widgets and delegates `tag()`, `state()`, and `overlay()` directly to the underlying element, guaranteeing transparent overlay, popup, and tooltip rendering.

---

## 11. Next Session Roadmap & Future Work

1. **Playlist Track & Metadata Management:**
   * Support removing tracks from user-owned playlists, editing playlist titles/descriptions, and drag-reordering tracks within owned playlists.

2. **System Media Controls & Global Keyboard Shortcuts:**
   * Integrate OS media transport controls (Windows SMTC, Linux MPRIS, macOS Now Playing) and keyboard shortcuts (Space for play/pause, Next/Prev, volume, `Ctrl+F` for Search, `Alt+Left/Right` for history navigation).

3. **Gapless Playback & Next-Track Pre-Buffering:**
   * Resolve the next queued track's stream URL and pre-buffer ahead of track completion for instant, gapless transitions.

4. **Audio Output Device Selector & Live Stream Specs:**
   * Add output device selection (`cpal`/`rodio`) in `Settings > Streaming` and display live decoded format metadata (bit depth and sample rate).

5. **Remaining Collection & Sidebar Views:**
   * Implement `Mixes & Radio`, `Videos`, and `Save for Later`.
