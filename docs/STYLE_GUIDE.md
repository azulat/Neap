# Neap — UI Style Guide & Design System

## 1. Design Philosophy: Technical Brutalism

Neap embraces a **Technical Brutalism / Cyber-Acoustic Minimalist** aesthetic. Inspired by high-end studio monitoring hardware, digital audio workstations (DAWs), and terminal interfaces, the design emphasizes precision, high contrast, and zero-overhead efficiency.

### Core Tenets:
* **Pitch-Black Atmosphere:** True OLED `#000000` base with deep neutral grays (`#080808` - `#161616`) to maximize contrast, reduce visual fatigue, and maintain an ultra-clean studio vibe.
* **Sharp, Technical Geometry:** Strict `0px` to `2px` border radii. Components are rectangular, structured, and modular — evoking physical studio rack equipment and terminal monitors.
* **Monospaced Precision:** Monospaced typography for all track details, headers, timestamps, and parameters to ensure aligned tabular figures and technical authenticity.
* **Studio Teal Accents:** Calibrated `#00BFA5` used deliberately for active playback states, progress indicators, audio fidelity badges, and interactive feedback.
* **Native Lightweight Rendering:** Pure Iced styling without heavy web assets, canvas shaders, or decorative bloat, preserving the sub-40 MB RAM target.

---

## 2. Color Palette & Token System

### 2.1 Backgrounds & Surfaces
| Token Name | Hex Code | Iced `Color::from_rgb8` | Purpose |
|---|---|---|---|
| `BG_BASE` | `#000000` | `Color::from_rgb8(0, 0, 0)` | Window background, primary scroll area |
| `SURFACE_PANEL` | `#080808` | `Color::from_rgb8(8, 8, 8)` | Sidebar background, bottom player bar |
| `SURFACE_HOVER` | `#161616` | `Color::from_rgb8(22, 22, 22)` | Track row hover, list item hover |
| `SURFACE_ACTIVE` | `#1F1F1F` | `Color::from_rgb8(31, 31, 31)` | Selected item, pressed button background |
| `SURFACE_CARD` | `#0F0F0F` | `Color::from_rgb8(15, 15, 15)` | Grouping cards, input backgrounds |

### 2.2 Borders & Dividers
| Token Name | Hex Code | Iced `Color::from_rgb8` | Purpose |
|---|---|---|---|
| `BORDER_SUBTLE` | `#1A1A1A` | `Color::from_rgb8(26, 26, 26)` | Panel dividers, row separation lines |
| `BORDER_MEDIUM` | `#2D2D2D` | `Color::from_rgb8(45, 45, 45)` | Button outlines, input container outlines |
| `BORDER_ACCENT` | `#00BFA5` | `Color::from_rgb8(0, 191, 165)` | Focus rings, active component outlines |

### 2.3 Brand & Accent Colors
| Token Name | Hex Code | Iced `Color::from_rgb8` | Purpose |
|---|---|---|---|
| `ACCENT_TEAL` | `#00BFA5` | `Color::from_rgb8(0, 191, 165)` | Active track, progress bar fill, playhead |
| `ACCENT_TEAL_HOVER`| `#2DD4BF` | `Color::from_rgb8(45, 212, 191)` | Hover state on primary buttons / links |
| `ACCENT_TEAL_MUTED`| `#004D40` | `Color::from_rgb8(0, 77, 64)` | Slider track unfilled, subtle indicators |
| `BADGE_BG` | `#002420` | `Color::from_rgb8(0, 36, 32)` | Audio format badge background |

### 2.4 Typography & Content Foregrounds
| Token Name | Hex Code | Iced `Color::from_rgb8` | Purpose |
|---|---|---|---|
| `TEXT_PRIMARY` | `#EDEDED` | `Color::from_rgb8(237, 237, 237)` | Track titles, headers, modal text |
| `TEXT_SECONDARY` | `#8C8C8C` | `Color::from_rgb8(140, 140, 140)` | Artists, albums, column headers |
| `TEXT_MUTED` | `#4F4F4F` | `Color::from_rgb8(79, 79, 79)` | Inactive icons, track numbering, borders |
| `TEXT_ACCENT` | `#00BFA5` | `Color::from_rgb8(0, 191, 165)` | Playing track text, active tab, badges |

### 2.5 Tidal Quality Tier Tokens
| Token Name | Hex Code | Iced `Color::from_rgb8` | Purpose |
|---|---|---|---|
| `QUALITY_LOW` | `#8C8C8C` | `Color::from_rgb(0.55, 0.55, 0.55)` | Low tier (320 kbps AAC) - Neutral Gray |
| `QUALITY_HIGH` | `#00BFA5` | `Color::from_rgb8(0, 191, 165)` | High tier (16-bit 44.1kHz FLAC) - Studio Teal |
| `QUALITY_MAX` | `#EBB038` | `Color::from_rgb(0.92, 0.69, 0.22)` | Max tier (24-bit up to 192kHz Hi-Res FLAC) - Tidal Gold |

