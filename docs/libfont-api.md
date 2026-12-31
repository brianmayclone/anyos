# anyOS Font Library (libfont) API Reference

The **libfont** shared library provides TrueType font loading and text rendering into pixel buffers. It supports greyscale and LCD subpixel anti-aliasing with **size-adaptive gamma correction** for optimal readability on dark backgrounds.

**Format:** ELF64 shared object (.so), loaded on demand via `SYS_DLL_LOAD`
**Load Address:** `0x05000000`
**Exports:** [list](../libs/libfont/exports.def)
**Client crate:** `libfont_client` (uses `dynlink::dl_open` / `dl_sym`)

## fontd — Font Server Architecture

System fonts are managed by the **fontd** daemon (`system/daemons/fontd/`). fontd loads TTF files from `/System/fonts/` into shared memory (SHM) on demand. All processes share the same physical font data pages — fonts are loaded exactly **once** from disk regardless of how many processes use them.

### Boot sequence

1. **Compositor spawns fontd** before calling `libfont_client::init()`
2. **Compositor subscribes** to the `"fontd"` event channel before spawning fontd (avoids race)
3. **fontd creates** the `"fontd"` channel and emits `EVT_FONTD_READY` (0x6000)
4. **Compositor receives** the ready signal, then calls `font_init()`
5. **`font_init()`** requests inter-regular.ttf and jetbrains-mono.ttf from fontd (immediate load)
6. **Bold, thin, italic, emoji** are registered as lazy — loaded on first use

### Font loading flow

```
Client process                    fontd
     |                              |
     |--- CMD_LOAD_BY_NAME -------->|   (filename in SHM, e.g. "inter-regular.ttf")
     |                              |
     |                         [check cache]
     |                              |--- cache hit: return existing SHM ID
     |                              |--- cache miss: read from /System/fonts/,
     |                              |    create SHM, copy data, cache it
     |                              |
     |<-- EVT_FONT_READY ----------|   (shm_id, data_size)
     |                              |
     |--- shm_map(shm_id) -------> kernel
     |<-- virtual address ---------|
     |                              |
     | TtfFont::parse_static(data)  |   (zero-copy, data lives in SHM)
```

### fontd IPC Protocol (event channel: `"fontd"`)

#### CMD_LOAD_BY_NAME (0x6001)
Load a system font by filename from `/System/fonts/`.

| Field | Description |
|-------|-------------|
| evt[0] | `0x6001` |
| evt[1] | requester sub_id (for directed response) |
| evt[2] | shm_id containing filename (null-terminated, e.g. `"inter-regular.ttf\0"`) |

#### CMD_LOAD_BY_PATH (0x6003)
Load a font by absolute path (for user-installed fonts).

| Field | Description |
|-------|-------------|
| evt[0] | `0x6003` |
| evt[1] | requester sub_id |
| evt[2] | shm_id containing full path (null-terminated) |

#### EVT_FONT_READY (0x6002) — Response
Sent back to the requester after loading.

| Field | Description |
|-------|-------------|
| evt[0] | `0x6002` |
| evt[1] | shm_id with font data (0 = failed) |
| evt[2] | data size in bytes |

#### CMD_LIST_FONTS (0x6005)
List all available system fonts.

| Field | Description |
|-------|-------------|
| evt[0] | `0x6005` |
| evt[1] | requester sub_id |

Response: `EVT_FONT_LIST` (0x6006) with shm_id containing newline-separated filenames.

### fontd source structure

```
system/daemons/fontd/
├── src/
│   ├── main.rs       — Event loop, spawns cache, emits EVT_FONTD_READY
│   ├── protocol.rs   — IPC command dispatch, SHM string I/O
│   ├── cache.rs      — Path → SHM-ID cache (64 slots, lifetime of fontd)
│   └── loader.rs     — Read font file from disk into SHM region
├── build.rs
└── Cargo.toml
```

### Fallback behavior

If fontd is not running (e.g. early boot, host build), libfont falls back to loading fonts directly from disk via `read_file("/System/fonts/...")`. This means the system is always functional, just slower without fontd because each process loads its own copy.

---

## Getting Started

### Dependencies

```toml
[dependencies]
anyos_std = { path = "../../libs/stdlib" }
libfont_client = { path = "../../libs/libfont_client" }
```

### Example

```rust
use libfont_client as font;

// Initialize (connects to fontd, loads system fonts via SHM)
font::init();

// Measure text
let (w, h) = font::measure(0, 13, "Hello, World!");

// Render into ARGB8888 buffer
let mut pixels = vec![0u32; 200 * 30];
font::draw_string_buf(&mut pixels, 200, 30, 0, 0, 0xFFFFFFFF, 0, 13, "Hello, World!");
```

---

## Functions

### `init()`

Initialize the font subsystem. Loads `libfont.so` via `dl_open`, resolves symbols, and calls `font_init()` which:
1. Connects to the `"fontd"` event channel
2. Requests inter-regular.ttf (ID 0) and jetbrains-mono.ttf (ID 4) immediately via SHM
3. Registers bold, thin, italic, and emoji as lazy (loaded on first use)
4. Falls back to direct disk loading if fontd is not available
5. Initializes gamma correction LUTs and auto-detects subpixel capability

Must be called once before any other font operations. Returns `true` on success.

#### Gamma Correction

During init, two 256-byte lookup tables are computed for size-adaptive gamma correction:

| Font Size | LUT | Effect |
|-----------|-----|--------|
| ≤ 14 px | Strong (`GAMMA_LUT_S`) | ~50% coverage boost for thin strokes |
| 15–24 px | Moderate (`GAMMA_LUT_M`) | ~33% boost — balanced readability |
| > 24 px | Identity (no LUT) | Large text has sufficient stroke width |

---

### `load(path) -> Option<u32>`

Load a custom TTF font from a filesystem path (reads from disk).

| Parameter | Type | Description |
|-----------|------|-------------|
| path | `&str` | Filesystem path to `.ttf` file |
| **Returns** | `Option<u32>` | Font ID on success, `None` on failure |

Font IDs 0–5 are the system fonts (see table below).

---

### `load_data(data) -> Option<u32>`

Load a custom TrueType/sfnt font from raw byte data in memory (no disk I/O).

| Parameter | Type | Description |
|-----------|------|-------------|
| data | `&[u8]` | Raw TrueType/sfnt font data |
| **Returns** | `Option<u32>` | Font ID on success, `None` on failure |

Useful for loading fonts from archives, network responses, or embedded resources.

#### Webfont container fallback

`load_data()` intentionally rejects WOFF and WOFF2 containers for now. The
in-tree WOFF2 converter is not complete enough for transformed production
webfonts yet; registering a partially reconstructed face can make normal text
render as stray lines or missing glyphs. Failing closed is the safer behavior:
web callers should keep the CSS family unregistered and continue with the next
family in the `font-family` list, or with the system aliases such as
`sans-serif`, `serif`, and `monospace`.

The next step is to re-enable WOFF2 only after decompression, table transform
reconstruction, metrics, and glyph rendering validate against real sites such
as google.de, heise.de, focus.de, and bild.de.

---

### `unload(font_id)`

Unload a previously loaded font and free its memory.

| Parameter | Type | Description |
|-----------|------|-------------|
| font_id | `u32` | Font ID returned by `load()` |

---

### `measure(font_id, size, text) -> (u32, u32)`

Measure the pixel dimensions of rendered text without drawing.

| Parameter | Type | Description |
|-----------|------|-------------|
| font_id | `u32` | Font ID (0 = system font) |
| size | `u16` | Font size in pixels |
| text | `&str` | Text string to measure |
| **Returns** | `(u32, u32)` | (width, height) in pixels |

---

### `draw_string_buf(buf, buf_w, buf_h, x, y, color, font_id, size, text)`

Render text into an ARGB8888 pixel buffer with alpha-blended anti-aliasing.

| Parameter | Type | Description |
|-----------|------|-------------|
| buf | `*mut u32` | Target pixel buffer (ARGB8888) |
| buf_w | `u32` | Buffer width in pixels |
| buf_h | `u32` | Buffer height in pixels |
| x, y | `i32` | Top-left position to start rendering |
| color | `u32` | Text color (ARGB8888, e.g. `0xFFFFFFFF` = white) |
| font_id | `u32` | Font ID (0 = system font) |
| size | `u16` | Font size in pixels |
| text | `&str` | Text string to render |

---

### `draw_string_buf_clipped(...)`

Same as `draw_string_buf` but with clip rectangle (clip_x, clip_y, clip_r, clip_b).

---

### `line_height(font_id, size) -> u32`

Get the line height for a font at a given size.

| Parameter | Type | Description |
|-----------|------|-------------|
| font_id | `u32` | Font ID (0 = system font) |
| size | `u16` | Font size in pixels |
| **Returns** | `u32` | Line height in pixels |

---

### `set_subpixel(enabled)`

Override the auto-detected subpixel rendering setting.

| Parameter | Type | Description |
|-----------|------|-------------|
| enabled | `bool` | `true` = LCD subpixel, `false` = greyscale only |

---

## System Fonts

| ID | Font | File | Size | Loading |
|----|------|------|------|---------|
| 0 | Inter | inter-regular.ttf | 0.4 MB | Immediate (via fontd SHM) |
| 1 | Inter Bold | inter-bold.ttf | 0.4 MB | Lazy (on first use) |
| 2 | Inter Light | inter-light.ttf | 0.4 MB | Lazy |
| 3 | Inter Italic | inter-italic.ttf | 0.4 MB | Lazy |
| 4 | JetBrains Mono | jetbrains-mono.ttf | 0.2 MB | Immediate (via fontd SHM) |
| 5 | Noto Color Emoji | NotoColorEmoji.ttf | 11 MB | Lazy |
| 6 | DejaVu Sans | dejavu-sans.ttf | 0.7 MB | Lazy |
| 7 | EB Garamond | eb-garamond.ttf | 0.9 MB | Lazy, serif for books |