---

## 3. Typography & Hierarchy

### 3.1 Font Family
Neap embeds `WenQuanYi Micro Hei Mono` (~5.0 MB TrueType Collection) for an ultra-clean, high-performance technical monospace layout with broad international coverage:
* **Primary:** `WenQuanYi Micro Hei Mono` (embedded TTC font)
* **Coverage:** Latin, Greek, Cyrillic (Russian), Japanese (Hiragana, Katakana, Kanji), and Simplified & Traditional Chinese (~40,000+ glyphs) out of the box.
* **Shaping Strategy:**
  * Use `theme::text_shaping(s)` which defaults to `Shaping::Basic` for sub-microsecond rendering of Latin, Cyrillic, Japanese, and Chinese text, and dynamically switches to `Shaping::Advanced` only when a string contains complex scripts (e.g. Arabic, emoji).

```rust
pub const FONT_MONO: iced::Font = iced::Font::with_name("WenQuanYi Micro Hei Mono");
```

### 3.2 Casing & Style Rules
* **No All-Uppercase UI Text:** Never render user-facing UI text in ALL CAPS (including section badges, loading banners, error headings, quality labels, and buttons), and never apply `.to_uppercase()` / `.to_ascii_uppercase()` to track titles, artist names, album titles, or metadata. Preserve original catalog casing exactly as Tidal returns it.
* **Natural Title Case / Sentence Case:** Navigation items, headers, buttons, badges, and column titles use natural Title Case or Sentence case (e.g. `Favorite Tracks`, `Artist`, `Playlist`, `Low` / `High` / `Max`, `Searching Tidal catalog...`, `Log out`).

### 3.3 Type Scale
| Level | Size | Weight | Line Height | Application |
|---|---|---|---|---|
| **Display** | 20px - 22px | Bold | 26px - 28px | App header, major view titles, section titles (`Tracks`, `Albums`) |
| **Section** | 13px | Medium | 18px | Sidebar categories, table column headers |
| **Body Title** | 13px - 14px | Medium | 18px | Track title, modal title |
| **Body Muted** | 11px - 12px | Regular | 16px | Artist name, album name |
| **Technical Data**| 10px - 11px | Regular | 14px | Timestamps (`02:45 / 04:12`), Track `#`, Bitrate, Volume |

---

## 4. Layout Architecture (3-Zone Structure)

```text
┌─────────────────┬────────────────────────────────────────────────────────┐
│  Sidebar        │  Main Content Viewport                                 │
│  (Width: 220px) │  (Scrollable, OLED Pitch Black #000000)                │
│                 │                                                        │
│  Neap           │  Favorite Tracks [50]                                  │
│  ─────────────  │  ────────────────────────────────────────────────────  │
│  > Favorites    │  #   Title       Artist       Album  Date added    Time  │
│    Search       │  01  100%        Sonic Youth  Dirty  Oct 15, 2024  02:28 │
│    Playlists    │  02  Daydreamer  10 Years     Div..  Sep 28, 2024  03:32 │
│                 │                                                        │
├─────────────────┴────────────────────────────────────────────────────────┤
│  Bottom Playback Bar (Fixed, Height: 72px, Surface: #080808)             │
│  [■] Title - Artist  │  [⏮]  [ ▶ ]  [⏭]  01:23 ─────●──── 03:45 │ FLAC 🔊 │
└──────────────────────────────────────────────────────────────────────────┘
```

### 4.1 Zone 1: Fixed Left Sidebar
* **Width:** Fixed `220px`.
* **Background:** `SURFACE_PANEL` (`#080808`), right border `1px solid #1A1A1A`.
* **Sections:**
  1. **Brand Header:** `Neap` wordmark + status indicator dot (Studio Teal `●`).
  2. **Navigation List:**
     - `Favorites` (Default active view)
     - `Search`
     - `Playlists`
  3. **User Profile Section (Bottom):** Logged in Tidal user display name / ID + minimal `[Log out]` action.

### 4.2 Zone 2: Main Content Viewport
* **Background:** `BG_BASE` (`#000000`).
* **Padding:** `24px` horizontal, `20px` vertical.
* **Track Table Layout:**
  * 6-column technical grid:
    1. `#`: Fixed `32.0 px` (Track index, right/center aligned).
    2. `Title`: Dynamic `Length::FillPortion(3)` (Track title in Title Case).
    3. `Artist`: Dynamic `Length::FillPortion(2)` (`TEXT_SECONDARY`).
    4. `Album`: Dynamic `Length::FillPortion(2)` (`TEXT_SECONDARY`).
    5. `Date added`: Fixed `120.0 px` (`Oct 15, 2024` format, `TEXT_SECONDARY`).
    6. `Duration`: Fixed `50.0 px` (`MM:SS` tabular numerals, `TEXT_SECONDARY`).
  * **Sortable Column Headers:** Interactive click targets with directional indicators (`▲` / `▼`). Default favorites view is sorted by `Date added` descending.
  * **Precision Vertical Centering:**
    * Row height is strictly `38.0 px`.
    * To eliminate vertical drift and top-clumping in Iced, every text cell container must be configured with `.center_y(Length::Fixed(20.0)).clip(true)`.
    * The row content is wrapped in `container(track_content).width(Length::Fill).height(Length::Fill).center_y(Length::Fill)`.
    * The outer button uses `padding(Padding { top: 0.0, bottom: 0.0, left: 16.0, right: 16.0 })`.
    * Result: Symmetrical `9.0 px` margin above and below the `20.0 px` text line box.
  * **Zero-Wrap Text Invariant:** All table cells apply `theme::truncate_text(s)` which replaces standard spaces with Unicode Non-Breaking Space (`\u{00A0}`), forcing `cosmic_text` to truncate with ellipsis instead of wrapping into multiple lines.
  * **Row Styling:**
    * Border Radius: strictly `0px` (sharp rectangles).
    * Hover Background: `SURFACE_HOVER` (`#161616`).
    * Active Track: Track number `#` and title switch to `ACCENT_TEAL` (`#00BFA5`). No trailing arrows or `~>` symbols are displayed.

#### 4.2.1 Album Detail View
* **Cover Art:** Large `240x240 px` square with sharp `0px` border radius and `BORDER_SUBTLE` outline.
* **Dual Action Buttons:**
  * Sits directly beneath the album cover with matching combined width (`116 + 8 + 116 = 240 px`).
  * `[▶ Play]`: Fixed width `116.0 px`, Studio Teal background (`#00BFA5`), black text (`#000000`). High visual prominence.
  * `[🔀 Shuffle]`: Fixed width `116.0 px`, neutral dark background (`#161616`), text `#EDEDED`, border `1px solid #2D2D2D`. Low visual prominence.
* **Section Headers:** `Tracks` header rendered at `22 pt` bold (`#EDEDED`) with `16.0 px` bottom margin.

### 4.3 Zone 3: Fixed Bottom Playback Bar
* **Height:** Fixed `94px` (`PLAYBACK_BAR_HEIGHT`).
* **Background:** `SURFACE_PANEL` (`#080808`), top border `1px solid #1A1A1A`.
* **Columns:**
  * **Left (`FillPortion(3)`):**
    * Square Album Art: `57x57 px` (`COVER_SIZE`), border radius `0px` placeholder box.
    * Title Row: `TEXT_PRIMARY` (`#EDEDED`), 12px truncated cleanly, followed immediately by inline quick-action buttons (`22x22 px`) whenever a track is loaded:
      - Favorite Heart (`♡` / `♥`): toggles like/unlike for the current track.
      - More Options (`...`): opens the floating track options menu anchored upward (`OverlayPlacement::AbovePoint`) with the same actions as row right-click menus excluding `Play next`.
    * Artist: `TEXT_SECONDARY` (`#8C8C8C`), 11px, rendering all credited artists (`artists_display()`).
  * **Center (`FillPortion(4)`, Max Width `700px`):**
    * Playback Controls row: Symmetric 5-button technical cluster:
      `[🔀 Shuffle]` `[⏮ Prev]` `[ ▶ / ⏸ Play/Pause ]` `[⏭ Next]` `[🔁 Repeat]`
      - Play/Pause is perfectly centered with 2 controls on each side.
      - Repeat cycles 3 states: `Off` -> `All` (teal) -> `Once` (teal with circular badge `1` in top right) -> `Off`.
    * Progress Row:
      * Elapsed time (e.g. `01:42`) on the left (11px, `TEXT_MUTED`, 40px width).
      * Sharp technical horizontal slider (`WithPointer` cursor, `ACCENT_TEAL` fill).
      * Total track duration (e.g. `04:15`) on the right (11px, `TEXT_MUTED`, 40px width).
  * **Right (`FillPortion(3)`):**
    * Quality Tier Button: Tidal tier badge (`Low`, `High`, `Max`) with corresponding color token.
    * Volume Control: Mute toggle icon + horizontal slider (`WithPointer` cursor) + percentage (`0%` - `100%`).