**Immediate fonts** (Inter + mono) are loaded at startup so text rendering works without delay.
**Lazy fonts** are loaded on first access — bold when bold text is first rendered, emoji when an emoji glyph is first encountered.

All fonts are served from fontd via shared memory. Each font file is read from disk exactly once, regardless of how many processes use it.

Inter and Noto Color Emoji are used unchanged. JetBrains Mono is the variant
without ligatures. All three are under the SIL Open Font License 1.1.
DejaVu Sans is unchanged too and under the free licences of Bitstream Vera and
Arev. It only shows characters that a text's own font and Inter lack: symbols
such as `☰` and `✔`, phonetic letters and further scripts. The
licence texts lie next to the fonts, the sources are listed in
`third_party/ORIGINS.md`. Only add fonts that may be redistributed.

## Text rendering

- **Positions:** The pen keeps fractions of a pixel. Glyphs start at the nearest
  quarter pixel up to 40 px and at whole pixels above. Widths from `measure()`
  are rounded once per line, so measure a run as a whole instead of adding up
  single characters.
- **Fixed-pitch fonts** advance by whole pixels, so a column is `n` times the
  width of one character.
- **Kerning:** Pair adjustments of the GPOS `kern` feature (`kerning.rs`).
- **Grid fitting:** Up to 48 px the baseline, x-height, cap height and horizontal
  strokes are moved onto pixel rows (`grid_fit.rs`). Horizontal positions keep
  the design of the font. Faces without Latin letters are left alone.
- **Missing characters** come from the emoji font, then from the other system
  face, for example box drawing in the interface font.

## Architecture

```
                  ┌──────────┐
                  │  fontd   │  (system daemon, started by compositor)
                  │          │
                  │ SHM pool │  inter-regular.ttf → SHM #2
                  │          │  jetbrains-mono.ttf → SHM #4
                  │          │  inter-bold.ttf → SHM #27 (lazy)
                  └────┬─────┘
                       │ IPC (event channel "fontd")
          ┌────────────┼────────────┐
          │            │            │
    ┌─────┴─────┐ ┌───┴───┐ ┌─────┴─────┐
    │Compositor │ │ Dock  │ │  Finder   │  ...
    │           │ │       │ │           │
    │ libfont.so│ │libfont│ │ libfont   │
    │ (per-proc)│ │(.so)  │ │ (.so)     │
    │           │ │       │ │           │
    │ shm_map(2)│ │shm(2) │ │ shm(2)   │  ← same physical pages
    └───────────┘ └───────┘ └───────────┘
```

- **fontd**: Daemon that owns font SHM regions. Loads fonts from disk on first request, caches them for the lifetime of the process. Supports up to 64 cached fonts.
- **libfont.so**: Per-process DLL. Each process has its own FontManager, glyph cache, and gamma LUTs, but font **data** is shared via SHM.
- **libfont_client**: Thin wrapper crate that loads libfont.so and provides safe Rust types.
- **libanyui.so**: Loads libfont.so internally for text rendering in controls. Triggers `ensure_init()` → `font_init()` on first text draw.

## Weights and widths of variable fonts

`libfont_client::cut(font_id, weight, width) -> Option<u32>` (export `font_cut`)
gives another cut of a loaded TrueType font with a `wght` or `wdth` axis as a
font of its own. The width is in percent, 100 for the usual one. The file is kept once. `unload` of any of them removes all. `None`
means that the font has one cut only, or that the system library is older.
Other axes stay at their default.

`libfont_client::join(font_id, other) -> bool` (export `font_join`) completes a
font with a further file of the same typeface. Characters that `font_id` lacks
come from `other` before any system font. `false` means that one of the fonts is
unknown or that the system library is older.

`libfont_client::load_all()` loads every font of the system at once, for a
program that then gives up its access to files, and returns `false` with an
older system library. `system_count() -> u32` (export
`font_system_count`) tells how many there are, 0 with an older system library.

`libfont_client::measure_fine(font_id, size, text) -> (i32, u32)` (export
`font_measure_fine`) gives the width in 1/256 of a pixel. Add these up and round
once when words of a line are measured one by one.

`libfont_client::exact_size(hundredths) -> u16` makes a size such as 15.6 px for
every function that takes a size: bit 15 is set and the rest is the size in 1/64
of a pixel. Letters of fixed-pitch fonts keep the width of their design with it,
while whole sizes round them to cells of whole pixels. System libraries without
`font_measure_fine` get whole pixels.