### 4.4 Overlays, Hover Previews & Modals
* **Track Grid Hover Previews (`HoverPreview`):** Hovering an artist or album link inside any track table reveals a floating `120x120 px` preview (`0px` square frame for albums, `60px` circular frame for artist portraits) anchored above the cell with automatic downward flip near the top viewport edge and immediate dismissal on exit, scroll, or overlay activation.
* **Context Menus & Submenus (`OverlayHost`):**
  * Floating context menus isolate background hover (`Cursor::Unavailable`) and support an adjacent `Add to playlist` submenu (`240px` wide) with automatic left-side horizontal flip and vertical viewport clamping.
  * Submenu item order: `Create new playlist`, `Show all playlists`, divider, then up to 8 most recent user-owned playlists.
* **Brutalist Modals:** Centered dialogs over a dimmed backdrop (`rgba(0, 0, 0, 0.6)`) with sharp `0px` borders (`sort_menu_container`) for creating playlists/folders, searching all user playlists (`Show all playlists`), and confirming duplicate playlist additions (`Duplicate` — `"This track is already in your playlist"` with `Cancel` and `Add Anyway`).

---

## 5. Component Geometry & State Guidelines

### 5.1 Buttons & Interactive Controls
* **Geometry:** Rectangular, `border_radius: 0.0` or `1.0`.
* **Border:** `1px solid #1A1A1A` or `#2D2D2D` default.
* **States:**
  * **Normal:** Background `#0F0F0F` or `#080808`, Text `#EDEDED`, Border `#1A1A1A` / `#2D2D2D`.
  * **Hover:** Background `#161616`, Text `#FFFFFF` or `#00BFA5`, Border `#1A1A1A` / `#2D2D2D`.
  * **Pressed (Luminance Press):** Background `#0E0E0E` (recessed physical sink effect), Text `#EDEDED` or `#00BFA5`, Border `#1A1A1A`. Never flash full brand-colored borders on press.
  * **Disabled:** Background `#080808`, Text `#383838`, Border `transparent`.

### 5.2 Scrollbars (Dual-Width Minimalist System)
* **Rail:** Ultra-thin `2px` hairline (`#1A1A1A`).
* **Scroller Thumb:** `6px` centered interactive slider with `2px` margin (`10px` grab hit-box).
* **Color:** Neutral muted gray (`#4F4F4F`) in resting state, transitions to Studio Teal (`#00BFA5`) on hover or active dragging.
* **Gutter:** Embedded `12px` content spacing (`SCROLLBAR_GUTTER = 18.0 px` total reserved layout width) ensuring zero content overlap.

### 5.3 Sliders (Progress Bar & Volume)
* **Rail:** Height `3px`, Background `#1A1A1A`.
* **Fill Track:** Height `3px`, Color `#00BFA5`.
* **Thumb / Handle:** Rectangular handle (`width: 4px`, `height: 12px`, radius `0px`, color `#FFFFFF`), visible on hover or dragging.

### 5.4 Badges (Audio Quality)
* **Dimensions:** Height `18px`, Padding `2px 6px`.
* **Styling:** Border `1px solid #00BFA5`, Background `#002420`, Text `#00BFA5`, Font size `10px`, Monospaced.

---

## 6. Implementation Reference in Iced

This palette is structured as Rust constants in `src/theme.rs` to allow straightforward composition across Iced widgets:

```rust
use iced::Color;

pub struct ThemeColors;

impl ThemeColors {
    pub const BG_BASE: Color = Color::from_rgb(0.0, 0.0, 0.0);
    pub const SURFACE_PANEL: Color = Color::from_rgb(0.031, 0.031, 0.031); // #080808
    pub const SURFACE_HOVER: Color = Color::from_rgb(0.086, 0.086, 0.086); // #161616
    pub const SURFACE_ACTIVE: Color = Color::from_rgb(0.122, 0.122, 0.122); // #1F1F1F
    pub const BORDER_SUBTLE: Color = Color::from_rgb(0.102, 0.102, 0.102); // #1A1A1A
    pub const BORDER_MEDIUM: Color = Color::from_rgb(0.176, 0.176, 0.176); // #2D2D2D
    
    pub const ACCENT_TEAL: Color = Color::from_rgb(0.0, 0.749, 0.647);      // #00BFA5
    pub const ACCENT_TEAL_HOVER: Color = Color::from_rgb(0.176, 0.831, 0.749);// #2DD4BF
    pub const BADGE_BG: Color = Color::from_rgb(0.0, 0.141, 0.125);         // #002420

    pub const TEXT_PRIMARY: Color = Color::from_rgb(0.929, 0.929, 0.929);   // #EDEDED
    pub const TEXT_SECONDARY: Color = Color::from_rgb(0.549, 0.549, 0.549); // #8C8C8C
    pub const TEXT_MUTED: Color = Color::from_rgb(0.31, 0.31, 0.31);        // #4F4F4F
}
```
