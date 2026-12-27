//! libwebview — HTML rendering library for anyOS.
//!
//! Renders HTML content into a single Canvas pixel buffer for static content
//! (text, backgrounds, borders, images) and uses persistent libanyui controls
//! only for interactive form elements (TextField, Checkbox, etc.).
//!
//! # Usage
//! ```rust,ignore
//! use libwebview::WebView;
//!
//! let mut wv = WebView::new(800, 600);
//! parent_view.add(&wv.scroll_view());
//! wv.scroll_view().set_dock(libanyui_client::DOCK_FILL);
//! wv.set_html("<h1>Hello World</h1><p>This is rendered with real controls.</p>");
//! ```

#![cfg_attr(not(feature = "host"), no_std)]

extern crate alloc;
pub mod url_privacy;
#[cfg(all(test, feature = "host"))]
mod frame_time;
#[cfg(all(test, feature = "host"))]
mod scroll_tests;
#[cfg(all(test, feature = "host"))]
mod selection_tests;
#[cfg(all(test, feature = "host"))]
mod layout_metrics_tests;

// ═══════════════════════════════════════════════════════════
// Debug logging macro — enabled by `debug_surf` feature flag
// ═══════════════════════════════════════════════════════════

/// Debug logging macro for the Surf browser pipeline.
/// Compiles to a no-op when the `debug_surf` feature is not enabled.
#[cfg(feature = "debug_surf")]
#[macro_export]
macro_rules! debug_surf {
    ($($arg:tt)*) => {
        anyos_std::println!("{}", $crate::url_privacy::diagnostic(&alloc::format!($($arg)*)));
    };
}

#[cfg(not(feature = "debug_surf"))]
#[macro_export]
macro_rules! debug_surf {
    ($($arg:tt)*) => {};
}

/// Return current stack pointer (approximate) for debug tracing.
#[cfg(feature = "debug_surf")]
#[inline(always)]
pub fn debug_rsp() -> u64 {
    let rsp: u64;
    unsafe {
        core::arch::asm!("mov {}, rsp", out(reg) rsp);
    }
    rsp
}

/// Return current heap break position for debug tracing.
#[cfg(feature = "debug_surf")]
pub fn debug_heap_pos() -> u64 {
    // sbrk(0) returns current break without changing it.
    anyos_std::process::sbrk(0) as u64
}

#[macro_use]
mod thread_slot;
mod animated_styles;
mod animation;
mod rare;
pub mod css;
mod nodes;
pub mod sandbox;
mod scroll_anchor;
mod sheet_nodes;
mod doctype;
pub mod dom;
pub mod file_input;
mod fonts;
mod platform_fonts;
mod late;
mod hit_test;
mod hover;
mod transitions;
mod fragment;
pub mod html;
pub mod inline_svg;
pub mod svg_document;
mod svg_text;
pub mod js;
pub mod layout;
mod renderer;
pub mod style;
mod xml;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use libanyui_client::{self as ui};

// The embedder supplies its platform appearance preference. Headless callers
// retain the light default without needing a compositor connection.
static PREFER_DARK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Set the platform color scheme preference for subsequently evaluated media queries.
pub fn set_preferred_color_scheme(dark: bool) {
    PREFER_DARK.store(dark, Ordering::Relaxed);
}

pub(crate) fn prefers_dark_color_scheme() -> bool {
    PREFER_DARK.load(Ordering::Relaxed)
}

pub use layout::{FormFieldKind, LayoutBox};
pub use renderer::{Drawing, FormControl, HitKind, ImageCache, ImageEntry, SvgRenderer};
#[cfg(target_os = "none")]
pub use renderer::prepare_gpu_paint;
use style::{Display, FloatVal, Position, TextAlignVal};

#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_init() {}

#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_load(_path_ptr: *const u8, _path_len: u32) -> u32 {
    0
}

#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_load_data(_data_ptr: *const u8, _data_len: u32) -> u32 {
    0
}

#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_unload(_font_id: u32) {}

/// A size as the font library gets it, in 1/64 of a pixel.
#[cfg(all(test, feature = "host"))]
fn font_parts(size: u16) -> u32 {
    if size & 0x8000 != 0 { (size & 0x7FFF) as u32 } else { size as u32 * 64 }
}

#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_measure_string(
    _font_id: u32,
    size: u16,
    _text: *const u8,
    len: u32,
    out_w: *mut u32,
    out_h: *mut u32,
) {
    unsafe {
        if !out_w.is_null() {
            *out_w = len.saturating_mul(font_parts(size)) / 128;
        }
        if !out_h.is_null() {
            *out_h = (font_parts(size) + 32) / 64;
        }
    }
}

#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_measure_fine(_font_id: u32, size: u16, _text: *const u8, len: u32, out_w: *mut i32, out_h: *mut u32) {
    unsafe {
        *out_w = (len.saturating_mul(font_parts(size)) as i32).saturating_mul(2);
        *out_h = (font_parts(size) + 32) / 64;
    }
}

#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_draw_string_buf(
    _buf: *mut u32,
    _buf_w: u32,
    _buf_h: u32,
    _x: i32,
    _y: i32,
    _color: u32,
    _font_id: u32,
    _size: u16,
    _text: *const u8,
    _len: u32,
) {
}

#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_line_height(_font_id: u32, size: u16) -> u32 {
    (font_parts(size) + 32) / 64
}

#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_set_subpixel(_enabled: u32) {}

/// Every letter is a box, half as wide as high. A blank has no shape.
#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_glyph_outline(_font_id: u32, letter: u32, out: *mut i16, room: u32) -> u32 {
    let all = [1000i16, 500, 0, 0, 1, 500, 0, 1, 500, 700, 1, 0, 700, 3];
    let count = if letter == 32 { 2 } else { all.len() };
    if room as usize >= count {
        unsafe { core::ptr::copy_nonoverlapping(all.as_ptr(), out, count) };
    }
    count as u32
}

/// Font 5000 is variable. Its cuts are numbered by weight and width.
#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_cut(font_id: u32, weight: u32, width: u32) -> u32 {
    if font_id == 5000 { font_id + weight + width * 1000 } else { u32::MAX }
}

#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_join(_font_id: u32, _other: u32) -> u32 {
    1
}

#[cfg(all(test, feature = "host"))]
#[no_mangle]
pub extern "C" fn font_ascent(_font_id: u32, size: u16) -> u32 {
    (font_parts(size) + 32) / 64 * 4 / 5
}

/// Detached JavaScript execution state.
///
/// Surf can temporarily move this bundle to a background worker so large
/// scripts do not monopolize the UI thread. The state is returned to the
/// originating `WebView` with `finish_js_execution_state`.
pub struct JsExecutionState {
    dom: dom::Dom,
    runtime: js::JsRuntime,
    url: String,
}

impl JsExecutionState {
    /// Time spent on layouts that scripts asked for since the program started.
    pub fn forced_layout_ms() -> u32 {
        js::forced::total_ms()
    }

    /// Scope cancellation to the detached worker execution.
    pub fn set_cancellation(&mut self, signal: Option<Arc<core::sync::atomic::AtomicBool>>) {
        self.runtime.engine().vm().set_cancellation(signal);
    }

    pub fn execute_script_source(&mut self, script: String) {
        self.execute_script_at(None, script);
    }

    pub fn execute_script_at(&mut self, slot: Option<usize>, script: String) {
        self.execute_script_with_hook(slot, script, None);
    }

    pub fn execute_script_with_hook(&mut self, slot: Option<usize>, script: String,
        hook: Option<libjs::StatementHook>) {
        self.runtime.execute_with_hook(
            &self.dom,
            &self.url,
            &[script],
            js::ScriptExecutionLimits {
                max_scripts: 1,
                max_script_bytes: None,
                step_limit: None,
            },
            &[slot],
            hook,
        );
    }

    pub fn run_timers_with_budget(&mut self, delta_ms: u64, callback_budget: usize) -> usize {
        self.runtime
            .tick_with_budget(&self.dom, delta_ms, callback_budget)
    }

    /// Route server-sent events through the detached document and JS realm.
    pub fn event_source_opened(&mut self, id: u64) {
        self.runtime.event_source_opened(&self.dom, id);
    }

    pub fn event_source_bytes(&mut self, id: u64, bytes: &[u8]) {
        self.runtime.event_source_bytes(&self.dom, id, bytes);
    }

    pub fn event_source_error(&mut self, id: u64, retry: bool) {
        self.runtime.event_source_error(&self.dom, id, retry);
    }

    /// Run the handlers for something that happened on a WebSocket.
    pub fn socket_event(&mut self, id: u64, event: js::websocket::Event) {
        self.runtime.socket_event(&self.dom, id, event);
    }

    /// Process up to six additional HTTP, image or overdue timer tasks on a detached
    /// worker before handing the document back to layout.
    pub fn run_worker_tasks(&mut self, delta_ms: u64, callback_budget: usize) -> usize {
        // Each turn ends with a layout. Icons arrive by the dozen, so
        // take what the time limit of the burst allows.
        self.runtime.tick_with_http_burst(&self.dom, delta_ms, callback_budget, 32)
    }

    pub fn has_pending_js_work(&self) -> bool {
        self.runtime.has_pending_js_work()
    }

    /// Replacing child pixels and changing only these paint properties
    /// cannot introduce an image URL, SVG or iframe in the parent document.
    pub fn has_only_visual_style_updates(&self) -> bool {
        if self.runtime.mutations.is_empty() {
            return self.has_prepared_child_snapshot();
        }
        self.runtime.mutations.iter().all(|m| {
            matches!(m, js::DomMutation::SetStyleProperty { property, .. }
                if matches!(property.as_str(), "opacity" | "transform" | "background-color"))
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MutationImpact {
    None,
    Paint,
    LayoutReuseStyles,
    LayoutRestyle,
}

#[derive(Default)]
struct ImageUsageCacheEntry {
    requires_layout_refresh: bool,
    node_ids: Vec<usize>,
    lazy_node_ids: Vec<usize>,
}

#[derive(Clone, Copy)]
struct PendingSmoothScroll {
    node_id: usize,
    start_top: i32,
    start_left: i32,
    target_top: i32,
    target_left: i32,
    elapsed_ms: u32,
    duration_ms: u32,
}

struct IncrementalRelayoutPlan {
    parent_node: usize,
    target_nodes: Vec<usize>,
    rebuild_parent_children: bool,
}

/// Keep the current layout's font table alive during late tile rendering,
/// even if its WebView moved. Font updates clone only a shared table.
type WebFonts = Vec<(String, u32, bool, u32)>;
#[derive(Clone)]
struct ActiveFonts {
    page: Arc<WebFonts>,
    system: Arc<WebFonts>,
}

impl ActiveFonts {
    fn lookup(&self, family: &str, weight: u32, italic: bool) -> Option<u32> {
        choose_web_font(&self.page, family, weight, italic)
            .or_else(|| choose_web_font(&self.system, family, weight, italic))
    }
}
thread_slot!(static WEB_FONT_MAP: ActiveFonts);

/// Monotonic counter bumped whenever the web-font registry changes (a font is
/// registered/replaced, or the registry is cleared on navigation).  The
/// persistent text-measurement cache stores the generation it was built under
/// and discards itself when this changes — a given `custom_font_id` can map to
/// different font data across navigations (libfont handles are reused), so
/// measured advance widths must not survive a registry change.
static FONT_GENERATION: AtomicU64 = AtomicU64::new(1);

/// Current web-font registry generation (see `FONT_GENERATION`).
pub fn font_generation() -> u64 {
    FONT_GENERATION.load(Ordering::Relaxed)
}

fn bump_font_generation() {
    FONT_GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// HTML attributes that style resolution reads directly (UA overrides,
/// presentational hints, and the backing state of structural/form pseudo-class
/// matching), independent of any author selector.  A change to one of these
/// must re-resolve computed styles.  Derived from the attribute reads in
/// `style/engine/resolve.rs` and `style/engine/selectors.rs`; `class`, `id`,
/// and `style` are handled separately in `attribute_change_requires_style_recalc`.
/// Kept over-inclusive on purpose — a redundant restyle is far cheaper than a
/// missed one.
const STYLE_AFFECTING_ATTRS: &[&str] = &[
    "align",
    "checked",
    "\0defined",
    "contenteditable",
    "controls",
    "dir",
    "disabled",
    "height",
    "hidden",
    "indeterminate",
    "lang",
    "media",
    "multiple",
    "name",
    "open",
    "placeholder",
    "readonly",
    "rel",
    "required",
    "selected",
    "type",
    "value",
    "width",
    "data-collapse-target",
    "is-open",
];

fn attr_is_style_affecting(name_lower: &str) -> bool {
    STYLE_AFFECTING_ATTRS.contains(&name_lower)
}

const SYNTHETIC_AHEM_FONT_ID: u32 = u32::MAX - 1;
const SYNTHETIC_CONDENSED_FONT_ID: u32 = u32::MAX - 2;
const SYNTHETIC_NARROW_FONT_ID: u32 = u32::MAX - 3;
const SYNTHETIC_EXTRA_CONDENSED_FONT_ID: u32 = u32::MAX - 4;
const JS_TIMER_CALLBACK_BUDGET: usize = 2;
const JS_QUIET_TIMER_TICKS_BEFORE_THROTTLE: u32 = 10;
const JS_QUIET_TIMER_THROTTLE_MS: u64 = 500;

fn font_family_contains_ahem(family: &str) -> bool {
    family.split(',').any(|part| {
        part.trim().trim_matches('\'').trim_matches('"').trim().eq_ignore_ascii_case("ahem")
    })
}

fn synthetic_condensed_font_for_family(_family: &str) -> Option<u32> {
    // Width synthesis is disabled. Squeezing a regular face to 62-76% to
    // emulate unavailable narrow/condensed families (CSS `font-stretch` has
    // no synthesis per css-fonts-4 §5.2) made dense bold text unreadable:
    // combined with synthetic-bold smearing, word spaces shrank to under a
    // pixel (bild.de article text rendered with no visible spaces at all).
    // Real browsers fall back to the next family of the list at its natural
    // width — do the same.
    None
}

/// Look up a web font ID by family name (called from renderer/layout).
/// `family` may be a single name or a comma-separated CSS font-family list
/// like `"Georgia, 'Times New Roman', serif"`.
/// Tries each name in order; returns the first registered match.
pub fn lookup_web_font(family: &str) -> Option<u32> {
    lookup_web_font_variant(family, 400, false)
}

/// Look up a web font ID by CSS family list and coarse style.  Modern pages
/// commonly register many @font-face rules for one family (Inter 300..900,
/// Roboto 400/700, etc.).  Keeping only the first face makes bold text render
/// with a light cut plus synthetic emboldening, which is visibly wrong.
pub fn lookup_web_font_variant(family: &str, target_weight: u32, italic: bool) -> Option<u32> {
    if font_family_contains_ahem(family) {
        return Some(SYNTHETIC_AHEM_FONT_ID);
    }
    WEB_FONT_MAP.with_borrow(|fonts| {
        let Some(map) = fonts else {
            return synthetic_condensed_font_for_family(family);
        };
        if map.page.is_empty() && map.system.is_empty() {
            return synthetic_condensed_font_for_family(family);
        }
        // Compare in place. Nested inline layout can ask for the same
        // family thousands of times without changing the tables.
        if let Some(id) = map.lookup(family, target_weight, italic) {
            return Some(id);
        }
        // Parse comma-separated list and try each entry.
        for part in family.split(',') {
            let name = part.trim().trim_matches('\'').trim_matches('"').trim();
            if name.is_empty() || name.len() == family.len() {
                continue;
            }
            if let Some(id) = map.lookup(name, target_weight, italic) {
                return Some(id);
            }
            // If a page asks for a narrow/condensed family that we could not
            // load (for example unsupported WOFF/CFF data), synthesize that
            // width before falling through to a later generic `sans-serif`.
            // This keeps flex/intrinsic sizing close to the author's intent.
            if let Some(id) = synthetic_condensed_font_for_family(name) {
                return Some(id);
            }
        }
        synthetic_condensed_font_for_family(family)
    })
}

fn choose_web_font(
    map: &[(String, u32, bool, u32)],
    family: &str,
    target: u32,
    italic: bool,
) -> Option<u32> {
    let (target_weight, target_width) = fonts::weight_and_width(target);
    let mut best: Option<(u32, u32)> = None;
    for (entry_family, entry_weight, entry_italic, font_id) in map {
        if !entry_family.eq_ignore_ascii_case(family) {
            continue;
        }
        let italic_penalty = if *entry_italic == italic { 0 } else { 10_000 };
        // https://www.w3.org/TR/css-fonts-4/#font-style-matching
        let (weight, width) = fonts::weight_and_width(*entry_weight);
        // The width counts first. Narrow text rather takes a narrower font.
        let other_side = width != target_width && (width < target_width) != (target_width <= 100);
        let width_penalty = (width.abs_diff(target_width) + if other_side { 200 } else { 0 }) * 100_000;
        let distance = weight.abs_diff(target_weight);
        let wrong_side = match target_weight {
            400..=500 if weight > target_weight && weight <= 500 => 0,
            400..=500 if weight < target_weight => 1_000,
            400..=500 if weight > target_weight => 2_000,
            501.. if weight < target_weight => 1_000,
            ..400 if weight > target_weight => 1_000,
            _ => 0,
        };
        let score = width_penalty + italic_penalty + wrong_side + distance;
        if score == 0 {
            return Some(*font_id);
        }
        if best
            .map(|(best_score, _)| score < best_score)
            .unwrap_or(true)
        {
            best = Some((score, *font_id));
        }
    }
    best.map(|(_, font_id)| font_id)
}

/// Styles that the chosen face lacks and the renderer has to imitate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontSynthesis {
    pub bold: bool,
    pub italic: bool,
}

/// https://www.w3.org/TR/css-fonts-4/#font-synthesis-intro
pub(crate) fn font_synthesis(font_id: u32, bold: bool, italic: bool) -> FontSynthesis {
    if !bold && !italic {
        return FontSynthesis::default();
    }
    if font_id == 0 || is_synthetic_condensed_font_id(font_id) {
        // The interface font has a bold and an italic face, but not both.
        return FontSynthesis { bold: false, italic: bold && italic };
    }
    let (weight, slanted) = WEB_FONT_MAP.with_borrow(|fonts| {
        let map = fonts.as_ref()?;
        map.page.iter().chain(map.system.iter()).find(|entry| entry.3 == font_id).map(|entry| (entry.1 & 0xFFFF, entry.2))
    }).unwrap_or((400, false));
    FontSynthesis { bold: bold && weight < 600, italic: italic && !slanted }
}

pub fn is_ahem_font_id(font_id: u32) -> bool {
    if font_id == SYNTHETIC_AHEM_FONT_ID {
        return true;
    }
    // Asked for every measured word.
    if font_id == 0 || !AHEM_LOADED.load(core::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    WEB_FONT_MAP.with_borrow(|fonts| {
        let Some(map) = fonts else { return false };
        map.page.iter().chain(map.system.iter()).any(|(family, _, _, id)| *id == font_id && is_ahem(family))
    })
}

/// Whether any page brought the test font Ahem so far.
static AHEM_LOADED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn is_ahem(family: &str) -> bool {
    family.trim_matches('\'').trim_matches('"') == "ahem"
}

fn activate_fonts(fonts: ActiveFonts) {
    if fonts.page.iter().chain(fonts.system.iter()).any(|font| is_ahem(&font.0)) {
        AHEM_LOADED.store(true, core::sync::atomic::Ordering::Relaxed);
    }
    WEB_FONT_MAP.replace(Some(fonts));
}

pub fn is_synthetic_condensed_font_id(font_id: u32) -> bool {
    matches!(
        font_id,
        SYNTHETIC_CONDENSED_FONT_ID | SYNTHETIC_NARROW_FONT_ID | SYNTHETIC_EXTRA_CONDENSED_FONT_ID
    )
}

fn video_snapshot_key(node_id: usize, controls: bool) -> String {
    if controls {
        format!("__video_controls_{}__", node_id)
    } else {
        format!("__video_{}__", node_id)
    }
}

fn canvas_snapshot_key(node_id: usize) -> String {
    format!("__canvas_{}__", node_id)
}

/// What a user did in a native text control.
pub enum ControlInput {
    Focus,
    Blur,
    Key { down: bool, data: js::EventData },
    Text,
}

pub fn iframe_snapshot_key(node_id: usize) -> String {
    format!("__iframe_{}__", node_id)
}

pub fn synthetic_font_width_scale_percent(font_id: u32) -> i32 {
    match font_id {
        SYNTHETIC_EXTRA_CONDENSED_FONT_ID => 62,
        SYNTHETIC_NARROW_FONT_ID => 72,
        SYNTHETIC_CONDENSED_FONT_ID => 76,
        _ => 100,
    }
}

/// The colour behind the page: that of `html`, else of `body`, else `base`
/// (CSS Backgrounds 3, 2.11.2).
fn resolve_root_background_color(dom: &dom::Dom, styles: &[style::ComputedStyle], base: u32) -> u32 {
    let html = dom.find_html().and_then(|id| styles.get(id));
    let body = dom.find_body().and_then(|id| styles.get(id));
    let color = [html, body].into_iter().flatten().map(|s| s.background_color).find(|c| *c != 0);
    color.unwrap_or(match html {
        Some(html) if html.color_scheme == style::ColorSchemeVal::Dark => 0xFF1C1B22,
        _ => base,
    })
}

fn normalize_document_height(content_height: i32, viewport_height: u32) -> i32 {
    content_height.max(viewport_height.max(1) as i32)
}

#[path = "../../libanyui/src/controls/scroll_metrics.rs"]
mod scroll_metrics;

/// The identity sent with requests and shown to scripts. Surf has its own
/// engine and names no other browser.
pub const USER_AGENT: &str = "Mozilla/5.0 (anyOS; x86_64) Surf/0.1";

/// A WebView renders HTML content inside a ScrollView using libanyui controls.
///
/// Uses viewport-based tile rendering: only the visible area (plus a buffer zone)
/// is drawn into the canvas.  On scroll, the tile is re-rendered from the cached
/// layout tree without a full CSS resolve or relayout.
pub struct WebView {
    scroll_view: ui::ScrollView,
    content_view: ui::View,
    renderer: renderer::Renderer,
    /// Mouse selection drag: (anchor doc x, anchor doc y, moved past threshold).
    selection_drag: Option<(i32, i32, bool)>,
    /// Last press for multi-click detection: (uptime ms, x, doc y, count).
    last_press: (u32, i32, i32, u32),
    /// When the next mouse input happened, if it had to wait.
    input_time: Option<u32>,
    dom_val: Option<dom::Dom>,
    /// Browser default stylesheet — parsed once in `new()`, reused on every relayout.
    default_sheet: &'static css::Stylesheet,
    /// Pre-parsed external stylesheets — parsed once in `add_stylesheet()` and cached.
    /// Eliminates the need to re-parse up to several hundred KB of CSS on every image load.
    external_sheets: Vec<Arc<css::Stylesheet>>,
    late: late::Late,
    /// A late image arrived that only needs painting.
    late_paint: bool,
    /// A layout copy of a page with a scrollbar.
    scroll_gutter: bool,
    offered_images: Option<Arc<js::forced::ImageSizes>>,
    /// Cached inline `<style>` blocks — parsed once in `set_html()`, reused on relayout.
    /// Invalidated only by `set_html()` (new page) or JS mutations that alter `<style>` tags.
    inline_sheets: Vec<(css::MediaList, Arc<css::Stylesheet>)>,
    /// Owner, media and text each inline sheet was parsed from.
    inline_sheet_sources: Vec<(usize, String, String)>,
    /// What the attributes of `<link>` elements say about their sheets. Pages
    /// change them, for example to let a sheet load without delaying others.
    link_media: Vec<(usize, String, css::MediaList)>,
    /// The elements that can own a sheet, in tree order.
    sheet_places: Vec<usize>,
    /// Whether inline sheets need re-parsing (set by JS mutations, cleared after parse).
    inline_sheets_dirty: bool,
    sheet_nodes: sheet_nodes::SheetNodes,
    /// Whether the keyframes collection needs rebuilding from sheets.
    keyframes_dirty: bool,
    /// Cached parsed inline `style="..."` declarations per node_id.
    /// Avoids re-parsing the same style attribute on every relayout.
    inline_style_cache: Vec<Option<Vec<css::Declaration>>>,
    /// Prepared flattened CSS rule set plus selector index.
    prepared_stylesheets: Option<Arc<style::PreparedStylesheets>>,
    sheet_cache: style::SheetCache,
    pub images: ImageCache,
    viewport_width: i32,
    /// Available line width after the native vertical gutter.
    page_width: i32,
    /// Scroll surface width. Never feed overflow back into percentage layout.
    paint_width: i32,
    /// Viewport height in pixels (visible ScrollView area).
    viewport_height: u32,
    total_height_val: i32,
    link_cb: Option<ui::Callback>,
    link_cb_ud: u64,
    /// Form submit callback (called when a submit button is clicked).
    submit_cb: Option<ui::Callback>,
    submit_cb_ud: u64,
    /// Text control whose last change was not yet announced by `change`.
    edited_node: Option<usize>,
    /// Key that led to the next change of a text control.
    last_key: String,
    /// JavaScript runtime for executing <script> tags.
    js_runtime: js::JsRuntime,
    /// Current page URL — exposed as `window.location` inside JS.
    current_url: String,
    referrer_policy: js::ReferrerPolicy,
    title_dirty: bool,
    waiting_frames: Vec<(usize, String, String, alloc::boxed::Box<WebView>)>,
    waiting_embedded: Vec<js::WaitingFrame>,
    /// All @keyframes blocks from the last parsed stylesheets (for animation tick).
    keyframes: Vec<css::KeyframeSet>,
    /// Cached layout tree for scroll re-renders (avoids full relayout on scroll).
    layout_root: Option<LayoutBox>,
    /// Scroll Y of the last rendered tile (for hysteresis / re-render threshold).
    page_scroll_request: Option<i32>,
    /// How far the page has to follow what is kept in place.
    page_scroll_shift: i32,
    /// All of these shifts since the page was opened.
    page_scroll_shifts: i32,
    last_render_scroll_y: i32,
    /// The scroll position that fixed and sticky boxes were placed for.
    shown_scroll_y: i32,
    /// Cached body background color for scroll re-renders.
    bg_color_cached: u32,
    base_background: u32,
    /// True while the renderer still has buffered/offscreen tiles to fill in.
    pending_tiles: bool,
    /// True when the current layout tree only covers an initial viewport budget
    /// and should be upgraded to a full layout once the user scrolls near the
    /// current bottom edge.
    deferred_full_layout_pending: bool,
    /// Lay out long documents completely from the start.
    skip_progressive_layout: bool,
    /// Current progressive layout budget in pixels for staged first render.
    deferred_layout_budget_px: i32,
    /// Current progressive style budget in node count for staged first render.
    deferred_style_node_budget: usize,
    /// Last expansion time for the staged first render budgets.
    deferred_budget_last_expand_ms: u64,
    /// Web font mapping: (family_name_lowercase, css_weight, italic, font_id from libfont).
    web_fonts: Arc<WebFonts>,
    fonts: fonts::FontRequests,
    system_fonts: Arc<WebFonts>,
    /// Previous resolved styles — kept for CSS transition change detection.
    prev_styles: Arc<Vec<style::ComputedStyle>>,
    /// Nodes whose styles scripts changed without a pass of the cascade.
    patched_styles: alloc::collections::BTreeSet<usize>,
    /// What the script measured before its last changes.
    measured: Option<js::forced::Measured>,
    /// Scripts borrow it for their first layout, see `js::forced::Seed`.
    style_reuse: Arc<style::StyleReuse>,
    /// Complete layouts so far, for tests and measurements.
    layout_passes: u64,
    /// Layouts carried out, also those that scripts caused.
    layouts: u64,
    animated_styles: animated_styles::AnimatedStyles,
    /// Lent out like `style_reuse`.
    layout_reuse: Option<Arc<layout::LayoutReuse>>,
    /// Last fully resolved styles used for layout. Reused for safe local DOM
    /// mutations that do not require a global restyle pass.
    resolved_styles_cache: Arc<Vec<style::ComputedStyle>>,
    /// Per-document index of image src usage in the DOM. Built lazily so image
    /// completions do not scan every node repeatedly on media-heavy pages.
    image_usage_cache: BTreeMap<String, ImageUsageCacheEntry>,
    image_usage_cache_valid: bool,
    /// Pixels can finish decoding while the JS worker owns the document.
    pending_image_updates: Vec<String>,
    detached_video_events: Vec<js::media::VideoUpdate>,
    detached_image_events: Vec<(String, bool, (u32, u32))>,
    /// The element that was last told that the mouse is over it.
    mouse_over: Option<usize>,
    /// How long the mouse is over no control of the page.
    mouse_gone: Option<u64>,
    /// The pass these styles come from, and the nodes with values that scripts
    /// set since. None if the styles do not come from a complete pass.
    set_directly: Option<(u64, Vec<usize>)>,
    /// Viewport width used when `resolved_styles_cache` was built.
    resolved_styles_viewport_width: i32,
    /// Viewport height used when `resolved_styles_cache` was built.
    resolved_styles_viewport_height: u32,
    /// Pseudo styles that match `resolved_styles_cache`.
    resolved_pseudo_styles: style::PseudoStyles,
    /// Dynamic selector state that matches `resolved_styles_cache`.
    resolved_selector_state: style::SelectorState,
    /// Pending animation/transition overrides to apply during the next relayout.
    /// Each entry is (node_id, declarations_to_overlay).
    anim_overrides: Vec<(usize, Vec<css::Declaration>)>,
    /// The same for a layout that is not part of an animation frame.
    running_values: Vec<(usize, Vec<css::Declaration>)>,
    /// Per-node scroll offsets set via JS `element.scrollTop`/`scrollLeft`.
    /// Stored as (node_id, scroll_top, scroll_left).  Applied to LayoutBoxes
    /// after layout so overflow containers shift their children.
    scroll_offsets: Vec<(usize, i32, i32)>,
    /// Pending smooth-scroll animations for overflow containers.
    smooth_scrolls: Vec<PendingSmoothScroll>,
    /// True when the page was loaded via `set_html_dom_only()` and the first
    /// real render after external CSS arrives should prefer correctness over
    /// aggressive progressive culling.
    dom_only_initial_render_pending: bool,
    /// Dynamic selector state for pseudo-classes such as :hover and :focus.
    selector_state: style::SelectorState,
    /// Consecutive ticks where JS timers fired without producing visible or
    /// host-visible work. Used to throttle noisy analytics/heartbeat timers.
    js_quiet_timer_ticks: u32,
    /// Real elapsed time accumulated while quiet timers are throttled.
    js_timer_throttle_accum_ms: u64,
    /// Headless mode: never create or touch compositor controls. Set for
    /// WebViews that render off the UI thread (iframe snapshots).
    headless: bool,
    #[cfg(feature = "host")]
    full_render_us: [u128; 3],
    frame_svg: Option<js::frame_svg::FrameSvg>,
}

/// Whether two presses are at the same place.
fn near(a: (i32, i32), b: (i32, i32)) -> bool {
    (a.0 - b.0).abs() <= 5 && (a.1 - b.1).abs() <= 5
}

impl WebView {
    /// Create a new WebView with the given initial dimensions.
    pub fn new(w: u32, h: u32) -> Self {
        // Initialize the font renderer (idempotent — safe to call multiple times).
        libfont_client::init();

        let scroll_view = ui::ScrollView::new();
        scroll_view.set_size(w, h);

        let content_view = ui::View::new();
        content_view.set_size(w, h);
        content_view.set_color(0xFFFFFFFF); // white background
        scroll_view.set_color(0xFFFFFFFF);
        scroll_view.add(&content_view);

        Self::new_with_views(scroll_view, content_view, w, h)
    }

    /// For embedders without widgets: values and choices of form controls
    /// become part of the page.
    pub fn paint_controls(&mut self) {
        self.renderer.paints_controls = true;
    }

    /// Create a WebView that never creates or touches compositor controls.
    ///
    /// Safe to construct and render off the UI thread (e.g. iframe snapshot
    /// rendering on the network worker): tiles are rasterized into the
    /// in-memory tile cache only and read back via
    /// `snapshot_viewport_pixels()`. Form controls and hit regions are not
    /// materialized.
    pub fn new_headless(w: u32, h: u32) -> Self {
        libfont_client::init();
        let mut webview =
            Self::new_with_views(ui::ScrollView::from_id(0), ui::View::from_id(0), w, h);
        webview.headless = true;
        webview.renderer.set_headless();
        // Otherwise the cycles of the script world outlive the view.
        webview.js_runtime.own_document_realm();
        webview
    }

    /// Render a child document into an image with a transparent canvas.
    /// A top-level headless snapshot still has the page's default white.
    pub fn new_child_frame(w: u32, h: u32) -> Self {
        let mut frame = Self::new_headless(w, h);
        frame.renderer.frame_canvas = Some(0);
        frame.system_fonts = platform_fonts::all();
        frame
    }

    fn new_with_views(
        scroll_view: ui::ScrollView,
        content_view: ui::View,
        w: u32,
        h: u32,
    ) -> Self {
        let default_sheet = default_stylesheet();

        let mut webview = Self {
            scroll_view,
            content_view,
            renderer: renderer::Renderer::new(),
            dom_val: None,
            default_sheet,
            external_sheets: Vec::new(),
            late: Default::default(),
            late_paint: false,
            scroll_gutter: false,
            offered_images: None,
            inline_sheets: Vec::new(),
            inline_sheet_sources: Vec::new(),
            link_media: Vec::new(),
            sheet_places: Vec::new(),
            inline_sheets_dirty: true,
            sheet_nodes: Default::default(),
            keyframes_dirty: true,
            inline_style_cache: Vec::new(),
            prepared_stylesheets: None,
            sheet_cache: style::SheetCache::default(),
            images: ImageCache::new(),
            viewport_width: w as i32,
            page_width: w as i32,
            paint_width: w as i32,
            viewport_height: h,
            total_height_val: 0,
            link_cb: None,
            link_cb_ud: 0,
            submit_cb: None,
            submit_cb_ud: 0,
            edited_node: None,
            last_key: String::new(),
            js_runtime: js::JsRuntime::new(),
            current_url: String::new(),
            referrer_policy: Default::default(),
            title_dirty: false,
            waiting_frames: Vec::new(),
            waiting_embedded: Vec::new(),
            keyframes: Vec::new(),
            layout_root: None,
            last_render_scroll_y: 0,
            shown_scroll_y: 0,
            page_scroll_request: None,
            page_scroll_shift: 0,
            page_scroll_shifts: 0,
            bg_color_cached: 0xFFFFFFFF,
            base_background: 0xFFFFFFFF,
            selection_drag: None,
            last_press: (0, 0, 0, 0),
            input_time: None,
            pending_tiles: false,
            deferred_full_layout_pending: false,
            skip_progressive_layout: false,
            deferred_layout_budget_px: 0,
            deferred_style_node_budget: 0,
            deferred_budget_last_expand_ms: 0,
            web_fonts: Arc::new(Vec::new()),
            fonts: Default::default(),
            system_fonts: Arc::new(Vec::new()),
            prev_styles: Arc::default(),
            patched_styles: Default::default(),
            measured: None,
            style_reuse: Default::default(),
            layout_passes: 0,
            layouts: 0,
            animated_styles: Default::default(),
            layout_reuse: None,
            resolved_styles_cache: Arc::default(),
            set_directly: None,
            image_usage_cache: BTreeMap::new(),
            image_usage_cache_valid: false,
            pending_image_updates: Vec::new(),
            detached_video_events: Vec::new(),
            detached_image_events: Vec::new(),
            mouse_over: None,
            mouse_gone: None,
            resolved_styles_viewport_width: 0,
            resolved_styles_viewport_height: 0,
            resolved_pseudo_styles: style::PseudoStyles::empty(0),
            resolved_selector_state: style::SelectorState::default(),
            anim_overrides: Vec::new(),
            running_values: Vec::new(),
            scroll_offsets: Vec::new(),
            smooth_scrolls: Vec::new(),
            dom_only_initial_render_pending: false,
            selector_state: style::SelectorState::default(),
            js_quiet_timer_ticks: 0,
            js_timer_throttle_accum_ms: 0,
            headless: false,
            #[cfg(feature = "host")]
            full_render_us: [0; 3],
            frame_svg: None,
        };
        webview.js_runtime.set_viewport(w, h);
        webview
    }

    /// Returns the ScrollView container (add this to your window).
    pub fn scroll_view(&self) -> &ui::ScrollView {
        &self.scroll_view
    }

    /// Current vertical scroll offset (always 0 in headless mode).
    fn scroll_state_y(&self) -> i32 {
        if self.headless {
            0
        } else {
            self.scroll_view.get_state() as i32
        }
    }

    /// Returns the content View (all rendered controls are children of this).
    pub fn content_view(&self) -> &ui::View {
        &self.content_view
    }

    /// Set the raw link-click callback (extern "C" function pointer).
    /// The callback will be called with the control ID of the clicked label.
    pub fn set_link_callback(&mut self, cb: ui::Callback, userdata: u64) {
        self.link_cb = Some(cb);
        self.link_cb_ud = userdata;
    }

    /// Set the form-submit callback (extern "C" function pointer).
    /// The callback will be called with the control ID of the clicked submit button.
    pub fn set_submit_callback(&mut self, cb: ui::Callback, userdata: u64) {
        self.submit_cb = Some(cb);
        self.submit_cb_ud = userdata;
    }

    /// The page and the strips beside it where scrollbars appear.
    fn color_page(&self, color: u32) {
        self.scroll_view.set_color(color);
        self.content_view.set_color(color);
    }

    /// The colour shown where a page has no background of its own, also while
    /// it loads. White unless the embedder sets another (ARGB).
    pub fn set_base_background(&mut self, color: u32) {
        if self.base_background == color {
            return;
        }
        self.base_background = color;
        if self.dom_val.is_some() {
            self.relayout();
        } else {
            self.bg_color_cached = color;
            if !self.headless {
                self.color_page(color);
            }
        }
    }

    /// Address of the document.
    pub fn current_url(&self) -> &str {
        &self.current_url
    }

    /// Set the current page URL.  Must be called before `set_html()` so that
    /// the JS environment has the correct `window.location` / `document.location`
    /// values when scripts run.
    pub fn set_url(&mut self, url: &str) {
        self.current_url = String::from(url);
        self.referrer_policy = Default::default();
    }

    /// Parse and cache an external CSS stylesheet.
    ///
    /// Parsing happens exactly once here.  Subsequent calls to `relayout()` reuse
    /// the pre-parsed form, which is orders of magnitude faster than re-parsing
    /// hundreds of kilobytes of CSS text on every image or resource load.
    pub fn add_stylesheet(&mut self, css_text: &str) {
        self.add_parsed_stylesheet(css::parse_stylesheet(css_text));
    }

    /// Cache an already parsed external CSS stylesheet.
    pub fn add_parsed_stylesheet(&mut self, sheet: css::Stylesheet) {
        // A preloaded sheet stood in for this one.
        if let [link, usize::MAX] = sheet.source_order[..] {
            self.inline_sheets_dirty |= self.inline_sheet_sources.iter().any(|(owner, _, _)| *owner == link);
        }
        self.external_sheets.push(Arc::new(sheet));
        self.keyframes_dirty = true;
        self.prepared_stylesheets = None;
    }

    /// Return `@import` URLs from the most recently added external stylesheet.
    /// The caller should fetch these and add them as additional stylesheets.
    pub fn last_stylesheet_imports(&self) -> &[String] {
        if let Some(sheet) = self.external_sheets.last() {
            &sheet.imports
        } else {
            &[]
        }
    }

    /// Register a web font loaded from @font-face.
    /// `family` is the CSS font-family name (will be lowercased for matching).
    /// `font_id` is the ID returned by `libfont_client::load_data()`.
    pub fn register_web_font(&mut self, family: &str, font_id: u32) {
        self.register_web_font_with_style(family, 400, false, font_id);
    }

    /// Register a style-specific web font loaded from @font-face.
    pub fn register_web_font_with_style(
        &mut self,
        family: &str,
        weight: u32,
        italic: bool,
        font_id: u32,
    ) {
        let lower = family.to_ascii_lowercase();
        let weight = fonts::clamped(weight);
        let cuts = self.cuts(&lower, weight, italic, font_id);
        let font_id = cuts.iter().find(|cut| cut.0 == weight).map_or(font_id, |cut| cut.1);
        let fonts = Arc::make_mut(&mut self.web_fonts);
        for (weight, id) in cuts {
            // Files of their own go before the weights of another one.
            if !fonts.iter().any(|(f, w, i, _)| f == &lower && *w == weight && *i == italic) {
                fonts.push((lower.clone(), weight, italic, id));
                bump_font_generation();
            }
        }
        // Replace existing entry for the same family/style.
        if let Some(existing) = fonts
            .iter_mut()
            .find(|(f, w, i, _)| f == &lower && *w == weight && *i == italic)
        {
            if existing.3 != font_id {
                existing.3 = font_id;
                bump_font_generation();
            }
        } else {
            fonts.push((lower, weight, italic, font_id));
            bump_font_generation();
        }
        self.join_parts(&family.to_ascii_lowercase());
    }

    /// Install a platform fallback for every document in this view. A page
    /// can override the family without suppressing its own @font-face load.
    pub fn register_system_font(&mut self, family: &str, font_id: u32) {
        self.register_system_font_with_style(family, 400, false, font_id);
    }

    pub fn register_system_font_with_style(&mut self, family: &str, weight: u32, italic: bool, font_id: u32) {
        platform_fonts::remember(&family.to_ascii_lowercase(), weight, italic, font_id);
        let fonts = Arc::make_mut(&mut self.system_fonts);
        let known = fonts.iter_mut()
            .find(|f| f.0.eq_ignore_ascii_case(family) && f.1 == weight && f.2 == italic);
        if let Some(entry) = known {
            if entry.3 == font_id { return; }
            entry.3 = font_id;
        } else {
            fonts.push((family.to_ascii_lowercase(), weight, italic, font_id));
        }
        bump_font_generation();
    }

    /// Look up a web font ID by family name. Returns None if not registered.
    pub fn web_font_id(&self, family: &str) -> Option<u32> {
        self.web_font_id_for_style(family, 400, false)
    }

    /// Look up a style-specific web font ID by family name.
    pub fn web_font_id_for_style(&self, family: &str, weight: u32, italic: bool) -> Option<u32> {
        let weight = fonts::clamped(weight);
        choose_web_font(&self.web_fonts, family, weight, italic)
            .or_else(|| choose_web_font(&self.system_fonts, family, weight, italic))
    }

    /// Return whether an exact @font-face style is already registered.
    ///
    /// This is intentionally stricter than `web_font_id_for_style()`: layout
    /// should choose the nearest available face, but the font loader must not
    /// skip Inter 700 just because Inter 300 was loaded first.
    pub fn has_web_font_style(&self, family: &str, weight: u32, italic: bool) -> bool {
        let lower = family.to_ascii_lowercase();
        let weight = fonts::clamped(weight);
        self.web_fonts
            .iter()
            .any(|(f, w, i, _)| f == &lower && *w == weight && *i == italic)
    }

    // Keep storage in completion order for last_stylesheet_imports and
    // last_stylesheet_font_faces. Only the cascade needs document order.
    fn ordered_sheets(&self, vw: i32, vh: i32) -> Vec<&css::Stylesheet> {
        let mut sheets = Vec::with_capacity(1 + self.external_sheets.len() + self.inline_sheets.len());
        sheets.push(self.default_sheet);
        sheets.extend(self.external_sheets.iter().map(|sheet| &**sheet).filter(|sheet| {
            let link = sheet.source_order.first();
            self.link_media.iter().all(|(id, _, media)| Some(id) != link || media.matches(vw, vh))
        }));
        for (media, sheet) in &self.inline_sheets {
            if media.matches(vw, vh) {
                sheets.push(sheet);
            }
        }
        // Scripts put elements anywhere, so their numbers do not tell the
        // order. Constructed sheets have numbers above all nodes.
        let place = |sheet: &css::Stylesheet| {
            let owner = sheet.source_order.first().copied().unwrap_or(0);
            self.sheet_places.iter().position(|&id| id == owner)
                .unwrap_or_else(|| self.sheet_places.len().saturating_add(owner))
        };
        sheets[1..].sort_by_cached_key(|sheet| (place(sheet), sheet.source_order.clone()));
        sheets
    }

    /// The cascade of the current sheets. A different address means that the
    /// sheets changed.
    pub(crate) fn current_stylesheets(&mut self) -> Option<Arc<style::PreparedStylesheets>> {
        if self.inline_sheets_dirty {
            let dom = self.dom_val.take()?;
            self.prime_inline_stylesheets_from_dom(&dom);
            self.dom_val = Some(dom);
        }
        if self.prepared_stylesheets.is_none() {
            let vw = self.viewport_width;
            let vh = if self.viewport_height > 0 { self.viewport_height as i32 } else { vw };
            let mut known = core::mem::take(&mut self.sheet_cache);
            let sheets = self.ordered_sheets(vw, vh);
            let prepared = style::PreparedStylesheets::prepare_with(&mut known, &sheets, vw, vh);
            self.sheet_cache = known;
            self.prepared_stylesheets = Some(Arc::new(prepared));
        }
        self.prepared_stylesheets.clone()
    }

    /// Return author font faces in document order.
    pub(crate) fn all_font_faces(&self) -> Vec<&css::FontFaceRule> {
        self.ordered_sheets(self.viewport_width, self.viewport_height as i32)
            .into_iter().skip(1).flat_map(|sheet| sheet.font_faces.iter()).collect()
    }

    /// Clear all cached external and inline stylesheets.
    pub fn clear_stylesheets(&mut self) {
        self.external_sheets.clear();
        self.inline_sheets.clear();
        self.inline_sheets_dirty = true;
        self.keyframes_dirty = true;
        self.prepared_stylesheets = None;
    }

    /// Full cleanup for page navigation.
    /// Clears DOM, layout, images, renderer controls, stylesheets, web fonts,
    /// and resets the JS runtime so the new page starts with a clean slate.
    pub fn navigate_clear(&mut self) {
        // Node IDs restart at zero for every document. Never transition from
        // another page's styles or apply its animation and scroll state.
        self.prev_styles = Arc::default();
        Arc::make_mut(&mut self.style_reuse).clear();
        self.layout_reuse = None;
        self.anim_overrides.clear();
        self.scroll_offsets.clear();
        self.smooth_scrolls.clear();
        self.waiting_frames.clear();
        self.waiting_embedded.clear();
        self.clear_late();
        self.frame_svg = None;
        self.selection_drag = None;
        self.last_press = (0, 0, 0, 0);
        // Clear rendered UI controls.
        self.renderer.clear_all();
        // Clear cached images.
        self.images.clear();
        self.pending_image_updates.clear();
        self.detached_video_events.clear();
        self.detached_image_events.clear();
        self.mouse_over = None;
        // Clear DOM and layout tree.
        self.dom_val = None;
        self.layout_root = None;
        self.page_scroll_request = None;
        self.page_scroll_shift = 0;
        self.page_scroll_shifts = 0;
        self.total_height_val = 0;
        self.last_render_scroll_y = 0;
        self.shown_scroll_y = 0;
        self.pending_tiles = false;
        self.invalidate_image_usage_cache();
        self.clear_deferred_layout_state();
        self.selector_state = style::SelectorState::default();
        if !self.headless {
            self.content_view
                .set_size(self.viewport_width as u32, self.viewport_height.max(1));
            self.color_page(self.base_background);
        }
        // Clear all stylesheets (external + inline).
        self.external_sheets.clear();
        self.inline_sheets.clear();
        self.inline_sheets_dirty = true;
        self.keyframes_dirty = true;
        self.inline_style_cache.clear();
        self.prepared_stylesheets = None;
        self.resolved_styles_cache = Arc::default();
        self.invalidate_image_usage_cache();
        self.resolved_styles_viewport_width = 0;
        self.resolved_styles_viewport_height = 0;
        self.resolved_pseudo_styles = style::PseudoStyles::empty(0);
        self.resolved_selector_state = style::SelectorState::default();
        // Clear web fonts from the previous page.  Bump the generation so the
        // persistent text-measure cache cannot reuse widths keyed on font ids
        // that the next page may reassign to different font data.
        self.web_fonts = Arc::new(Vec::new());
        self.fonts = Default::default();
        bump_font_generation();
        // Reset JS runtime (fresh engine, no timers/listeners/websockets).
        self.js_runtime.reset();
        self.js_quiet_timer_ticks = 0;
        self.js_timer_throttle_accum_ms = 0;
    }

    /// Whether elements known before changed their order.
    fn set_sheet_places(&mut self, places: Vec<usize>) -> bool {
        let old = core::mem::replace(&mut self.sheet_places, places);
        let (old, new) = (&old, &self.sheet_places);
        old != new
            && !old.iter().filter(|id| new.contains(id)).eq(new.iter().filter(|id| old.contains(id)))
    }

    fn prime_inline_stylesheets_from_dom(&mut self, dom: &dom::Dom) {
        // Components insert elements all the time, but rarely touch an
        // existing sheet. Unchanged text keeps its rules and their identity,
        // which also lets the cascade see what is really new.
        let mut known: alloc::collections::BTreeMap<_, _> =
            core::mem::take(&mut self.inline_sheet_sources)
                .into_iter()
                .zip(core::mem::take(&mut self.inline_sheets))
                .map(|(source, sheet)| (source.0, (source, sheet)))
                .collect();
        let take = |known: &mut alloc::collections::BTreeMap<usize, ((usize, String, String), _)>, source: &(usize, String, String)| {
            known.remove(&source.0).filter(|(own, _)| own == source).map(|(_, sheet)| sheet)
        };
        let previous = known.len();
        let mut reused = 0;
        let known_media = core::mem::take(&mut self.link_media);
        self.sheet_nodes.update(dom);
        let owners: Vec<usize> = self.sheet_nodes.owners().collect();
        for i in owners {
            let node = &dom.nodes[i];
            if matches!(node.node_type, dom::NodeType::Element { tag: dom::Tag::Link, .. }) && dom.is_connected(i) {
                let rel = dom.attr(i, "rel").unwrap_or("").to_ascii_lowercase();
                let alternate = rel.split_ascii_whitespace().any(|word| word == "alternate")
                    && dom.attr(i, "title").is_some_and(|title| !title.is_empty());
                let media = dom.attr(i, "media").unwrap_or("").trim();
                let media = if alternate || dom.attr(i, "disabled").is_some() { "not all" } else { media };
                if !media.is_empty() {
                    self.link_media.push((i, String::from(media), css::MediaList::parse(media)));
                }
                if let Some((href, sheet)) = self.preloaded_sheet(dom, i) {
                    let source = (i, String::from(media), href);
                    let sheet = if let Some(sheet) = take(&mut known, &source) {
                        reused += 1;
                        sheet
                    } else {
                        let mut sheet = sheet.clone();
                        sheet.source_order = alloc::vec![i, usize::MAX];
                        (css::MediaList::parse(media), Arc::new(sheet))
                    };
                    self.inline_sheets.push(sheet);
                    self.inline_sheet_sources.push(source);
                }
            }
            if let dom::NodeType::Element {
                tag: dom::Tag::Style,
                ..
            } = &node.node_type
            {
                if !dom.is_connected(i) {
                    continue;
                }
                let untouched = !self.js_runtime.has_script_sheet(i);
                if self.sheet_nodes.keeps_text(dom, i, untouched) {
                    if let Some((source, sheet)) = known.remove(&i) {
                        #[cfg(test)]
                        assert_eq!(source.2, dom.text_content(i));
                        reused += 1;
                        self.inline_sheets.push(sheet);
                        self.inline_sheet_sources.push(source);
                        continue;
                    }
                }
                let mut css_text = dom.text_content(i);
                self.js_runtime.apply_sheet_edits(i, &mut css_text);
                if !css_text.is_empty() {
                    let source = (i, String::from(dom.attr(i, "media").unwrap_or("")), css_text);
                    let sheet = if let Some(sheet) = take(&mut known, &source) {
                        reused += 1;
                        sheet
                    } else {
                        let mut sheet = css::parse_stylesheet(&source.2);
                        sheet.source_order.extend_from_slice(&[i, usize::MAX]);
                        (css::MediaList::parse(&source.1), Arc::new(sheet))
                    };
                    self.inline_sheets.push(sheet);
                    self.inline_sheet_sources.push(source);
                }
            }
        }
        let linked_edits = self.apply_linked_sheet_edits();
        for (at, (tree, text)) in self.js_runtime.adopted_sheets(self.sheet_nodes.roots()).into_iter().enumerate() {
            // They follow all sheets of the document.
            let order = usize::MAX - 65536 + at;
            let source = (order, tree.map_or(String::new(), |id| alloc::format!("{id}")), text);
            let sheet = if let Some(sheet) = take(&mut known, &source) {
                reused += 1;
                sheet
            } else {
                // Components usually share one sheet between all their roots.
                let twin = self.inline_sheet_sources.iter().position(|(at, _, text)| *at > usize::MAX - 65537 && *text == source.2);
                let mut sheet = match twin {
                    Some(twin) => css::Stylesheet::clone(&self.inline_sheets[twin].1),
                    None => css::parse_stylesheet(&source.2),
                };
                sheet.source_order = alloc::vec![order];
                sheet.owned_by = Some(tree);
                (css::MediaList::parse(""), Arc::new(sheet))
            };
            self.inline_sheets.push(sheet);
            self.inline_sheet_sources.push(source);
        }
        self.inline_sheets_dirty = false;
        self.want_late_sheets(dom);
        let same_media = known_media.iter().map(|link| (link.0, &link.1))
            .eq(self.link_media.iter().map(|link| (link.0, &link.1)));
        let moved = {
            let places = self.sheet_nodes.places(dom);
            self.set_sheet_places(places)
        };
        if reused != previous || reused != self.inline_sheets.len() || !same_media || moved || linked_edits {
            self.keyframes_dirty = true;
            self.prepared_stylesheets = None;
        }
        debug_surf!(
            "[webview] primed {} inline <style> blocks without initial relayout",
            self.inline_sheets.len()
        );
    }

    /// Bring linked sheets up to date with what scripts did to their rules.
    fn apply_linked_sheet_edits(&mut self) -> bool {
        let mut changed = false;
        for sheet in &mut self.external_sheets {
            let (Some(text), [id, usize::MAX]) = (&sheet.text, sheet.source_order.as_slice()) else { continue };
            let Some(edited) = self.js_runtime.linked_sheet_edits(*id, text) else { continue };
            if edited == sheet.edited {
                continue;
            }
            let mut new = css::parse_stylesheet(edited.as_deref().unwrap_or(text));
            new.source_order = sheet.source_order.clone();
            new.owned_by = sheet.owned_by;
            new.imports = sheet.imports.clone();
            new.text = sheet.text.clone();
            new.edited = edited;
            *sheet = Arc::new(new);
            changed = true;
        }
        changed
    }

    /// Whether scripts may read a loaded sheet (CSSOM, 6.2: origin-clean).
    /// `address` is where it came from after all redirects, `allowed` the
    /// `Access-Control-Allow-Origin` of an answer to a request without cookies.
    pub fn sheet_is_readable(&self, link: usize, address: &str, allowed: Option<&str>) -> bool {
        let own = |address: &str| js::same_origin(&self.current_url, address);
        let cors = self.dom_val.as_ref().and_then(|dom| dom.attr(link, "crossorigin"));
        own(address)
            || cors.is_some_and(|mode| !mode.trim().eq_ignore_ascii_case("use-credentials"))
                && allowed.map(str::trim).is_some_and(|allowed| allowed == "*" || own(allowed))
    }

    /// Take over the sheets of a page whose nodes have copies here, with the
    /// edits scripts made to them. `ids` maps the nodes of the page.
    fn copy_stylesheets(&mut self, page: &WebView, ids: &alloc::collections::BTreeMap<usize, usize>) {
        // The owner decides to which tree a sheet applies, if to any.
        let owner = |sheet: &css::Stylesheet| match sheet.owner() {
            Some(node) => ids.get(&node).map(|&copy| Some(copy)),
            None => Some(None),
        };
        let link_media = |sheet: &css::Stylesheet| {
            let link = sheet.source_order.first();
            page.link_media.iter().find(|(id, _, _)| Some(id) == link).map(|(_, _, media)| media)
        };
        let external = page.external_sheets.iter().filter_map(|sheet| Some((owner(sheet)?, link_media(sheet), &**sheet)));
        let inline = page.inline_sheets.iter().filter_map(|(media, sheet)| Some((owner(sheet)?, Some(media), &**sheet)));
        let sheets: Vec<_> = external.chain(inline).collect();
        let moved = self.set_sheet_places(page.sheet_places.clone());
        self.inline_sheets_dirty = false;
        let held = self.external_sheets.iter().map(|sheet| &**sheet).chain(self.inline_sheets.iter().map(|(_, sheet)| &**sheet));
        // The caller starts a new copy when the text of a sheet changes.
        if self.prepared_stylesheets.is_some()
            && !moved
            && held.map(|sheet| (sheet.owner(), &sheet.source_order))
                .eq(sheets.iter().map(|(owner, _, sheet)| (*owner, &sheet.source_order)))
        {
            return;
        }
        self.external_sheets.clear();
        self.inline_sheets.clear();
        for (owner, media, sheet) in sheets {
            let mut sheet = sheet.clone();
            sheet.owned_by = Some(owner);
            match media {
                Some(media) => self.inline_sheets.push((media.clone(), Arc::new(sheet))),
                None => self.external_sheets.push(Arc::new(sheet)),
            }
        }
        self.keyframes_dirty = true;
        self.prepared_stylesheets = None;
    }

    /// Return the selected direct video URL for a native user action.
    pub fn video_controls_source(&self, id: usize) -> Option<&str> {
        let src = self.video_source(id)?;
        self.dom_val.as_ref()?.attr(id, "controls")?;
        Some(src)
    }

    pub fn video_source(&self, id: usize) -> Option<&str> {
        let dom = self.dom_val.as_ref()?;
        let node = dom.nodes.get(id)?;
        if dom.tag(id) != Some(dom::Tag::Video) { return None; }
        let src = dom.attr(id, "src").or_else(|| {
            node.children.iter().find_map(|&child| {
                if dom.tag(child) == Some(dom::Tag::Source) {
                    dom.attr(child, "src")
                } else {
                    None
                }
            })
        })?.trim();
        (!src.is_empty()).then_some(src)
    }

    /// Last frame owned by the page after the decoder exchanged buffers.
    /// Used when a paused embedded video switches to a separate canvas.
    pub fn video_frame(&self, id: usize, controls: bool) -> Option<&[u32]> {
        let image = self.images.get_ref(&video_snapshot_key(id, controls))?;
        Some(&image.pixels)
    }

    /// The video box has fixed layout dimensions. Only repaint its tile rows.
    pub fn present_video_frame(&mut self, id: usize, controls: bool, pixels: &mut Vec<u32>, w: u32, h: u32) {
        let Some((_, y, _, height)) = self.node_bounds(id) else { return };
        if !self.y_range_intersects_viewport(y, height) { return; }
        let key = video_snapshot_key(id, controls);
        let first = self.images.peek(&key).is_none() && self.dom_val.as_ref().is_some_and(|dom| dom.poster(id).is_some());
        self.images.swap_video_frame(key, pixels, w, h);
        if first {
            // The box still names the poster.
            self.relayout();
        }
        self.renderer.invalidate_y_range(y, height.max(1));
        self.render_viewport_at(self.last_render_scroll_y);
    }

    /// Add a decoded image to the cache. Will be displayed on next render.
    pub fn add_image(&mut self, src: &str, pixels: Vec<u32>, w: u32, h: u32) {
        let _ = self.add_image_and_get_layout_effect(src, pixels, w, h);
    }

    /// The raster dimensions of a viewBox-only SVG are a decode choice.
    /// Resolve its natural object size separately at each paint destination.
    /// Tells whether the layout changes.
    pub fn add_ratio_only_svg(&mut self, src: &str, pixels: Vec<u32>, w: u32, h: u32) -> bool {
        let Some(mut entry) = ImageEntry::prepare(String::from(src), pixels, w, h) else { return false };
        entry.extent = renderer::Extent::Ratio;
        self.store_decoded_image(src, entry)
    }

    /// Lets a decoded vector picture be drawn sharply in every size.
    pub fn set_drawing(&mut self, src: &str, drawing: Option<Drawing>) {
        if let Some(drawing) = drawing {
            self.images.set_drawing(src, drawing);
        }
    }

    pub fn drawing(&self, src: &str) -> Option<Drawing> {
        self.images.drawing(src)
    }

    pub fn is_ratio_only(&self, src: &str) -> bool {
        self.images.peek(src).is_some_and(|entry| entry.extent == renderer::Extent::Ratio)
    }

    /// Notify script listeners once the host has attempted to decode an image.
    /// Keep completions received during worker execution until DOM reattachment.
    pub fn image_finished(&mut self, src: &str) {
        let ok = self.has_decoded_image(src);
        let size = self.images.peek(src).filter(|_| ok).map_or((0, 0), |entry| (entry.width, entry.height));
        if let Some(dom) = self.dom_val.as_ref() {
            self.js_runtime.image_decoded(src, size);
            self.js_runtime.notify_images(dom, |url| (url == src).then_some(ok));
        } else if self.layout_root.is_some() {
            self.detached_image_events.push((String::from(src), ok, size));
        }
    }

    /// A script can create another Image with an already decoded URL.
    /// Check just the registered targets once after scanning the document.
    pub fn notify_cached_images(&mut self) {
        if let Some(dom) = self.dom_val.as_ref() {
            self.js_runtime.notify_images(dom, |url| self.images.has_pixels_for(url).then_some(true));
        }
    }

    /// Add a decoded image and return whether its arrival can affect layout.
    pub fn add_image_and_get_layout_effect(
        &mut self,
        src: &str,
        pixels: Vec<u32>,
        w: u32,
        h: u32,
    ) -> bool {
        let Some(entry) = ImageEntry::prepare(String::from(src), pixels, w, h) else {
            return false;
        };
        self.store_decoded_image(src, entry)
    }

    fn store_decoded_image(&mut self, src: &str, entry: ImageEntry) -> bool {
        let renderer = &self.renderer;
        let (width, height) = (self.viewport_width(), self.viewport_height());
        self.images.add_for_view(entry, || renderer.visible_image_sources(width, height));
        if self.dom_val.is_none() && self.layout_root.is_some() {
            // The worker has the DOM, but the currently visible tiles and
            // geometry still belong to the UI. Repaint on the next scroll.
            self.invalidate_image_paint_ranges(src);
            if !self.pending_image_updates.iter().any(|key| key == src) {
                self.pending_image_updates.push(String::from(src));
            }
            return false;
        }
        self.update_loaded_image(src)
    }

    fn update_loaded_image(&mut self, src: &str) -> bool {
        self.ensure_image_usage_cache();
        // Responsive images often have a CSS-sized box before decoding.
        // Show pixels in that box even when intrinsic dimensions will also
        // require a deferred reflow, e.g. after the user stops scrolling.
        self.invalidate_image_paint_ranges(src);
        let Some(entry) = self.image_usage_cache.get(src) else {
            return false;
        };
        let requires_layout_refresh = entry.requires_layout_refresh;
        if !entry.lazy_node_ids.is_empty() {
            let lazy_node_ids = entry.lazy_node_ids.clone();
            self.mark_loaded_lazy_images_by_id(&lazy_node_ids);
        }
        requires_layout_refresh
    }

    pub fn has_decoded_image(&self, src: &str) -> bool {
        self.images.has_pixels_for(src)
    }

    /// Drain image sources whose decoded pixels were evicted under memory
    /// pressure but were needed again during rasterization. The embedder
    /// should re-fetch and re-decode these (there is no encoded copy kept).
    pub fn take_evicted_image_misses(&mut self) -> Vec<String> {
        self.images.take_evicted_misses()
    }

    /// Give back the decoded pictures of a page nobody sees. Those needed
    /// again are reported by [`Self::take_evicted_image_misses`]. Returns the
    /// number of bytes.
    pub fn release_pictures(&mut self) -> usize {
        self.images.release()
    }

    /// Returns true when loading `src` can change geometry and therefore needs
    /// a full relayout instead of a paint-only refresh.
    ///
    /// This is primarily needed for `<img>` elements without explicit width or
    /// height attributes, where the intrinsic image size becomes known only
    /// after decoding.
    pub fn image_requires_layout_refresh(&self, src: &str) -> bool {
        if self.image_usage_cache_valid {
            return self.image_usage_cache.get(src).is_some_and(|entry| entry.requires_layout_refresh);
        }
        if self.generated_image_urls().any(|(_, url)| url == src) {
            return true;
        }
        let Some(dom) = self.dom_val.as_ref() else {
            return false;
        };
        for (node_id, node) in dom.nodes.iter().enumerate() {
            let is_image_like = matches!(
                &node.node_type,
                dom::NodeType::Element {
                    tag: dom::Tag::Img,
                    ..
                }
            ) || dom.has_tag_name(node_id, "a-img");
            if !is_image_like {
                continue;
            }
            let Some(node_src) = dom.image_source(node_id) else {
                continue;
            };
            if node_src.url != src {
                continue;
            }
            if dom
                .attr(node_id, "class")
                .map(|class| class.split_ascii_whitespace().any(|c| c == "Lazy"))
                .unwrap_or(false)
            {
                return true;
            }
            let has_width = dom.attr(node_id, "width").is_some();
            let has_height = dom.attr(node_id, "height").is_some();
            if !(has_width && has_height) {
                return true;
            }
        }
        false
    }

    fn invalidate_image_usage_cache(&mut self) {
        self.image_usage_cache.clear();
        self.image_usage_cache_valid = false;
    }

    /// URLs used as generated content and their originating element IDs.
    /// Hosts should fetch these at intrinsic size before sizing backgrounds.
    pub fn generated_image_urls(&self) -> impl Iterator<Item = (usize, &str)> {
        Self::generated_image_sources(&self.resolved_styles_cache, &self.resolved_pseudo_styles)
    }

    /// Images of backgrounds and masks, also those of pseudo-elements, with
    /// their element and the size to decode them at.
    pub fn style_image_urls(&self) -> impl Iterator<Item = (usize, &str, Option<(i32, i32)>)> {
        let count = self.dom_val.as_ref().map_or(0, |dom| dom.nodes.len());
        let generated = [&self.resolved_pseudo_styles.before, &self.resolved_pseudo_styles.after];
        let generated = generated.into_iter().flat_map(|styles| styles.iter().enumerate())
            .filter_map(|(id, style)| Some((id, style.as_deref()?)))
            .flat_map(|(id, style)| style.image_urls(None).map(move |(src, size)| (id, src, size)));
        let own = (0..count).filter_map(|id| Some((id, self.resolved_style_ref(id)?)))
            .filter(|(_, style)| style.has_images())
            .flat_map(|(id, style)| {
                let bounds = self.node_bounds(id).map(|(_, _, w, h)| (w, h));
                style.image_urls(bounds).map(move |(src, size)| (id, src, size))
            });
        generated.chain(own)
    }

    fn generated_image_sources<'a>(
        nodes: &'a [style::ComputedStyle],
        styles: &'a style::PseudoStyles,
    ) -> impl Iterator<Item = (usize, &'a str)> {
        // Hardly any page has one, and there are as many styles as nodes.
        let (nodes, before, after) = if style::rare::content_images_in_use() {
            (nodes, &styles.before[..], &styles.after[..])
        } else {
            Default::default()
        };
        before.iter().enumerate()
            .chain(after.iter().enumerate())
            .filter_map(|(id, style)| Some((id, style.as_ref()?.generated.content_url.as_deref()?)))
            .chain(nodes.iter().enumerate().filter_map(|(id, style)| Some((id, style.generated.content_url.as_deref()?))))
    }

    fn ensure_image_usage_cache(&mut self) {
        if self.image_usage_cache_valid {
            return;
        }
        self.image_usage_cache.clear();
        let Some(dom) = self.dom_val.as_ref() else {
            return;
        };
        for (node_id, node) in dom.nodes.iter().enumerate() {
            let is_image_like = matches!(
                &node.node_type,
                dom::NodeType::Element {
                    tag: dom::Tag::Img,
                    ..
                }
            ) || dom.has_tag_name(node_id, "a-img") || dom.poster(node_id).is_some();
            if !is_image_like {
                continue;
            }
            let Some(src) = dom.picture_url(node_id) else {
                continue;
            };
            let class_attr = dom.attr(node_id, "class").unwrap_or("");
            let is_lazy = class_attr
                .split_ascii_whitespace()
                .any(|class| class == "Lazy");
            let has_width = dom.attr(node_id, "width").is_some();
            let has_height = dom.attr(node_id, "height").is_some();
            let requires_layout_refresh = is_lazy || !(has_width && has_height);

            let entry = self.image_usage_cache.entry(src).or_default();
            entry.requires_layout_refresh |= requires_layout_refresh;
            entry.node_ids.push(node_id);
            if is_lazy {
                entry.lazy_node_ids.push(node_id);
            }
        }
        // A generated image initially uses a placeholder size. Decoding
        // changes its intrinsic dimensions even inside a fixed-size clip.
        for (node_id, url) in Self::generated_image_sources(&self.resolved_styles_cache, &self.resolved_pseudo_styles) {
            let entry = self.image_usage_cache.entry(String::from(url)).or_default();
            entry.requires_layout_refresh = true;
            entry.node_ids.push(node_id);
        }
        self.image_usage_cache_valid = true;
    }

    fn invalidate_image_paint_ranges(&mut self, src: &str) {
        let Some(entry) = self.image_usage_cache.get(src) else {
            return;
        };
        for &node_id in &entry.node_ids {
            if let Some((_, y, _, h)) = self.node_bounds(node_id) {
                self.renderer.invalidate_y_range(y, h.max(1));
                if self.y_range_intersects_viewport(y, h.max(1)) {
                    self.pending_tiles = true;
                }
            }
        }
    }

    fn mark_loaded_lazy_images_by_id(&mut self, node_ids: &[usize]) {
        let Some(dom) = self.dom_val.as_mut() else {
            return;
        };
        for &node_id in node_ids {
            let class_attr = dom.attr(node_id, "class").unwrap_or("");
            if !class_attr
                .split_ascii_whitespace()
                .any(|class| class == "Lazy")
            {
                continue;
            }
            let mut classes: Vec<&str> = class_attr
                .split_ascii_whitespace()
                .filter(|class| *class != "loading" && *class != "error")
                .collect();
            if !classes.iter().any(|class| *class == "loaded") {
                classes.push("loaded");
            }
            let updated = classes.join(" ");
            if updated != class_attr {
                dom.set_attr(node_id, "class", &updated);
                // New class selectors can affect siblings as well as the
                // image. Reusing the loading state can keep opacity at 0.
                self.resolved_styles_cache = Arc::default();
            }
        }
    }

    /// Set HTML content and render it.
    pub fn set_html(&mut self, html_text: &str) {
        debug_surf!("[webview] set_html: {} bytes input", html_text.len());
        #[cfg(feature = "debug_surf")]
        {
            let rsp0 = debug_rsp();
            let heap0 = debug_heap_pos();
            anyos_std::println!("[webview] set_html: RSP=0x{:X} heap=0x{:X}", rsp0, heap0);
        }

        // Clear per-node scroll offsets from previous page.
        self.scroll_offsets.clear();
        self.smooth_scrolls.clear();

        // Parse HTML → DOM.
        debug_surf!("[webview] html::parse start");
        let mut parsed_dom = html::parse(html_text);
        debug_surf!(
            "[webview] html::parse done: {} nodes",
            parsed_dom.nodes.len()
        );
        #[cfg(feature = "debug_surf")]
        anyos_std::println!(
            "[webview]   RSP=0x{:X} heap=0x{:X}",
            debug_rsp(),
            debug_heap_pos()
        );

        // NOTE: We do NOT replace "client-nojs" with "client-js" on the <html>
        // element.  Modern sites (Wikipedia, etc.) use client-nojs as a fallback
        // path designed for browsers without JS — which matches our capabilities
        // better than client-js, which expects full JS-controlled UI toggling.

        // New page — inline <style> blocks and style attribute cache need re-parsing.
        self.inline_sheets.clear();
        self.inline_sheets_dirty = true;
        self.inline_style_cache.clear();
        self.prepared_stylesheets = None;
        self.invalidate_image_usage_cache();

        // Collect stylesheets and resolve + layout + render.
        self.do_layout_and_render(&parsed_dom, None);

        // Execute JavaScript <script> tags after initial render so that DOM
        // elements already exist for querySelector / getElementById calls.
        debug_surf!("[webview] JS execute_scripts start");
        let url = self.current_url.clone();
        self.js_runtime.execute_scripts(&parsed_dom, &url);
        debug_surf!(
            "[webview] JS execute_scripts done: {} console lines, {} mutations",
            self.js_runtime.console.len(),
            self.js_runtime.mutations.len()
        );

        // Apply DOM mutations recorded during JS execution (e.g. React/Vue renders)
        // and re-layout so the mutated content becomes visible.
        if !self.js_runtime.mutations.is_empty() {
            debug_surf!(
                "[webview] applying {} JS mutations after initial script run",
                self.js_runtime.mutations.len()
            );
            self.flush_pending_mutations(&mut parsed_dom);
        }

        // Store DOM for title queries etc.
        parsed_dom.viewport = (self.viewport_width, self.viewport_height as i32);
        parsed_dom.gutter = self.gutter();
        self.dom_val = Some(parsed_dom);
        debug_surf!("[webview] set_html complete");
    }

    /// Set HTML content and render — but skip JavaScript execution.
    ///
    /// Use this when the host wants to control JS execution timing
    /// (e.g. load external resources first, then run JS).
    /// After calling this, use [`script_entries`], [`execute_js`], etc.
    pub fn set_html_no_js(&mut self, html_text: &str) {
        debug_surf!("[webview] set_html_no_js: {} bytes input", html_text.len());

        // Parse HTML → DOM.
        let mut parsed_dom = html::parse(html_text);

        // NOTE: We do NOT replace "client-nojs" with "client-js" — see comment
        // in set_html() above for rationale.

        // New page — inline <style> blocks and style attribute cache need re-parsing.
        self.inline_sheets.clear();
        self.inline_sheets_dirty = true;
        self.inline_style_cache.clear();
        self.prepared_stylesheets = None;
        self.invalidate_image_usage_cache();
        self.dom_only_initial_render_pending = false;

        // Layout and render (no JS).
        self.do_layout_and_render(&parsed_dom, None);

        // Store DOM.
        parsed_dom.viewport = (self.viewport_width, self.viewport_height as i32);
        parsed_dom.gutter = self.gutter();
        self.dom_val = Some(parsed_dom);
    }

    /// Parse HTML and store the DOM without performing the initial layout pass.
    ///
    /// This is useful for hosts that want to discover subresources first and
    /// only perform the first expensive relayout once the stylesheet chain is
    /// complete, avoiding a large unstyled render followed by a second full
    /// render moments later.
    pub fn set_html_dom_only(&mut self, html_text: &str) {
        debug_surf!(
            "[webview] set_html_dom_only: {} bytes input",
            html_text.len()
        );

        let mut parsed_dom = html::parse(html_text);

        self.inline_sheets.clear();
        self.inline_sheets_dirty = true;
        self.inline_style_cache.clear();
        self.invalidate_image_usage_cache();
        self.layout_root = None;
        self.total_height_val = 0;
        self.last_render_scroll_y = 0;
        self.shown_scroll_y = 0;
        self.pending_tiles = false;
        self.clear_deferred_layout_state();
        self.waiting_frames.clear();
        self.waiting_embedded.clear();
        if !self.headless {
            self.content_view.set_size(self.viewport_width.max(1) as u32, 1);
        }
        self.dom_only_initial_render_pending = true;

        self.prime_inline_stylesheets_from_dom(&parsed_dom);
        parsed_dom.viewport = (self.viewport_width, self.viewport_height as i32);
        parsed_dom.gutter = self.gutter();
        self.dom_val = Some(parsed_dom);
    }

    /// Collect script entries from the current DOM in document order.
    ///
    /// Returns [`js::ScriptEntry::Inline`] for inline scripts and
    /// [`js::ScriptEntry::External`] for `<script src="...">` tags.
    /// The host should fetch external URLs and pass the resolved texts
    /// to [`execute_js`].
    pub fn script_entries(&self) -> Vec<js::ScriptEntry> {
        match &self.dom_val {
            Some(d) => js::JsRuntime::collect_script_entries(d),
            None => Vec::new(),
        }
    }

    /// What a layout of a copy of the document needs from this page.
    pub(crate) fn layout_source(&self, images: Option<Arc<js::forced::ImageSizes>>) -> js::forced::Page {
        js::forced::Page {
            viewport: (self.viewport_width.max(1), self.viewport_height),
            scroll_gutter: images.is_some() && (!self.headless || self.scroll_gutter),
            url: self.current_url.clone(),
            sheets: self.external_sheets.clone(),
            preloaded: self.preloaded_sheets(),
            web_fonts: self.web_fonts.clone(),
            system_fonts: self.system_fonts.clone(),
            images,
            scroll_offsets: self.scroll_offsets.clone(),
            selector_state: self.selector_state,
            anim_overrides: if self.anim_overrides.is_empty() {
                self.js_runtime.running_values(&self.keyframes, &self.resolved_styles_cache)
            } else {
                self.anim_overrides.clone()
            },
        }
    }

    /// The boxes of the last layout. The copy for scripts may still share them.
    fn take_layout_reuse(&mut self) -> alloc::boxed::Box<layout::LayoutReuse> {
        self.layout_reuse.take().map(Arc::unwrap_or_clone).unwrap_or_default().into()
    }

    /// What this page knows about its layout, for the first one of a copy.
    pub(crate) fn layout_seed(&self) -> js::forced::Seed {
        js::forced::Seed {
            style_reuse: self.style_reuse.clone(),
            layout_reuse: self.layout_reuse.clone(),
            prepared: self.prepared_stylesheets.clone(),
            external: self.external_sheets.clone(),
            inline: self.inline_sheets.clone(),
            inline_sources: self.inline_sheet_sources.clone(),
            link_media: self.link_media.clone(),
            places: self.sheet_places.clone(),
            cache: self.sheet_cache.clone(),
        }
    }

    /// Continue from what another page with the same document knows.
    pub(crate) fn plant(&mut self, seed: &js::forced::Seed) {
        self.style_reuse = seed.style_reuse.clone();
        self.layout_reuse = seed.layout_reuse.clone();
        self.prepared_stylesheets = seed.prepared.clone();
        self.external_sheets = seed.external.clone();
        self.inline_sheets = seed.inline.clone();
        self.inline_sheet_sources = seed.inline_sources.clone();
        self.link_media = seed.link_media.clone();
        self.sheet_places = seed.places.clone();
        self.sheet_cache = seed.cache.clone();
        self.keyframes_dirty = true;
    }

    fn offer_layout(&mut self) {
        if self.js_runtime.lays_out_frame() {
            return;
        }
        let images = match self.offered_images.take() {
            Some(known) if self.images.has_sizes(&known) => known,
            _ => Arc::new(self.images.sizes()),
        };
        self.offered_images = Some(images.clone());
        let incomplete = self.layout_root.is_none() || self.deferred_full_layout_pending
            || self.prepared_stylesheets.is_none();
        let page = self.layout_source(Some(images));
        self.js_runtime.offer_layout(page, incomplete);
        if self.js_runtime.wants_seed() {
            let seed = self.layout_seed();
            self.js_runtime.offer_seed(seed);
        }
    }

    /// Execute JavaScript scripts and apply DOM mutations.
    ///
    /// `scripts` should contain the text of each script to execute, in
    /// document order (resolved from [`script_entries`]).
    pub fn execute_js(&mut self, scripts: &[String]) -> bool {
        self.execute_js_with_limits(scripts, js::ScriptExecutionLimits::default())
    }

    pub fn execute_js_with_limits(
        &mut self,
        scripts: &[String],
        limits: js::ScriptExecutionLimits,
    ) -> bool {
        self.execute_indexed_js(scripts, limits, &[])
    }

    pub fn execute_indexed_js(
        &mut self,
        scripts: &[String],
        limits: js::ScriptExecutionLimits,
        slots: &[Option<usize>],
    ) -> bool {
        self.offer_layout();
        let mut dom = match self.dom_val.take() {
            Some(d) => d,
            None => return false,
        };

        let url = self.current_url.clone();
        self.js_runtime
            .execute_indexed_sources(&dom, &url, scripts, limits, slots);

        // Apply DOM mutations and re-layout.
        let mut changed = false;
        if !self.js_runtime.mutations.is_empty() {
            self.flush_pending_mutations(&mut dom);
            changed = true;
        }

        self.dom_val = Some(dom);
        if self.update_canvas_pixels() {
            self.repaint_from_cached_layout();
            changed = true;
        }
        changed
    }

    /// Move DOM + JavaScript runtime out of the WebView for background script
    /// execution. Rendering can continue from cached layout/tiles while this is
    /// detached, but DOM-backed operations should wait until the state returns.
    pub fn take_js_execution_state(&mut self) -> Option<JsExecutionState> {
        self.offer_layout();
        self.publish_fonts();
        if self.layout_root.is_some() {
            // Preserve URL -> node lookups alongside the geometry below.
            self.ensure_image_usage_cache();
        }
        let dom = self.dom_val.take()?;
        let runtime = core::mem::replace(&mut self.js_runtime, js::JsRuntime::stand_in());
        // The layout belongs to the UI even during a worker handoff. Keep
        // read-only O(1) bounds for viewport prioritisation and image damage.
        self.js_runtime.geometry = runtime.geometry.clone();
        self.js_runtime.storages.session = runtime.storages.session.clone();
        Some(JsExecutionState {
            dom,
            runtime,
            url: self.current_url.clone(),
        })
    }

    /// Reattach a completed JavaScript execution state and apply DOM mutations.
    /// Returns true when layout/paint changed.
    pub fn finish_js_execution_state(&mut self, mut state: JsExecutionState) -> bool {
        for (id, (top, left)) in core::mem::take(&mut self.js_runtime.scroll_events) {
            state.runtime.record_scroll(id, top, left);
        }
        state.runtime.take_arrivals(&mut self.js_runtime);
        self.js_runtime = state.runtime;
        self.js_runtime.page_scrolled(self.last_render_scroll_y);
        self.publish_fonts();
        let mut changed = false;
        if !self.js_runtime.mutations.is_empty() {
            self.flush_pending_mutations(&mut state.dom);
            changed = true;
        }
        self.js_runtime.video_events.extend(self.detached_video_events.drain(..));
        for (src, ok, size) in core::mem::take(&mut self.detached_image_events) {
            self.js_runtime.image_decoded(&src, size);
            self.js_runtime.notify_images(&state.dom, |url| (url == src).then_some(ok));
        }
        self.dom_val = Some(state.dom);
        self.pass_viewport();
        if !self.pending_image_updates.is_empty() {
            let mut needs_layout = false;
            for src in core::mem::take(&mut self.pending_image_updates) {
                needs_layout |= self.update_loaded_image(&src);
            }
            if needs_layout {
                self.relayout();
            } else {
                self.repaint_from_cached_layout();
            }
            changed = true;
        }
        for (id, src, requested, frame) in core::mem::take(&mut self.waiting_frames) {
            self.complete_frame_navigation(id, &src, &requested, frame);
        }
        self.take_in_embedded();
        changed |= self.apply_late();
        self.update_child_pixels() || changed
    }

    /// Evaluate a JavaScript expression from Developer Tools and append the
    /// prompt/result to the page console buffer. Returns true when DOM changes
    /// require a refresh.
    pub fn eval_js_for_devtools(&mut self, source: &str) -> bool {
        self.offer_layout();
        let mut dom = match self.dom_val.take() {
            Some(d) => d,
            None => return false,
        };

        self.js_runtime
            .push_console_line(alloc::format!("> {}", source));
        self.js_runtime.prepare_console(&dom, &self.current_url);
        let result = self.js_runtime.eval_with_dom(source, &dom);
        self.js_runtime
            .console
            .push(alloc::format!("< {}", result.to_js_string()));

        let mut changed = false;
        if !self.js_runtime.mutations.is_empty() {
            self.flush_pending_mutations(&mut dom);
            changed = true;
        }

        self.dom_val = Some(dom);
        self.update_child_pixels() || changed
    }

    /// Run JS timers for `delta_ms` milliseconds and apply any resulting mutations.
    /// Returns `true` if any timer fired (and thus mutations may have occurred).
    pub fn run_timers(&mut self, delta_ms: u64) -> bool {
        self.run_timers_with_budget(delta_ms, JS_TIMER_CALLBACK_BUDGET)
    }

    /// Run JS timers with an explicit callback budget.
    ///
    /// Interactive callers should normally use [`run_timers`], which keeps the
    /// UI responsive. Headless test harnesses can use a larger budget to drive
    /// timer-heavy benchmarks without waiting on the UI frame budget.
    pub fn run_timers_with_budget(&mut self, delta_ms: u64, callback_budget: usize) -> bool {
        self.offer_layout();
        let dom = match self.dom_val.take() {
            Some(d) => d,
            None => return false,
        };

        let fired = self
            .js_runtime
            .tick_with_budget(&dom, delta_ms, callback_budget);

        // Apply mutations if timers fired.
        let mut dom = dom;
        if !self.js_runtime.mutations.is_empty() {
            self.flush_pending_mutations(&mut dom);
        }

        self.dom_val = Some(dom);
        let changed = self.apply_late();
        self.update_child_pixels() || changed || fired > 0
    }

    /// Take pending HTTP requests from JavaScript (fetch/XHR).
    pub fn take_pending_http_requests(&mut self) -> Vec<js::PendingHttpRequest> {
        self.js_runtime.take_pending_http_requests()
    }

    /// Same-document History API changes in insertion order, without a new fetch.
    pub fn take_history_changes(&mut self) -> Vec<js::PendingNavigationRequest> {
        let changes = self.js_runtime.take_history_changes();
        if let Some(last) = changes.last() {
            self.current_url.clone_from(&last.url);
        }
        changes
    }

    /// Traverse an adjacent route only if this document created both entries.
    pub fn traverse_document_history(&mut self, url: &str, forward: bool) -> bool {
        self.traverse_document_history_by(url, if forward { 1 } else { -1 })
    }

    /// Take a pending script traversal for verification against the tab.
    pub fn take_history_offset(&mut self) -> Option<isize> {
        self.js_runtime.take_history_offset()
    }

    /// Move only when this document owns the tab's expected destination.
    pub fn traverse_document_history_by(&mut self, url: &str, offset: isize) -> bool {
        if self.dom_val.is_none()
            || !self.js_runtime.traverse_history(&self.current_url, url, offset)
        {
            return false;
        }
        self.current_url = String::from(url);
        self.referrer_policy = Default::default();
        true
    }

    /// Take pending JavaScript-initiated page navigations.
    pub fn take_pending_navigation_requests(&mut self) -> Vec<js::PendingNavigationRequest> {
        self.js_runtime.take_pending_navigation_requests()
    }

    /// Check if there are active JS timers.
    pub fn has_timers(&self) -> bool {
        !self.js_runtime.timers.is_empty()
    }

    /// Check if JavaScript has timer callbacks or Promise jobs waiting.
    pub fn has_pending_js_work(&self) -> bool {
        self.js_runtime.has_pending_js_work()
    }

    /// Whether the start or end of a transition or animation still has to be
    /// told to the page, which takes a run of its scripts.
    pub fn has_effect_events(&self) -> bool {
        self.js_runtime.has_style_events()
    }

    /// Check if visual-only work still needs animation ticks.
    pub fn has_visual_work(&self) -> bool {
        self.pending_tiles
            || self.mouse_gone.is_some()
            || !self.smooth_scrolls.is_empty()
            || !self.js_runtime.active_animations.is_empty()
            || !self.js_runtime.active_transitions.is_empty()
            || !self.js_runtime.active_style_animations.is_empty()
    }

    /// Animation callbacks must keep their frame cadence even if some frames
    /// only accumulate time and do not produce DOM mutations.
    pub fn has_animation_frame_callbacks(&self) -> bool {
        self.js_runtime.timers.iter().any(|timer| timer.kind == js::TimerKind::AnimationFrame)
    }

    /// Number of active JS timers.
    pub fn timer_count(&self) -> usize {
        self.js_runtime.timers.len()
    }

    pub fn next_timer_delay_ms(&self) -> Option<u64> {
        self.js_runtime.next_timer_delay_ms()
    }

    /// Queue the terminal event for an external stylesheet and its imports.
    pub fn queue_stylesheet_event(&mut self, node: usize, href: &str, loaded: bool) {
        self.js_runtime.queue_stylesheet_event(node, href, loaded);
    }

    pub fn next_js_task_delay_ms(&self) -> Option<u64> {
        if self.js_runtime.has_pending_microtasks() {
            Some(0)
        } else {
            self.next_timer_delay_ms()
        }
    }

    /// Read the title once after a batch of DOM edits, after the script
    /// worker has returned this document to the UI thread.
    pub fn take_changed_title(&mut self) -> Option<String> {
        if !self.title_dirty || self.dom_val.is_none() {
            return None;
        }
        self.title_dirty = false;
        Some(self.get_title().unwrap_or_default())
    }

    /// Get the page title from the current DOM (if any).
    pub fn get_title(&self) -> Option<String> {
        self.dom_val.as_ref().and_then(|d| d.find_title())
    }

    /// Return an immediate `<meta http-equiv="refresh" content="0;url=...">`
    /// target, if the current document declares one.
    pub fn immediate_meta_refresh_url(&self) -> Option<String> {
        let dom = self.dom_val.as_ref()?;
        for (node_id, _) in dom.nodes.iter().enumerate() {
            if dom.tag(node_id) != Some(dom::Tag::Meta) {
                continue;
            }
            let http_equiv = dom.attr(node_id, "http-equiv").unwrap_or("");
            if !http_equiv.eq_ignore_ascii_case("refresh") {
                continue;
            }
            let content = dom.attr(node_id, "content").unwrap_or("").trim();
            let (delay_part, rest) = content.split_once(';').unwrap_or((content, ""));
            let delay = delay_part.trim().parse::<u32>().unwrap_or(0);
            if delay != 0 {
                continue;
            }
            for part in rest.split(';') {
                let part = part.trim();
                let Some((key, value)) = part.split_once('=') else {
                    continue;
                };
                if key.trim().eq_ignore_ascii_case("url") {
                    let value = value.trim().trim_matches('"').trim_matches('\'');
                    if !value.is_empty() {
                        return Some(String::from(value));
                    }
                }
            }
        }
        None
    }

    /// Get the total document height in pixels.
    pub fn total_height(&self) -> i32 {
        self.total_height_val
    }

    /// Get the viewport height in pixels.
    pub fn viewport_height(&self) -> u32 {
        self.viewport_height
    }

    /// Get the viewport width in pixels.
    pub fn viewport_width(&self) -> u32 {
        self.viewport_width.max(0) as u32
    }

    /// Return the approximate document-space bounds for a DOM node from the
    /// cached layout tree.
    pub fn node_bounds(&self, node_id: usize) -> Option<(i32, i32, i32, i32)> {
        self.layout_root.as_ref()?;
        let [x, y, w, h] = self.js_runtime.geometry.get(node_id).copied().flatten()?;
        let page = if self.js_runtime.geometry.fixed.get(node_id) == Some(&true) { self.shown_scroll_y } else { 0 };
        let stuck = self.dom_val.as_ref().map_or(0, |dom| js::stuck_by(&self.js_runtime.stuck, dom, node_id));
        Some((x, y + page + stuck, w, h))
    }

    pub fn layout_root_ref(&self) -> Option<&LayoutBox> {
        self.layout_root.as_ref()
    }

    /// Style resolution, box layout and painting for the last full render.
    /// A fresh view avoids incremental updates when comparing static captures.
    #[cfg(feature = "host")]
    pub fn full_render_us(&self) -> [u128; 3] {
        self.full_render_us
    }

    /// Return the last fully resolved computed style for a DOM node.
    pub fn resolved_style_ref(&self, node_id: usize) -> Option<&style::ComputedStyle> {
        self.resolved_styles_cache.get(node_id)
    }

    /// Build a Developer Tools inspector report for a DOM node.
    ///
    /// This is intentionally assembled in libwebview rather than Surf so the
    /// inspector sees the same selector matching, cached computed styles, and
    /// layout data the renderer used.
    pub fn devtools_inspector_report(&self, node_id: usize) -> Option<String> {
        let dom = self.dom_val.as_ref()?;
        if node_id >= dom.nodes.len() {
            return None;
        }
        Some(build_devtools_inspector_report(self, dom, node_id))
    }

    pub fn tile_canvas_ids(&self) -> Vec<u32> {
        self.renderer.tile_canvas_ids()
    }

    /// Distinguish legitimately white artwork from a missing tile in host captures.
    #[cfg(feature = "host")]
    pub fn viewport_has_pixels(&self, scroll_y: i32) -> bool {
        self.renderer.viewport_has_pixels(scroll_y, self.viewport_height)
    }

    /// Copy the already-rasterized viewport into a plain BGRA buffer.
    ///
    /// The caller should first render the requested viewport with
    /// `render_viewport_at`; this method intentionally reads the shared tile
    /// cache so host tools and Surf use the same renderer output.
    pub fn snapshot_viewport_pixels(
        &self,
        fb: &mut [u32],
        width: usize,
        height: usize,
        scroll_y: i32,
    ) {
        self.renderer
            .copy_viewport_pixels(fb, width, height, scroll_y, self.bg_color_cached);
    }

    /// Render tiles for the given scroll position (public wrapper).
    /// Returns `true` if there are pending tiles not yet rasterized.
    pub fn render_viewport_at(&mut self, scroll_y: i32) -> bool {
        let pending = self.render_viewport(scroll_y, false);
        self.last_render_scroll_y = scroll_y;
        self.pending_tiles = pending;
        pending
    }

    /// Render only immediately visible viewport tiles with a tiny per-frame
    /// budget. Used while the user is actively scrolling.
    pub fn render_scroll_frame_at(&mut self, scroll_y: i32) -> bool {
        let pending = self.render_viewport(scroll_y, true);
        self.last_render_scroll_y = scroll_y;
        self.pending_tiles = pending;
        pending
    }

    /// Use spare idle frames to prepare offscreen tiles ahead of the viewport.
    ///
    /// This is intentionally separate from `pending_tiles`: visible viewport
    /// work must keep its own priority, while this opportunistic path should
    /// disappear as soon as real user, network, script, or animation work
    /// arrives.
    pub fn prerender_idle_tiles(&mut self) -> bool {
        let root = match self.layout_root {
            Some(ref root) => root as *const LayoutBox,
            None => return false,
        };
        let scroll_y = self.scroll_state_y();
        let doc_w = self.paint_width as u32;
        let doc_h = (self.total_height_val as u32).max(1);

        // SAFETY: root points into self.layout_root which is not modified during rendering.
        unsafe {
            self.renderer.render_idle_prerender(
                &*root,
                &self.content_view,
                &self.images,
                doc_w,
                doc_h,
                self.viewport_height,
                scroll_y,
                self.bg_color_cached,
            )
        }
    }

    /// The offset a script or a fragment asked for. The host moves its view
    /// there and renders; the scroll event follows from that.
    pub fn take_page_scroll_request(&mut self) -> Option<i32> {
        let limit = (self.total_height_val - self.viewport_height as i32).max(0);
        let shift = core::mem::take(&mut self.page_scroll_shift);
        self.page_scroll_request.take()
            .or_else(|| (shift != 0).then(|| self.scroll_state_y() + shift))
            .map(|y| y.clamp(0, limit))
    }

    /// Go to a part of the current document. False while a script owns the
    /// document, or if it has no such part.
    pub fn follow_fragment(&mut self, fragment: &str) -> bool {
        fn top_of(bx: &LayoutBox, y: i32, id: usize) -> Option<i32> {
            let y = if bx.is_fixed { bx.y } else { y + bx.y };
            if bx.node_id == Some(id) {
                return Some(y);
            }
            bx.children.iter().find_map(|child| top_of(child, y - bx.scroll_top, id))
        }
        let Some(dom) = self.dom_val.as_ref() else { return false };
        let name = fragment::decode(fragment);
        let top = match fragment::target(dom, &name) {
            Some(id) => self.layout_root.as_ref().and_then(|root| top_of(root, 0, id)),
            None => fragment::is_top(&name).then_some(0),
        };
        self.page_scroll_request = top.or(self.page_scroll_request);
        top.is_some()
    }

    pub fn has_pending_tiles(&self) -> bool {
        self.pending_tiles
    }

    pub fn deferred_layout_upgrade_needed(&self, scroll_y: i32) -> bool {
        self.should_upgrade_deferred_layout(scroll_y)
    }

    /// Whether only the start of a long document has been laid out so far.
    pub fn has_deferred_layout(&self) -> bool {
        self.deferred_full_layout_pending
    }

    /// Lay out the rest of a long document after its first picture. Fixed
    /// dialogs and banners usually stand at the very end of the markup, and
    /// later passes can only reuse finished boxes of a complete layout.
    pub fn complete_deferred_layout(&mut self) -> bool {
        if !self.deferred_full_layout_pending {
            return false;
        }
        // A script worker may own the document at the moment.
        let Some(dom) = self.dom_val.take() else { return false };
        let complete_cascade = self.style_budget_for_document(&dom).is_none()
            && self.can_reuse_cached_styles_for_full_relayout(&dom);
        self.clear_deferred_layout_state();
        if complete_cascade {
            self.do_layout_and_render_with_cached_styles(&dom, None);
        } else {
            self.do_layout_and_render(&dom, None);
        }
        self.dom_val = Some(dom);
        true
    }

    fn pass_viewport(&mut self) {
        let gutter = self.gutter();
        if let Some(dom) = &mut self.dom_val {
            dom.gutter = gutter;
            dom.viewport = (self.viewport_width, self.viewport_height as i32);
        }
    }

    /// Resize the viewport and re-layout.
    pub fn resize(&mut self, w: u32, h: u32) {
        // Skip if dimensions haven't changed — avoids redundant relayouts.
        if self.viewport_width == w as i32 && self.viewport_height == h {
            return;
        }
        self.viewport_width = w as i32;
        self.page_width = self.viewport_width;
        self.paint_width = self.page_width;
        self.viewport_height = h;
        self.prepared_stylesheets = None;
        self.keyframes_dirty = true;
        self.js_runtime.set_viewport(w, h);
        self.pass_viewport();
        if !self.headless {
            self.scroll_view.set_size(w, h);
        }

        // If we have a DOM, re-layout (invalidates cached layout tree).
        if self.dom_val.is_some() {
            self.relayout();
        } else if !self.headless {
            self.content_view.set_size(w, h.max(1));
            self.color_page(self.base_background);
        }
    }

    /// Re-run layout and rendering with current DOM/stylesheets.
    pub fn relayout(&mut self) {
        self.layout_passes += 1;
        // Need to temporarily take the DOM to avoid borrow conflict.
        if let Some(mut d) = self.dom_val.take() {
            // Apply any pending JS mutations before re-rendering.
            if !self.js_runtime.mutations.is_empty() {
                let before = self.layouts;
                self.flush_pending_mutations(&mut d);
                // They may only have painted. The caller has a reason of its
                // own, for example a font that arrived.
                if self.layouts == before {
                    self.do_layout_and_render(&d, None);
                }
            } else if self.can_reuse_cached_styles_for_full_relayout(&d) {
                self.do_layout_and_render_with_cached_styles(&d, None);
            } else {
                self.do_layout_and_render(&d, None);
            }
            self.dom_val = Some(d);
        }
    }

    fn layout_budget_for_document(&self, dom: &dom::Dom) -> Option<i32> {
        if self.deferred_full_layout_pending && self.deferred_layout_budget_px > 0 {
            return Some(self.deferred_layout_budget_px);
        }
        let _ = dom;
        None
    }

    fn style_budget_for_document(&self, dom: &dom::Dom) -> Option<usize> {
        (self.deferred_full_layout_pending
            && self.deferred_style_node_budget > 0
            && self.deferred_style_node_budget < dom.nodes.len())
            .then_some(self.deferred_style_node_budget)
    }

    fn ensure_initial_progressive_budget(&mut self, dom: &dom::Dom) {
        let large_doc = dom.nodes.len() > 1800 && !self.skip_progressive_layout;
        let initial_large_document_layout =
            self.layout_root.is_none() && self.total_height_val == 0 && large_doc;
        if !initial_large_document_layout {
            return;
        }
        if self.deferred_layout_budget_px > 0 || self.deferred_style_node_budget > 0 {
            return;
        }

        let viewport_h = self.viewport_height.max(1) as i32;
        let budget_multiplier = if dom.nodes.len() > 7000 {
            4
        } else if dom.nodes.len() > 4000 {
            4
        } else {
            3
        };
        self.deferred_layout_budget_px = (viewport_h * budget_multiplier).max(4096);
        self.deferred_style_node_budget = if dom.nodes.len() > 7000 {
            4096
        } else if dom.nodes.len() > 4000 {
            3072
        } else {
            2048
        }
        .min(dom.nodes.len());
        self.deferred_budget_last_expand_ms = anyos_std::sys::uptime_ms() as u64;
        self.deferred_full_layout_pending = true;
        debug_surf!(
            "[webview] using progressive first-render budget: nodes={} style_budget={} layout_budget={}px",
            dom.nodes.len(),
            self.deferred_style_node_budget,
            self.deferred_layout_budget_px
        );
    }

    fn clear_deferred_layout_state(&mut self) {
        self.deferred_full_layout_pending = false;
        self.deferred_layout_budget_px = 0;
        self.deferred_style_node_budget = 0;
        self.deferred_budget_last_expand_ms = 0;
    }

    fn should_upgrade_deferred_layout(&self, scroll_y: i32) -> bool {
        if !self.deferred_full_layout_pending {
            return false;
        }
        let viewport_h = self.viewport_height.max(1) as i32;
        let upgrade_threshold = (viewport_h * 2).max(1024);
        scroll_y + upgrade_threshold >= self.total_height_val
    }

    /// After a budgeted (progressive) layout pass, decide whether a budget is
    /// still clipping the document.  The deferred state must stay pending only
    /// while content is actually being truncated: once the laid-out height fits
    /// inside the layout budget *and* every node was styled, the whole document
    /// has been laid out and the progressive state can be cleared.  `raw_height`
    /// is the un-normalized laid-out height, which equals the layout budget when
    /// (and only when) the budget cut the layout short.
    fn budgeted_layout_still_truncated(
        raw_height: i32,
        layout_budget: Option<i32>,
        style_budget: Option<usize>,
        node_count: usize,
    ) -> bool {
        let layout_truncated = layout_budget.map_or(false, |b| raw_height >= b);
        let style_truncated = style_budget.map_or(false, |nb| nb < node_count);
        layout_truncated || style_truncated
    }

    /// Extend the progressive layout budget after the user scrolled near the
    /// bottom of the laid-out region, then re-lay-out the document.  The budget
    /// grows geometrically so a long page converges in a few scroll steps
    /// instead of stalling on a single full layout; `do_layout_and_render`
    /// clears the deferred state automatically once the whole document fits
    /// (see `budgeted_layout_still_truncated`).
    ///
    /// Recompute styles when expanding the styled prefix. Once styles cover
    /// the entire document, growing only the visible height reuses the cascade.
    pub fn upgrade_deferred_layout(&mut self) {
        if !self.deferred_full_layout_pending {
            return;
        }
        // A JS worker temporarily owns the DOM. Keep both budgets intact
        // until it returns, including when a scroll reaches the current end.
        let Some(dom) = self.dom_val.take() else {
            return;
        };
        let viewport_h = self.viewport_height.max(1) as i32;
        let node_count = dom.nodes.len();
        let complete_cascade = self.style_budget_for_document(&dom).is_none()
            && self.can_reuse_cached_styles_for_full_relayout(&dom);

        self.deferred_layout_budget_px = self.deferred_layout_budget_px.saturating_mul(2).max(
            self.deferred_layout_budget_px
                .saturating_add(viewport_h * 4),
        );
        self.deferred_style_node_budget = self
            .deferred_style_node_budget
            .saturating_mul(2)
            .max(self.deferred_style_node_budget.saturating_add(4096))
            .min(node_count.max(1));
        self.deferred_budget_last_expand_ms = anyos_std::sys::uptime_ms() as u64;

        if complete_cascade {
            self.do_layout_and_render_with_cached_styles(&dom, None);
        } else {
            self.do_layout_and_render(&dom, None);
        }
        self.dom_val = Some(dom);
    }

    /// Repaint the current document from the cached layout tree without
    /// recomputing style or layout.
    ///
    /// This is the fast path for late image arrivals where geometry is already
    /// stable and only the visible tiles need fresh pixels.
    pub fn repaint_from_cached_layout(&mut self) {
        self.follow_view(self.scroll_state_y());
        let root = match self.layout_root.as_ref() {
            Some(root) => root,
            None => return,
        };

        let doc_w = self.paint_width.max(1) as u32;
        let doc_h = (self.total_height_val as u32).max(1);
        let scroll_y = self.scroll_state_y();
        let bg_color = if self.bg_color_cached != 0 {
            self.bg_color_cached
        } else {
            self.base_background
        };

        self.pending_tiles = self.renderer.repaint(
            root,
            &self.content_view,
            &self.images,
            doc_w,
            doc_h,
            self.viewport_height,
            scroll_y,
            bg_color,
        );
        self.last_render_scroll_y = scroll_y;
    }

    /// Advance CSS animations/transitions, JS timers, and scroll-based tile
    /// creation by `delta_ms` milliseconds.
    ///
    /// Returns `true` if any visual change occurred or pending tiles remain.
    pub fn tick(&mut self, delta_ms: u64) -> bool {
        self.tick_internal(delta_ms, true)
    }

    /// Advance only visual work (CSS animations/transitions, smooth scrolling,
    /// viewport tiles). Surf runs JS timers on its JavaScript worker so the UI
    /// thread stays a renderer/input loop instead of becoming a script pump.
    pub fn tick_visual_only(&mut self, delta_ms: u64) -> bool {
        self.tick_internal(delta_ms, false)
    }

    fn tick_internal(&mut self, delta_ms: u64, run_js_timers: bool) -> bool {
        let mut changed = self.notice_mouse_gone(delta_ms);

        // ── 1. Advance JS timers (setTimeout / setInterval / requestAnimationFrame). ──
        // Short-circuits internally when no timers exist (zero allocation).
        if run_js_timers && self.js_runtime.has_pending_js_work() {
            let quiet_throttled = self.js_quiet_timer_ticks >= JS_QUIET_TIMER_TICKS_BEFORE_THROTTLE
                && !self.has_animation_frame_callbacks() && !self.js_runtime.has_style_events();
            let mut timer_delta_ms = delta_ms;
            let mut run_js_timers = true;
            if quiet_throttled {
                self.js_timer_throttle_accum_ms += delta_ms;
                if self.js_timer_throttle_accum_ms < JS_QUIET_TIMER_THROTTLE_MS {
                    run_js_timers = false;
                    // Quiet analytics/consent retry loops should not keep the
                    // browser's 16 ms animation timer alive. If nothing else
                    // changes visually, the outer UI timer may go idle.
                } else {
                    timer_delta_ms = self.js_timer_throttle_accum_ms;
                    self.js_timer_throttle_accum_ms = 0;
                }
            }

            if run_js_timers {
                let mut dom = match self.dom_val.take() {
                    Some(d) => d,
                    None => return false,
                };
                let pending_http_before = self.js_runtime.pending_http_requests.len();
                let pending_nav_before = self.js_runtime.pending_navigation_requests.len();
                let pending_ws_before = self.js_runtime.pending_socket_requests();
                let fired = self.js_runtime.tick_with_budget(
                    &dom,
                    timer_delta_ms,
                    JS_TIMER_CALLBACK_BUDGET,
                );
                let produced_host_work = self.js_runtime.pending_http_requests.len()
                    != pending_http_before
                    || self.js_runtime.pending_navigation_requests.len() != pending_nav_before
                    || self.js_runtime.pending_socket_requests()
                        != pending_ws_before;
                if !self.js_runtime.mutations.is_empty() {
                    self.flush_pending_mutations(&mut dom);
                    changed = true;
                    self.js_quiet_timer_ticks = 0;
                    self.js_timer_throttle_accum_ms = 0;
                } else if produced_host_work {
                    changed = true;
                    self.js_quiet_timer_ticks = 0;
                    self.js_timer_throttle_accum_ms = 0;
                } else if fired > 0 {
                    self.js_quiet_timer_ticks = self.js_quiet_timer_ticks.saturating_add(1);
                    // Keep the tick loop alive for timer-driven async work, but
                    // once callbacks repeatedly produce no visible/host work they
                    // are throttled above instead of running at 60Hz forever.
                    changed = true;
                }
                self.dom_val = Some(dom);
            }
        } else if run_js_timers {
            self.js_quiet_timer_ticks = 0;
            self.js_timer_throttle_accum_ms = 0;
        }

        // ── 2. CSS animations & transitions ──────────────────────────────────────
        if !self.js_runtime.active_animations.is_empty()
            || !self.js_runtime.active_transitions.is_empty()
            || !self.js_runtime.active_style_animations.is_empty()
        {
            if !self.js_runtime.active_style_animations.is_empty() {
                let style_anim_mutations = self.js_runtime.advance_style_animations(delta_ms);
                if style_anim_mutations > 0 {
                    let mut dom = match self.dom_val.take() {
                        Some(d) => d,
                        None => return changed,
                    };
                    self.flush_pending_mutations(&mut dom);
                    self.dom_val = Some(dom);
                    changed = true;
                }
            }

            let (any_active, overrides) = self
                .js_runtime
                .advance_animations(delta_ms, &self.keyframes, &self.resolved_styles_cache);
            if !overrides.is_empty() {
                let seen = self.seen_animations(&overrides);
                if !seen.is_empty() && !self.paint_animation_frame(&seen) {
                    self.anim_overrides = overrides;
                    self.relayout();
                    self.anim_overrides.clear();
                }
                changed = true;
            }
            if any_active && !changed {
                // Even if no overrides this tick (e.g. in delay phase), keep
                // the animation loop alive.
                changed = true;
            }
        }

        // ── 2.5. Smooth scrolling for overflow containers ───────────────────────
        if self.advance_smooth_scrolls(delta_ms) {
            changed = true;
        }

        // ── 3. Scroll-based tile management (compositor-driven). ─────────────────
        // Per-tile canvases are positioned in the content_view.  The compositor
        // handles smooth scrolling natively.  We only need to create tile
        // canvases for rows entering the pre-render zone (incrementally, max
        // 2 per tick to avoid blocking the event loop).
        //
        // When pending tiles remain, we signal changed=true so the anim timer
        // keeps running until all visible tiles are rasterized.  The per-tick
        // limit prevents blocking the event loop.
        if self.layout_root.is_some() {
            let scroll_y = self.scroll_state_y();
            let delta = (scroll_y - self.last_render_scroll_y).abs();
            if delta > 4 || self.pending_tiles {
                let pending = self.render_viewport(scroll_y, false);
                self.last_render_scroll_y = scroll_y;
                self.pending_tiles = pending;
                changed = true;
                if pending {
                    changed = true;
                }
            }
        }

        changed
    }

    /// Ensure tile canvases exist for the visible viewport range.
    ///
    /// Uses the fast scroll path: only creates canvases for rows not yet
    /// present.  Cache-miss tiles are rasterized incrementally (max 2 per
    /// call).  Returns `true` if there are still pending tiles.
    /// Whether parts of the page keep their place on the screen while it
    /// scrolls. The embedder should then render in the scroll event itself.
    pub fn follows_scrolling(&self) -> bool {
        self.layout_root.as_ref().is_some_and(|root| root.subtree_has_viewport_positioned)
    }

    /// Put fixed and sticky boxes where they belong at this scroll position.
    fn follow_view(&mut self, scroll_y: i32) {
        let Some(root) = self.layout_root.as_ref() else { return };
        self.shown_scroll_y = scroll_y;
        let moved = root.follow_view(scroll_y, self.viewport_height as i32);
        self.renderer.refresh_paint_ranges(root, &moved.ranges);
        self.renderer.move_controls(&moved.controls);
        self.js_runtime.set_stuck(moved.stuck);
    }

    fn render_viewport(&mut self, scroll_y: i32, scrolling: bool) -> bool {
        self.js_runtime.page_scrolled(scroll_y);
        self.follow_view(scroll_y);
        // The display list is stored in the renderer — no layout_root needed
        // for scroll rendering.  We still pass root for API compatibility but
        // render_scroll ignores it (uses the display list instead).
        let root = match self.layout_root {
            Some(ref root) => root as *const LayoutBox,
            None => return false,
        };
        let doc_w = self.paint_width as u32;
        let doc_h = (self.total_height_val as u32).max(1);

        // SAFETY: root points into self.layout_root which is not modified during render_scroll().
        unsafe {
            self.renderer.render_scroll(
                &*root,
                &self.content_view,
                &self.images,
                doc_w,
                doc_h,
                self.viewport_height,
                scroll_y,
                self.bg_color_cached,
                scrolling,
                self.link_cb,
                self.link_cb_ud,
            )
        }
    }

    /// Clear all content (remove all controls, reset DOM).
    /// Used on full page navigation to destroy everything.
    pub fn clear(&mut self) {
        self.renderer.clear_all();
        self.waiting_frames.clear();
        self.waiting_embedded.clear();
        self.clear_late();
        self.frame_svg = None;
        self.images.clear();
        self.dom_val = None;
        self.layout_root = None;
        self.total_height_val = 0;
        self.last_render_scroll_y = 0;
        self.shown_scroll_y = 0;
        self.pending_tiles = false;
        self.clear_deferred_layout_state();
        if !self.headless {
            self.content_view
                .set_size(self.viewport_width as u32, self.viewport_height.max(1));
            self.color_page(self.base_background);
        }
    }

    /// Access the current DOM (if set).
    pub fn dom(&self) -> Option<&dom::Dom> {
        self.dom_val.as_ref()
    }

    /// Look up the link URL for a control ID (used in click callbacks).
    ///
    /// If the control_id matches any tile canvas, performs a hit-test using
    /// the mouse position translated to document coordinates.
    pub fn link_url_for(&self, control_id: u32) -> Option<&str> {
        // Tile canvas click: translate mouse to document coords and hit-test.
        if let Some((mx, doc_y)) = self.renderer.tile_hit_coords(control_id) {
            return self.link_url_for_node(self.hit_test_node_document(mx, doc_y)?);
        }
        // Legacy: real control link_map lookup.
        self.renderer
            .link_map
            .iter()
            .find(|(id, _)| *id == control_id)
            .map(|(_, url)| url.as_str())
            .filter(|url| Self::is_navigation_link(url))
    }

    // Passive controls have separate rectangular hit regions. They must
    // respect the same modal boundary as the DOM hit path.
    fn interactive_target(&self, id: usize) -> bool {
        let Some(dom) = self.dom_val.as_ref() else { return true };
        dom.active_modal().is_none_or(|modal| dom.within(id, modal))
    }

    /// The enabled button of a kind at a place of the page. What was hit may
    /// be a text or picture within a `<button>`.
    fn form_button_at(&self, x: i32, doc_y: i32, kind: &str) -> Option<usize> {
        let mut node = self.hit_test_node_document(x, doc_y)?;
        let dom = self.dom_val.as_ref()?;
        while !matches!(dom.tag(node), Some(dom::Tag::Button | dom::Tag::Input)) {
            node = dom.get(node).parent?;
        }
        let matches = match kind {
            "submit" => self.node_is_submit_button(node),
            _ => dom.attr(node, "type").is_some_and(|given| given.eq_ignore_ascii_case(kind)),
        };
        (matches && dom.attr(node, "disabled").is_none() && self.interactive_target(node)).then_some(node)
    }

    /// Check if a canvas click hit a submit button.  Returns the DOM node_id
    /// of the submit element, or None.
    pub fn canvas_submit_hit(&self, control_id: u32) -> Option<usize> {
        if let Some((mx, doc_y)) = self.renderer.tile_hit_coords(control_id) {
            return self.form_button_at(mx, doc_y, "submit");
        }
        None
    }

    /// Check if a canvas click hit a reset button.  Returns the DOM node_id
    /// of the reset element, or None.
    pub fn canvas_reset_hit(&self, control_id: u32) -> Option<usize> {
        if let Some((mx, doc_y)) = self.renderer.tile_hit_coords(control_id) {
            return self.form_button_at(mx, doc_y, "reset");
        }
        None
    }

    /// Check if a control is a reset button (canvas or legacy).
    pub fn is_reset_button(&self, control_id: u32) -> bool {
        self.canvas_reset_hit(control_id).is_some()
    }

    /// Check if a canvas click hit a color input. Returns the DOM node_id.
    pub fn canvas_color_input_hit(&self, control_id: u32) -> Option<usize> {
        if let Some((mx, doc_y)) = self.renderer.tile_hit_coords(control_id) {
            return self.renderer.hit_test_color_input_at(mx, doc_y).filter(|&id| self.interactive_target(id));
        }
        None
    }

    pub fn canvas_range_hit(&self, control_id: u32) -> Option<usize> {
        if let Some((mx, doc_y)) = self.renderer.tile_hit_coords(control_id) {
            return self.renderer.hit_test_range_at(mx, doc_y).filter(|&id| self.interactive_target(id));
        }
        None
    }

    fn select_option_nodes(dom: &dom::Dom, select_node: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let children = dom.get(select_node).children.clone();
        for cid in children {
            if dom.tag(cid) == Some(dom::Tag::Option) {
                out.push(cid);
            } else if dom.tag(cid) == Some(dom::Tag::Optgroup) {
                let group_children = dom.get(cid).children.clone();
                for gcid in group_children {
                    if dom.tag(gcid) == Some(dom::Tag::Option) {
                        out.push(gcid);
                    }
                }
            }
        }
        out
    }

    /// Keep what the markup said, for resetting the form.
    fn remember_default(dom: &mut dom::Dom, node: usize, name: &str) {
        let default = alloc::format!("data-webview-default-{name}");
        if dom.attr(node, &default).is_none() {
            let value = if dom.attr(node, name).is_some() { "1" } else { "0" };
            dom.set_attr(node, &default, value);
        }
    }

    fn set_flag(dom: &mut dom::Dom, node: usize, name: &str, on: bool) {
        Self::remember_default(dom, node, name);
        if on {
            dom.set_attr(node, name, "");
        } else {
            dom.remove_attr(node, name);
        }
    }

    /// Select the entry of a list that a user picked. Group labels count as
    /// entries but cannot be chosen.
    fn choose_option(&mut self, select: usize, entry: usize) -> bool {
        let Some(dom) = self.dom_val.as_mut() else { return false };
        let mut entries = Vec::new();
        for &child in &dom.get(select).children {
            match dom.tag(child) {
                Some(dom::Tag::Option) => entries.push(Some(child)),
                Some(dom::Tag::Optgroup) => {
                    entries.push(None);
                    entries.extend(dom.get(child).children.iter().copied()
                        .filter(|&id| dom.tag(id) == Some(dom::Tag::Option)).map(Some));
                }
                _ => {}
            }
        }
        let Some(Some(chosen)) = entries.get(entry).copied() else { return false };
        if dom.attr(chosen, "disabled").is_some() {
            return false;
        }
        if dom.attr(select, "multiple").is_some() {
            let on = dom.attr(chosen, "selected").is_none();
            Self::set_flag(dom, chosen, "selected", on);
        } else {
            for option in entries.into_iter().flatten() {
                Self::set_flag(dom, option, "selected", option == chosen);
            }
        }
        self.relayout();
        true
    }

    fn is_choice(dom: &dom::Dom, node: usize) -> bool {
        dom.tag(node) == Some(dom::Tag::Input) && dom.attr(node, "type")
            .is_some_and(|kind| kind.eq_ignore_ascii_case("checkbox") || kind.eq_ignore_ascii_case("radio"))
    }

    /// The check box or radio button that a click on `node` reaches, directly
    /// or through its label.
    fn choice_for(&self, node: usize) -> Option<usize> {
        self.control_for(node).filter(|&id| Self::is_choice(self.dom_val.as_ref().unwrap(), id))
    }

    /// The field a click here is for: it was hit itself or by its label.
    fn control_for(&self, mut node: usize) -> Option<usize> {
        use dom::Tag;
        let dom = self.dom_val.as_ref()?;
        loop {
            match dom.tag(node) {
                Some(Tag::Input) => return Some(node),
                Some(Tag::A | Tag::Button | Tag::Select | Tag::Textarea) => return None,
                Some(Tag::Label) => break,
                _ => node = dom.get(node).parent?,
            }
        }
        let control = match dom.attr(node, "for") {
            Some(id) => self.find_node_by_id(id)?,
            None => {
                let mut stack = dom.get(node).children.clone();
                stack.reverse();
                loop {
                    let next = stack.pop()?;
                    if matches!(dom.tag(next), Some(Tag::Input | Tag::Button | Tag::Select | Tag::Textarea)) {
                        break next;
                    }
                    stack.extend(dom.get(next).children.iter().rev());
                }
            }
        };
        Some(control)
    }

    /// Click a check box or radio button. It changes before the page hears
    /// of the click and changes back if the page cancels it (HTML 4.10.5.4).
    fn activate_choice(&mut self, node: usize, data: &js::EventData) {
        let Some(dom) = self.dom_val.as_mut() else { return };
        if dom.attr(node, "disabled").is_some() {
            return;
        }
        let radio = dom.attr(node, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("radio"));
        let was_checked = dom.attr(node, "checked").is_some();
        let mut before = None;
        if radio {
            let name = dom.attr(node, "name").filter(|name| !name.is_empty()).map(String::from);
            let form = Self::find_form_for_node_in_dom(dom, node);
            for other in 0..dom.nodes.len() {
                if other != node && name.is_some() && Self::is_choice(dom, other)
                    && dom.attr(other, "checked").is_some() && dom.attr(other, "name") == name.as_deref()
                    && dom.attr(other, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("radio"))
                    && Self::find_form_for_node_in_dom(dom, other) == form
                {
                    Self::set_flag(dom, other, "checked", false);
                    before = Some(other);
                }
            }
        }
        let checked = radio || !was_checked;
        Self::set_flag(dom, node, "checked", checked);
        self.relayout();
        let allowed = self.dispatch_dom_event_and_apply(node, "click", data);
        if checked == was_checked {
            return;
        }
        if allowed {
            self.announce_change(node);
        } else if let Some(dom) = self.dom_val.as_mut() {
            Self::set_flag(dom, node, "checked", was_checked);
            if let Some(other) = before {
                Self::set_flag(dom, other, "checked", true);
            }
            self.relayout();
        }
    }

    fn announce_change(&mut self, node: usize) {
        self.dispatch_dom_event_and_apply(node, "input", &js::EventData::None);
        self.dispatch_dom_event_and_apply(node, "change", &js::EventData::None);
    }

    pub fn set_range_for_canvas(&mut self, control_id: u32) -> bool {
        let Some(node_id) = self.canvas_range_hit(control_id) else {
            return false;
        };
        let Some((mx, _doc_y)) = self.renderer.tile_hit_coords(control_id) else {
            return false;
        };
        let Some(fc) = self
            .renderer
            .form_controls
            .iter()
            .find(|fc| fc.node_id == node_id && fc.kind == FormFieldKind::Range)
        else {
            return false;
        };
        let rel_x = (mx - fc.doc_x).clamp(0, fc.doc_w.max(1));
        let pct = (rel_x as f32 / fc.doc_w.max(1) as f32).clamp(0.0, 1.0);

        {
            let Some(dom) = self.dom_val.as_mut() else {
                return false;
            };
            let min_f: f32 = dom
                .attr(node_id, "min")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
            let max_f: f32 = dom
                .attr(node_id, "max")
                .and_then(|s| s.parse().ok())
                .unwrap_or(100.0);
            let default_value = String::from(dom.attr(node_id, "value").unwrap_or(""));
            let value = min_f + (max_f - min_f).max(0.0) * pct;
            let nearest_int = if value >= 0.0 {
                (value + 0.5) as i32
            } else {
                (value - 0.5) as i32
            };
            let diff = value - nearest_int as f32;
            let value_str = if diff <= 0.000_001 && diff >= -0.000_001 {
                alloc::format!("{}", nearest_int)
            } else {
                alloc::format!("{}", value)
            };
            if let dom::NodeType::Element { ref mut attrs, .. } = dom.get_mut(node_id).node_type {
                if attrs.iter().all(|a| a.name != "data-webview-default-value") {
                    attrs.push(dom::Attr {
                        name: String::from("data-webview-default-value"),
                        value: default_value,
                    });
                }
                if let Some(attr) = attrs.iter_mut().find(|a| a.name == "value") {
                    attr.value = value_str;
                } else {
                    attrs.push(dom::Attr {
                        name: String::from("value"),
                        value: value_str,
                    });
                }
            }
        }
        self.relayout();
        self.announce_change(node_id);
        true
    }

    pub fn set_color_for_canvas(&mut self, control_id: u32) -> bool {
        let Some(node_id) = self.canvas_color_input_hit(control_id) else {
            return false;
        };
        let Some((mx, doc_y)) = self.renderer.tile_hit_coords(control_id) else {
            return false;
        };
        let Some(fc) = self
            .renderer
            .form_controls
            .iter()
            .find(|fc| fc.node_id == node_id && fc.kind == FormFieldKind::Color)
        else {
            return false;
        };
        let rel_x = (mx - fc.doc_x).clamp(0, fc.doc_w.max(1) - 1);
        let rel_y = (doc_y - fc.doc_y).clamp(0, fc.doc_h.max(1) - 1);
        let width = fc.doc_w.max(1) as u32;
        let height = fc.doc_h.max(1) as u32;

        // Map click position onto a simple HSV picker:
        // horizontal = hue, vertical = value, saturation fixed high.
        let hue = rel_x as u32 * 360 / width;
        let value = 255u32.saturating_sub(rel_y as u32 * 155 / height);
        let saturation = 220u32;
        let color = hsv_to_rgb_u32(hue.min(359), saturation, value.max(100));
        let color_hex = color_to_hex(color);

        if let Some(dom) = self.dom_val.as_mut() {
            let default_value = String::from(dom.attr(node_id, "value").unwrap_or("#000000"));
            if let dom::NodeType::Element { ref mut attrs, .. } = dom.get_mut(node_id).node_type {
                if attrs.iter().all(|a| a.name != "data-webview-default-value") {
                    attrs.push(dom::Attr {
                        name: String::from("data-webview-default-value"),
                        value: default_value,
                    });
                }
            }
        }
        self.set_color_input_value(node_id, &color_hex);
        true
    }

    /// Set the color value for a color input control.
    pub fn set_color_input_value(&mut self, node_id: usize, color_hex: &str) {
        if let Some(dom) = self.dom_val.as_mut() {
            if let dom::NodeType::Element { ref mut attrs, .. } = dom.get_mut(node_id).node_type {
                if let Some(attr) = attrs.iter_mut().find(|a| a.name == "value") {
                    attr.value = String::from(color_hex);
                } else {
                    attrs.push(dom::Attr {
                        name: String::from("value"),
                        value: String::from(color_hex),
                    });
                }
            }
        }
        // Update the native control's text and background color.
        if let Some(fc) = self
            .renderer
            .form_controls
            .iter()
            .find(|fc| fc.node_id == node_id)
        {
            if fc.control_id != 0 {
                let ctrl = ui::Control::from_id(fc.control_id);
                ctrl.set_text(color_hex);
                let color = renderer::parse_color_value(color_hex);
                ctrl.set_color(color);
            }
        }
        self.relayout();
    }

    /// Reset all form controls in the form containing the given reset button.
    /// Restores each control to its initial/default value (HTML §4.10.22.3).
    pub fn reset_form(&mut self, control_id: u32) {
        let node_id = match self.canvas_reset_hit(control_id) {
            Some(n) => n,
            None => return,
        };
        let dom = match self.dom_val.as_mut() {
            Some(d) => d,
            None => return,
        };

        let form_id = match Self::find_form_for_node_in_dom(dom, node_id) {
            Some(id) => id,
            None => return,
        };

        // Reset all form controls that are descendants of this form.
        for fc in &self.renderer.form_controls {
            if Self::find_form_for_node_in_dom(dom, fc.node_id) != Some(form_id) {
                continue;
            }

            self.js_runtime.reset_value(dom, fc.node_id);
            match fc.kind {
                FormFieldKind::TextInput | FormFieldKind::Password => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let default_val = dom.attr(fc.node_id, "value").unwrap_or("");
                    ui::Control::from_id(fc.control_id).set_text(default_val);
                }
                FormFieldKind::Checkbox => {
                    let checked = dom
                        .attr(fc.node_id, "data-webview-default-checked")
                        .map(|s| s == "1")
                        .unwrap_or_else(|| dom.attr(fc.node_id, "checked").is_some());
                    if let dom::NodeType::Element { ref mut attrs, .. } =
                        dom.get_mut(fc.node_id).node_type
                    {
                        if checked {
                            if attrs.iter().all(|a| a.name != "checked") {
                                attrs.push(dom::Attr {
                                    name: String::from("checked"),
                                    value: String::new(),
                                });
                            }
                        } else if let Some(pos) = attrs.iter().position(|a| a.name == "checked") {
                            attrs.remove(pos);
                        }
                    }
                    if fc.control_id == 0 {
                        continue;
                    }
                    ui::Control::from_id(fc.control_id).set_state(if checked { 1 } else { 0 });
                }
                FormFieldKind::Radio => {
                    let checked = dom
                        .attr(fc.node_id, "data-webview-default-checked")
                        .map(|s| s == "1")
                        .unwrap_or_else(|| dom.attr(fc.node_id, "checked").is_some());
                    if let dom::NodeType::Element { ref mut attrs, .. } =
                        dom.get_mut(fc.node_id).node_type
                    {
                        if checked {
                            if attrs.iter().all(|a| a.name != "checked") {
                                attrs.push(dom::Attr {
                                    name: String::from("checked"),
                                    value: String::new(),
                                });
                            }
                        } else if let Some(pos) = attrs.iter().position(|a| a.name == "checked") {
                            attrs.remove(pos);
                        }
                    }
                    if fc.control_id == 0 {
                        continue;
                    }
                    ui::Control::from_id(fc.control_id).set_state(if checked { 1 } else { 0 });
                }
                FormFieldKind::Textarea => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let default_val = dom.text_content(fc.node_id);
                    ui::Control::from_id(fc.control_id).set_text(default_val.trim());
                }
                FormFieldKind::Select => {
                    if fc.control_id == 0 {
                        let option_nodes = Self::select_option_nodes(dom, fc.node_id);
                        for option_id in option_nodes {
                            if let dom::NodeType::Element { ref mut attrs, .. } =
                                dom.get_mut(option_id).node_type
                            {
                                let selected = attrs
                                    .iter()
                                    .find(|a| a.name == "data-webview-default-selected")
                                    .map(|a| a.value.as_str() == "1")
                                    .unwrap_or_else(|| attrs.iter().any(|a| a.name == "selected"));
                                if selected {
                                    if attrs.iter().all(|a| a.name != "selected") {
                                        attrs.push(dom::Attr {
                                            name: String::from("selected"),
                                            value: String::new(),
                                        });
                                    }
                                } else if let Some(pos) =
                                    attrs.iter().position(|a| a.name == "selected")
                                {
                                    attrs.remove(pos);
                                }
                            }
                        }
                        continue;
                    }
                    // Reset to the initially-selected option (first with `selected` attr).
                    let mut sel_idx: u32 = 0;
                    let mut idx: u32 = 0;
                    let children = &dom.get(fc.node_id).children;
                    for &cid in children {
                        if dom.tag(cid) == Some(dom::Tag::Option) {
                            if dom.attr(cid, "selected").is_some() {
                                sel_idx = idx;
                                break;
                            }
                            idx += 1;
                        }
                    }
                    ui::Control::from_id(fc.control_id).set_state(sel_idx);
                }
                FormFieldKind::Range => {
                    if fc.control_id == 0 {
                        if let dom::NodeType::Element { ref mut attrs, .. } =
                            dom.get_mut(fc.node_id).node_type
                        {
                            let default_val = attrs
                                .iter()
                                .find(|a| a.name == "data-webview-default-value")
                                .map(|a| a.value.clone())
                                .unwrap_or_else(|| {
                                    attrs
                                        .iter()
                                        .find(|a| a.name == "value")
                                        .map(|a| a.value.clone())
                                        .unwrap_or_default()
                                });
                            if let Some(attr) = attrs.iter_mut().find(|a| a.name == "value") {
                                attr.value = default_val;
                            } else {
                                attrs.push(dom::Attr {
                                    name: String::from("value"),
                                    value: default_val,
                                });
                            }
                        }
                        continue;
                    }
                    let min_f: f32 = dom
                        .attr(fc.node_id, "min")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0.0);
                    let max_f: f32 = dom
                        .attr(fc.node_id, "max")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(100.0);
                    let val_f: f32 = dom
                        .attr(fc.node_id, "value")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(50.0);
                    let pct = if max_f > min_f {
                        ((val_f - min_f) / (max_f - min_f) * 100.0) as u32
                    } else {
                        50
                    };
                    ui::Control::from_id(fc.control_id).set_state(pct.min(100));
                }
                FormFieldKind::Number => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let default_val = dom.attr(fc.node_id, "value").unwrap_or("");
                    ui::Control::from_id(fc.control_id).set_text(default_val);
                }
                FormFieldKind::Date
                | FormFieldKind::Month
                | FormFieldKind::Week
                | FormFieldKind::Time
                | FormFieldKind::DatetimeLocal => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    // Parse the default value attribute and pack into state.
                    let default_val = dom.attr(fc.node_id, "value").unwrap_or("");
                    let packed = parse_value_to_packed(default_val, fc.kind);
                    ui::Control::from_id(fc.control_id).set_state(packed);
                }
                FormFieldKind::Color => {
                    if fc.control_id == 0 {
                        if let dom::NodeType::Element { ref mut attrs, .. } =
                            dom.get_mut(fc.node_id).node_type
                        {
                            let default_val = attrs
                                .iter()
                                .find(|a| a.name == "data-webview-default-value")
                                .map(|a| a.value.clone())
                                .unwrap_or_else(|| {
                                    attrs
                                        .iter()
                                        .find(|a| a.name == "value")
                                        .map(|a| a.value.clone())
                                        .unwrap_or_else(|| String::from("#000000"))
                                });
                            if let Some(attr) = attrs.iter_mut().find(|a| a.name == "value") {
                                attr.value = default_val;
                            } else {
                                attrs.push(dom::Attr {
                                    name: String::from("value"),
                                    value: default_val,
                                });
                            }
                        }
                        continue;
                    }
                    let default_val = dom.attr(fc.node_id, "value").unwrap_or("#000000");
                    let color = renderer::parse_color_value(default_val);
                    ui::Control::from_id(fc.control_id).set_state(color);
                }
                _ => {}
            }
        }

        let _ = dom;
        self.relayout();
    }

    // ── Text selection ───────────────────────────────────────────────────────

    /// Currently selected text, if any.
    pub fn selected_text(&self) -> Option<String> {
        self.renderer.selected_text()
    }

    pub fn has_selection(&self) -> bool {
        self.renderer.selection().is_some()
    }

    /// Drop the current selection and repaint the affected tiles.
    pub fn clear_selection(&mut self) {
        self.selection_drag = None;
        if self.renderer.set_selection(None) {
            self.repaint_from_cached_layout();
        }
    }

    /// Select the whole document.
    pub fn select_all(&mut self) {
        let h = self.total_height_val.max(1);
        let w = self.paint_width.max(1);
        let sel = renderer::TextSelectionPoints { ax: 0, ay: 0, fx: w, fy: h };
        if self.renderer.set_selection_points(sel) {
            self.repaint_from_cached_layout();
        }
    }

    /// Whether the user can select the text of an element
    /// (https://www.w3.org/TR/css-ui-4/#content-selection).
    fn is_selectable(&self, mut id: usize) -> bool {
        let Some(dom) = self.dom_val.as_ref() else { return true };
        loop {
            match self.resolved_styles_cache.get(id).map(|style| style.user_select) {
                Some(style::UserSelectVal::None) => return false,
                Some(style::UserSelectVal::Text | style::UserSelectVal::All) => return true,
                _ if dom.tag(id) == Some(dom::Tag::Button) => return false,
                _ => {}
            }
            let Some(parent) = dom.nodes.get(id).and_then(|node| node.parent) else { return true };
            id = parent;
        }
    }

    fn selection_press(&mut self, x: i32, doc_y: i32, selectable: bool) {
        let now = self.input_time.take().unwrap_or_else(anyos_std::sys::uptime_ms);
        let (t, lx, ly, n) = self.last_press;
        let again = n > 0 && now.wrapping_sub(t) < 500 && near((lx, ly), (x, doc_y));
        let count = if again { n.saturating_add(1) } else { 1 };
        self.last_press = (now, x, doc_y, count);
        if !selectable {
            self.selection_drag = None;
            return;
        }
        // Third element: true once the pointer was dragged. Selecting a word
        // by pressing twice still is a click for the page.
        self.selection_drag = Some((x, doc_y, false));
        let changed = if count >= 2 {
            self.renderer.select_unit_at(x, doc_y, count)
        } else {
            self.renderer.set_selection(None)
        };
        if changed {
            self.repaint_from_cached_layout();
        }
    }

    /// Extend the drag selection to the pointer. Returns true if a
    /// selection drag is in progress.
    fn selection_drag_to(&mut self, x: i32, doc_y: i32) -> bool {
        let Some((ax, ay, _)) = self.selection_drag else { return false };
        if (x - ax).abs() < 4 && (doc_y - ay).abs() < 4 {
            return true;
        }
        self.selection_drag = Some((ax, ay, true));
        let sel = renderer::TextSelectionPoints { ax, ay, fx: x, fy: doc_y };
        if self.renderer.set_selection_points(sel) {
            self.repaint_from_cached_layout();
        }
        true
    }

    /// Finish a drag. Returns true when the gesture selected text
    /// (so it must not also activate a link or button).
    fn selection_release(&mut self) -> bool {
        let moved = self.selection_drag.take().is_some_and(|(_, _, m)| m);
        moved && self.renderer.selection().is_some()
    }

    // ── Viewport-coordinate hit-test helpers (for host/surf-host) ────────────

    /// Find the link URL at viewport position (vx, vy) given a scroll offset.
    /// Returns the URL string if a link was hit, else None.
    pub fn hit_test_link_viewport(&self, vx: i32, vy: i32, scroll_y: i32) -> Option<&str> {
        self.link_url_for_node(self.hit_test_node_viewport(vx, vy, scroll_y)?)
    }

    // Click handlers have already run. A script URL on a button is not
    // a relative HTTP path and must not navigate away from the page.
    fn is_navigation_link(url: &str) -> bool {
        !url.trim_start().get(.."javascript:".len()).is_some_and(|s| s.eq_ignore_ascii_case("javascript:"))
    }

    /// Resolve the default action from the original click target. A dialog
    /// that hides itself on click must not activate a link underneath it.
    pub fn link_url_for_node(&self, mut id: usize) -> Option<&str> {
        use dom::Tag;
        let dom = self.dom_val.as_ref()?;
        while let Some(node) = dom.nodes.get(id) {
            match dom.tag(id) {
                Some(Tag::A) => return dom.attr(id, "href").filter(|url| Self::is_navigation_link(url)),
                Some(Tag::Button | Tag::Input | Tag::Select | Tag::Textarea) => return None,
                _ => id = node.parent?,
            }
        }
        None
    }

    /// What the link around `id` asks to download, if it has a `download`
    /// attribute.
    pub fn link_download_for_node(&self, mut id: usize) -> Option<js::Download> {
        let dom = self.dom_val.as_ref()?;
        while dom.tag(id) != Some(dom::Tag::A) {
            id = dom.nodes.get(id)?.parent?;
        }
        self.js_runtime.link_download(dom, id)
    }

    /// Find the submit-button DOM node_id at viewport position (vx, vy).
    pub fn hit_test_submit_viewport(&self, vx: i32, vy: i32, scroll_y: i32) -> Option<usize> {
        self.form_button_at(vx, scroll_y + vy, "submit")
    }

    /// Find the form control (TextInput / Textarea) at viewport position (vx, vy).
    /// Returns the control_id of the matching form control, or None.
    pub fn hit_test_form_control_viewport(&self, vx: i32, vy: i32, scroll_y: i32) -> Option<u32> {
        self.renderer.hit_test_form_at(vx, scroll_y + vy)
    }

    /// Find the topmost DOM node at viewport position `(vx, vy)`.
    pub fn hit_test_node_viewport(&self, vx: i32, vy: i32, scroll_y: i32) -> Option<usize> {
        self.hit_test_node_document(vx, scroll_y + vy)
    }

    fn mouse_target(&self, hit: Option<usize>) -> Option<usize> {
        let dom = self.dom_val.as_ref()?;
        // Beside all boxes lies the root element (CSSOM View, 5).
        let mut id = hit.or_else(|| {
            (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(dom::Tag::Html) && dom.within(id, 0))
        })?;
        while !matches!(dom.nodes.get(id)?.node_type, dom::NodeType::Element { .. }) {
            id = dom.nodes[id].parent?;
        }
        Some(id)
    }

    /// The canvas reports tile-local positions. A drag can move outside the
    /// pressed tile, so preserve signed coordinates and convert exactly once.
    fn control_hit(&self, id: u32) -> (Option<usize>, i32, i32, i32) {
        let scroll = self.scroll_state_y();
        if let Some((x, doc_y)) = self.renderer.tile_hit_coords(id) {
            (self.hit_test_node_document(x, doc_y), x, doc_y - scroll, scroll)
        } else {
            (self.node_id_for_control(id), 0, 0, scroll)
        }
    }

    /// Dispatch a DOM click at viewport position `(vx, vy)`.
    pub fn dispatch_click_at_viewport(&mut self, vx: i32, vy: i32, scroll_y: i32) -> bool {
        let hit = self.hit_test_node_viewport(vx, vy, scroll_y);
        self.dispatch_click(hit, vx, vy, scroll_y)
    }

    pub fn dispatch_click(&mut self, hit: Option<usize>, x: i32, y: i32, scroll: i32) -> bool {
        // Presses of the same place shortly after each other count up. A
        // native control has no presses of its own here.
        let (_, px, py, count) = self.last_press;
        let clicks = if near((px, py), (x, y.saturating_add(scroll))) { count.max(1) } else { 1 };
        let at = hover::MouseAt { x, y, scroll, pressed: false, clicks };
        let allowed = self.click_once(hit, at);
        if clicks % 2 == 0 {
            if let Some(id) = self.mouse_target(hit) {
                self.dispatch_mouse_event_if_listened(id, "dblclick", &at.mouse(None));
            }
        }
        allowed
    }

    fn click_once(&mut self, hit: Option<usize>, at: hover::MouseAt) -> bool {
        let hover::MouseAt { x, y, scroll, .. } = at;
        let Some(id) = self.mouse_target(hit) else { return true };
        if self.dispatch_frame_click(id, x, y.saturating_add(scroll)) {
            return false;
        }
        let modal = self.dom_val.as_ref().and_then(dom::Dom::active_modal);
        if modal.is_some() && !self.interactive_target(id) {
            return false;
        }
        let data = at.mouse(None);
        let choice = self.choice_for(id);
        if choice == Some(id) {
            self.activate_choice(id, &data);
            return false;
        }
        self.set_video_click_activation(true);
        let allowed = self.dispatch_dom_event_and_apply(id, "click", &data);
        self.set_video_click_activation(false);
        if let Some(choice) = choice.filter(|_| allowed) {
            self.activate_choice(choice, &data);
            return false;
        }
        if allowed && (self.toggle_details(id) || self.click_wants_files(id)) {
            return false;
        }
        // The click may have closed a modal. Default actions would then
        // re-hit the newly exposed page and activate an unrelated control.
        allowed && modal == self.dom_val.as_ref().and_then(dom::Dom::active_modal)
    }

    /// Open or close `<details>` when the click was on its summary, unless
    /// something interactive inside the summary handles the click.
    fn toggle_details(&mut self, mut id: usize) -> bool {
        use dom::Tag;
        let Some(dom) = self.dom_val.as_mut() else { return false };
        while !dom.is_details_summary(id) {
            if matches!(dom.tag(id), Some(Tag::A | Tag::Button | Tag::Input | Tag::Select | Tag::Textarea | Tag::Label)) {
                return false;
            }
            let Some(parent) = dom.nodes.get(id).and_then(|node| node.parent) else { return false };
            id = parent;
        }
        let Some(details) = dom.nodes[id].parent else { return false };
        if let dom::NodeType::Element { attrs, .. } = &mut dom.nodes[details].node_type {
            let before = attrs.len();
            attrs.retain(|attr| attr.name != "open");
            if attrs.len() == before {
                attrs.push(dom::Attr { name: String::from("open"), value: String::new() });
            }
        }
        self.relayout();
        self.dispatch_dom_event_and_apply(details, "toggle", &js::EventData::None);
        true
    }

    /// Find the topmost DOM node hit on a tile canvas control.
    pub fn hit_test_node_canvas(&self, canvas_ctrl_id: u32) -> Option<usize> {
        let (mx, doc_y) = self.renderer.tile_hit_coords(canvas_ctrl_id)?;
        self.hit_test_node_document(mx, doc_y)
    }

    /// Returns true when the browser default action may continue.
    pub fn dispatch_click_for_control(&mut self, id: u32) -> bool {
        let (hit, x, y, scroll) = self.control_hit(id);
        self.dispatch_click(hit, x, y, scroll)
    }

    pub fn handle_mouse_move_at_viewport(&mut self, x: i32, y: i32, scroll: i32) -> bool {
        self.selection_drag_to(x, scroll + y);
        let hit = self.hit_test_node_viewport(x, y, scroll);
        self.dispatch_mouse_input(hit, x, y, scroll, None)
    }

    pub fn handle_mouse_move_for_control(&mut self, id: u32) -> bool {
        let (hit, x, y, scroll) = self.control_hit(id);
        self.dispatch_mouse_input(hit, x, y, scroll, None)
    }

    pub fn canvas_viewport_point(&self, id: u32) -> Option<(i32, i32, i32)> {
        let (x, doc_y) = self.renderer.tile_hit_coords(id)?;
        let scroll = self.scroll_state_y();
        Some((x, doc_y - scroll, scroll))
    }

    pub fn handle_mouse_button_at_viewport(
        &mut self,
        x: i32,
        y: i32,
        scroll: i32,
        down: bool,
    ) -> bool {
        self.mouse_button_click_target(x, y, scroll, down).is_some()
    }

    /// Keep a press within a button when its feedback layer hides or moves.
    /// Never turn a drag between two different controls into an activation.
    fn release_target(&self, released: usize) -> Option<usize> {
        let pressed = self.selector_state.active_node?;
        if pressed == released {
            return Some(pressed);
        }
        let dom = self.dom_val.as_ref()?;
        let path_to_button = |mut id: usize| {
            let mut path = Vec::new();
            for _ in 0..dom.nodes.len() {
                path.push(id);
                if dom.tag(id) == Some(dom::Tag::Button) {
                    return Some(path);
                }
                id = dom.nodes.get(id)?.parent?;
            }
            None
        };
        let down = path_to_button(pressed)?;
        let up = path_to_button(released)?;
        down.iter().rev().zip(up.iter().rev())
            .take_while(|(a, b)| a == b)
            .last().map(|(id, _)| *id)
    }

    /// Say when the press that is passed on next has happened, in
    /// milliseconds of `uptime_ms`. Presses that waited for a busy page would
    /// otherwise count as pressed twice.
    pub fn set_press_time(&mut self, time: u32) {
        self.input_time = Some(time);
    }

    /// Resolve the click before releasing :active. The resulting relayout
    /// can immediately reveal a different element under the same point.
    pub fn mouse_button_click_target(
        &mut self,
        x: i32,
        y: i32,
        scroll: i32,
        down: bool,
    ) -> Option<usize> {
        let target = self.mouse_target(self.hit_test_node_viewport(x, y, scroll));
        let clicked = if down {
            self.selection_press(x, scroll + y, target.map_or(true, |id| self.is_selectable(id)));
            None
        } else if self.selection_release() {
            None
        } else {
            target.and_then(|id| self.release_target(id))
        };
        let active = if down { target } else { None };
        if self.selector_state.active_node != active || self.selector_state.hovered_node != target {
            self.selector_state.active_node = active;
            self.selector_state.hovered_node = target;
            self.relayout();
        }
        self.dispatch_mouse_input(target, x, y, scroll, Some(down));
        clicked
    }

    /// A captured pointer continues to address the pressed element even if
    /// the cursor crosses another element before the next layout commits.
    fn dispatch_mouse_input(
        &mut self,
        hit: Option<usize>,
        x: i32,
        y: i32,
        scroll: i32,
        button_change: Option<bool>,
    ) -> bool {
        let mut mouse = self.js_runtime.mouse_pointer.get();
        if let Some(down) = button_change {
            mouse.pressed = down;
            if down {
                mouse.capture = None;
            }
        }
        if let Some(mut id) = mouse.capture {
            let Some(dom) = self.dom_val.as_ref() else { return false };
            while let Some(parent) = dom.nodes.get(id).and_then(|n| n.parent) {
                id = parent;
            }
            if id != 0 {
                mouse.capture = None;
            }
        }
        self.js_runtime.mouse_pointer.set(mouse);
        let target = mouse.capture.or_else(|| self.mouse_target(hit));
        let clicks = if button_change.is_some() { self.last_press.3 } else { 0 };
        let at = hover::MouseAt { x, y, scroll, pressed: mouse.pressed, clicks };
        let Some(down) = button_change else { return self.move_mouse(target, at) };
        let (pointer_name, mouse_name) = if down { ("pointerdown", "mousedown") } else { ("pointerup", "mouseup") };
        let mut changed = false;
        if let Some(id) = target {
            changed |= self.dispatch_mouse_event_if_listened(id, pointer_name, &at.pointer(true, None));
        }
        if !down {
            self.js_runtime.mouse_pointer.set(js::MousePointer::default());
        }
        if let Some(id) = target {
            changed |= self.dispatch_mouse_event_if_listened(id, mouse_name, &at.mouse(None));
        }
        changed
    }

    fn dispatch_mouse_event_if_listened(
        &mut self,
        node_id: usize,
        event_name: &str,
        data: &js::EventData,
    ) -> bool {
        let Some(dom) = self.dom_val.as_ref() else {
            return false;
        };
        if !self
            .js_runtime
            .has_event_listener_for_node_path(dom, node_id, event_name)
        {
            return false;
        }
        let _ = self.dispatch_dom_event_and_apply(node_id, event_name, data);
        true
    }

    /// Route input from a focused rendering canvas to the page's active
    /// element. Native form widgets handle their own keyboard events.
    pub fn dispatch_canvas_key(&mut self, down: bool, mut data: js::EventData) {
        let Some(dom) = self.dom_val.as_ref() else { return };
        let Some(target) = self.js_runtime.keyboard_target(dom) else { return };
        let js::EventData::Keyboard { ref mut char_code, .. } = data else { return };
        let printable = core::mem::take(char_code);
        let event = if down { "keydown" } else { "keyup" };
        let allowed = self.dispatch_dom_event_and_apply(target, event, &data);
        // The space bar clicks when it is released.
        if !down && allowed && matches!(&data, js::EventData::Keyboard { key_code: 32, .. })
            && self.dom_val.as_ref().is_some_and(|dom| Self::is_choice(dom, target))
        {
            self.activate_choice(target, &hover::MouseAt { x: 0, y: 0, scroll: 0, pressed: false, clicks: 0 }.mouse(None));
        }
        if down && allowed && printable != 0 {
            if let js::EventData::Keyboard { char_code, which, key_code, .. } = &mut data {
                *char_code = printable;
                *which = printable;
                *key_code = printable;
            }
            self.dispatch_dom_event_and_apply(target, "keypress", &data);
        }
    }

    /// Tell the page what a user did in a native text control. The control
    /// has already handled it, so a page cannot prevent the default action.
    pub fn control_input(&mut self, control_id: u32, input: ControlInput) {
        let Some((node, kind)) = self.renderer.form_controls.iter()
            .find(|fc| fc.control_id == control_id).map(|fc| (fc.node_id, fc.kind)) else { return };
        match input {
            ControlInput::Focus => {
                self.dispatch_dom_event_and_apply(node, "focus", &js::EventData::MoveFocus { to: true });
            }
            ControlInput::Blur => {
                self.finish_edit(node);
                self.dispatch_dom_event_and_apply(node, "blur", &js::EventData::MoveFocus { to: false });
            }
            ControlInput::Text if kind == FormFieldKind::Select => {
                let entry = ui::Control::from_id(control_id).get_state() as usize;
                if self.choose_option(node, entry) {
                    self.announce_change(node);
                }
            }
            ControlInput::Text if matches!(kind, FormFieldKind::Range | FormFieldKind::Color) => {
                // The widget also reports the release, with the same value.
                let Some(mut dom) = self.dom_val.take() else { return };
                let before = dom.attr(node, "value").map(String::from);
                self.sync_native_form_controls_into_dom(&mut dom);
                let changed = dom.attr(node, "value") != before.as_deref();
                self.dom_val = Some(dom);
                if changed {
                    self.announce_change(node);
                }
            }
            ControlInput::Text => {
                self.edited_node = Some(node);
                let key = core::mem::take(&mut self.last_key);
                let input_type = match key.as_str() {
                    "Backspace" => "deleteContentBackward",
                    "Delete" => "deleteContentForward",
                    "Enter" => "insertLineBreak",
                    _ => "insertText",
                };
                let data = (key.chars().count() == 1).then_some(key);
                self.dispatch_dom_event_and_apply(node, "input", &js::EventData::Input {
                    data, input_type: input_type.into(), is_composing: false,
                });
            }
            ControlInput::Key { down, mut data } => {
                let js::EventData::Keyboard { ref key, ref mut char_code, .. } = data else { return };
                // Submitting a single line field reports this key itself.
                if key == "Enter" && kind != FormFieldKind::Textarea {
                    return;
                }
                if down {
                    self.last_key = key.clone();
                }
                let printable = core::mem::take(char_code);
                let allowed = self.dispatch_dom_event_and_apply(node, if down { "keydown" } else { "keyup" }, &data);
                if down && allowed && printable != 0 {
                    if let js::EventData::Keyboard { char_code, which, key_code, .. } = &mut data {
                        (*char_code, *which, *key_code) = (printable, printable, printable);
                    }
                    self.dispatch_dom_event_and_apply(node, "keypress", &data);
                }
            }
        }
    }

    /// Announce a completed change of a text control once.
    fn finish_edit(&mut self, node: usize) {
        if self.edited_node == Some(node) {
            self.edited_node = None;
            self.dispatch_dom_event_and_apply(node, "change", &js::EventData::None);
        }
    }

    /// Dispatch the keyboard events produced by pressing Enter in a native
    /// form control. Returns `true` when the default submit action may run.
    pub fn dispatch_enter_for_control(&mut self, control_id: u32) -> bool {
        let Some(node_id) = self.node_id_for_control(control_id) else {
            return true;
        };
        let data = js::EventData::Keyboard {
            key: String::from("Enter"),
            code: String::from("Enter"),
            key_code: 13,
            which: 13,
            char_code: 13,
            ctrl_key: false,
            shift_key: false,
            alt_key: false,
            meta_key: false,
            repeat: false,
            is_composing: false,
        };
        let keydown_allowed = self.dispatch_dom_event_and_apply(node_id, "keydown", &data);
        self.dispatch_dom_event_and_apply(node_id, "keypress", &data);
        self.dispatch_dom_event_and_apply(node_id, "keyup", &data);
        if keydown_allowed {
            self.finish_edit(node_id);
        }
        keydown_allowed
    }

    /// Dispatch a cancelable `submit` event for the form containing `node_id`.
    pub fn dispatch_submit_for_node(&mut self, node_id: usize) -> bool {
        let Some(form_id) = self.find_form_for_node(node_id) else {
            return true;
        };
        let submitter = self.node_is_submit_button(node_id);
        if self.submission_method(form_id, node_id).eq_ignore_ascii_case("dialog") {
            self.dispatch_dom_event_and_apply(form_id, "submit", &js::EventData::DialogSubmit {
                submitter: submitter.then_some(node_id as i64),
            });
            return false;
        }
        self.dispatch_dom_event_and_apply(form_id, "submit", &js::EventData::Submit {
            submitter: submitter.then_some(node_id as i64),
        })
    }

    /// Dispatch a cancelable `submit` event for the form containing a control.
    pub fn dispatch_submit_for_control(&mut self, control_id: u32) -> bool {
        let node_id = self
            .canvas_submit_hit(control_id)
            .or_else(|| self.node_id_for_control(control_id));
        let Some(node_id) = node_id else {
            return true;
        };
        self.dispatch_submit_for_node(node_id)
    }

    fn dispatch_dom_event_and_apply(
        &mut self,
        node_id: usize,
        event_name: &str,
        data: &js::EventData,
    ) -> bool {
        let mut dom = match self.dom_val.take() {
            Some(d) => d,
            None => return true,
        };
        self.sync_native_form_controls_into_dom(&mut dom);
        let default_allowed = self
            .js_runtime
            .dispatch_event(&dom, node_id, event_name, data);
        if !self.js_runtime.mutations.is_empty() {
            self.flush_pending_mutations(&mut dom);
            self.dom_val = Some(dom);
        } else {
            self.dom_val = Some(dom);
        }
        default_allowed
    }

    fn sync_native_form_controls_into_dom(&self, dom: &mut dom::Dom) {
        for fc in &self.renderer.form_controls {
            if fc.control_id == 0 || fc.node_id >= dom.nodes.len() {
                continue;
            }

            match fc.kind {
                FormFieldKind::TextInput
                | FormFieldKind::Password
                | FormFieldKind::Number
                | FormFieldKind::Textarea => {
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let mut buf = [0u8; 8192];
                    let len = ctrl.get_text(&mut buf);
                    if let Ok(value) = core::str::from_utf8(&buf[..len as usize]) {
                        self.enter_value(dom, fc.node_id, value);
                    }
                }
                FormFieldKind::Checkbox | FormFieldKind::Radio => {
                    let ctrl = ui::Control::from_id(fc.control_id);
                    if ctrl.get_state() != 0 {
                        dom.set_attr(fc.node_id, "checked", "checked");
                    } else {
                        dom.remove_attr(fc.node_id, "checked");
                    }
                }
                FormFieldKind::Range => {
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let pct = ctrl.get_state() as f32 / 100.0;
                    let min_f: f32 = dom
                        .attr(fc.node_id, "min")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0.0);
                    let max_f: f32 = dom
                        .attr(fc.node_id, "max")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(100.0);
                    let raw = min_f + pct * (max_f - min_f);
                    let value = format_range_value(raw.min(max_f).max(min_f));
                    self.enter_value(dom, fc.node_id, &value);
                }
                FormFieldKind::Color => {
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let argb = ctrl.get_state();
                    let r = (argb >> 16) & 0xFF;
                    let g = (argb >> 8) & 0xFF;
                    let b = argb & 0xFF;
                    let mut hex = String::from("#");
                    let hex_digit = |n: u32| -> char {
                        if n < 10 {
                            (b'0' + n as u8) as char
                        } else {
                            (b'a' + (n - 10) as u8) as char
                        }
                    };
                    hex.push(hex_digit(r >> 4));
                    hex.push(hex_digit(r & 0xF));
                    hex.push(hex_digit(g >> 4));
                    hex.push(hex_digit(g & 0xF));
                    hex.push(hex_digit(b >> 4));
                    hex.push(hex_digit(b & 0xF));
                    self.enter_value(dom, fc.node_id, &hex);
                }
                _ => {}
            }
        }
    }

    /// Take over what the user entered, also for a script that assigned a
    /// value of its own before.
    fn enter_value(&self, dom: &mut dom::Dom, node_id: usize, value: &str) {
        if dom.attr(node_id, "value") == Some(value) {
            return;
        }
        self.js_runtime.value_entered(dom, node_id, value);
    }

    /// Check if a canvas click hit a form control (TextInput/Textarea).
    /// If so, focus the control and return true.
    /// Also handles `<label for="id">` clicks — focuses the associated control.
    pub fn focus_form_control_at_canvas(&mut self, canvas_ctrl_id: u32) -> bool {
        if let Some((mx, doc_y)) = self.renderer.tile_hit_coords(canvas_ctrl_id) {
            // Direct form control hit.
            if let Some(fc_id) = self.renderer.hit_test_form_at(mx, doc_y) {
                ui::Control::from_id(fc_id).focus();
                if let Some(node_id) = self
                    .renderer
                    .form_controls
                    .iter()
                    .find(|fc| fc.control_id == fc_id)
                    .map(|fc| fc.node_id)
                {
                    self.set_focused_node(Some(node_id), true);
                }
                return true;
            }

            // Label-for-control: check if we hit a <label for="..."> and focus
            // the referenced form control (HTML §4.10.4).
            if let Some(dom) = self.dom_val.as_ref() {
                if let Some(hit_node) = self.hit_test_node_document(mx, doc_y) {
                    // Walk up from hit node to find an ancestor <label>.
                    let mut cur = Some(hit_node);
                    while let Some(nid) = cur {
                        if dom.tag(nid) == Some(dom::Tag::Label) {
                            if let Some(for_id) = dom.attr(nid, "for") {
                                // Find the form control with matching id attribute.
                                if let Some(target_node) = self.find_node_by_id(for_id) {
                                    if let Some(fc) = self
                                        .renderer
                                        .form_controls
                                        .iter()
                                        .find(|fc| fc.node_id == target_node)
                                    {
                                        if fc.control_id != 0 {
                                            ui::Control::from_id(fc.control_id).focus();
                                            self.set_focused_node(Some(target_node), true);
                                            return true;
                                        }
                                    }
                                }
                            } else {
                                // Implicit label association: <label> wrapping a control.
                                // Find the first form control descendant.
                                if let Some(fc) = self.find_first_control_in_label(nid) {
                                    if fc.control_id != 0 {
                                        ui::Control::from_id(fc.control_id).focus();
                                        self.set_focused_node(Some(fc.node_id), true);
                                        return true;
                                    }
                                }
                            }
                            break;
                        }
                        cur = dom.get(nid).parent;
                    }
                }
            }
        }
        false
    }

    /// Find a DOM node by its `id` attribute.
    fn find_node_by_id(&self, id: &str) -> Option<usize> {
        let dom = self.dom_val.as_ref()?;
        for i in 0..dom.nodes.len() {
            if dom.attr(i, "id") == Some(id) {
                return Some(i);
            }
        }
        None
    }

    /// Find the first form control that is a descendant of a <label> node.
    /// Used for implicit label association (HTML §4.10.4).
    fn find_first_control_in_label(&self, label_node: usize) -> Option<&renderer::FormControl> {
        let dom = self.dom_val.as_ref()?;
        // BFS through label's children.
        let mut stack = dom.get(label_node).children.clone();
        while let Some(nid) = stack.pop() {
            if let Some(fc) = self
                .renderer
                .form_controls
                .iter()
                .find(|fc| fc.node_id == nid)
            {
                return Some(fc);
            }
            let children = &dom.get(nid).children;
            for &child in children.iter().rev() {
                stack.push(child);
            }
        }
        None
    }

    pub fn set_hovered_node(&mut self, node_id: Option<usize>) -> bool {
        if self.selector_state.hovered_node == node_id {
            return false;
        }
        self.selector_state.hovered_node = node_id;
        self.relayout();
        true
    }

    pub fn set_active_node(&mut self, node_id: Option<usize>) -> bool {
        if self.selector_state.active_node == node_id {
            return false;
        }
        self.selector_state.active_node = node_id;
        self.relayout();
        true
    }

    pub fn set_focused_node(&mut self, node_id: Option<usize>, focus_visible: bool) -> bool {
        let focus_visible_node = if focus_visible { node_id } else { None };
        if self.selector_state.focused_node == node_id
            && self.selector_state.focus_visible_node == focus_visible_node
        {
            return false;
        }
        self.selector_state.focused_node = node_id;
        self.selector_state.focus_visible_node = focus_visible_node;
        self.relayout();
        true
    }

    pub fn clear_selector_state(&mut self) -> bool {
        if self.selector_state == style::SelectorState::default() {
            return false;
        }
        self.selector_state = style::SelectorState::default();
        self.relayout();
        true
    }

    fn hit_test_node_document(&self, doc_x: i32, doc_y: i32) -> Option<usize> {
        let root = self.layout_root.as_ref()?;
        let hit = hit_test::hit_test(root, doc_x, doc_y).map(|hit| hit.node);
        // A script worker can own the document, then no text can be resolved.
        if self.dom_val.is_some() { self.mouse_target(hit) } else { hit }
    }

    /// Read the text content of a form control by its control_id.
    pub fn get_form_control_text(&self, control_id: u32) -> String {
        let ctrl = ui::Control::from_id(control_id);
        let mut buf = [0u8; 4096];
        let len = ctrl.get_text(&mut buf);
        String::from(core::str::from_utf8(&buf[..len as usize]).unwrap_or(""))
    }

    /// Set the text content of a form control by its control_id.
    pub fn set_form_control_text(&self, control_id: u32, text: &str) {
        ui::Control::from_id(control_id).set_text(text);
    }

    pub fn node_id_for_control(&self, control_id: u32) -> Option<usize> {
        self.renderer
            .form_controls
            .iter()
            .find(|fc| fc.control_id == control_id)
            .map(|fc| fc.node_id)
    }

    fn submission_method(&self, form_id: usize, node_id: usize) -> &str {
        let Some(dom) = self.dom_val.as_ref() else { return "GET" };
        if self.node_is_submit_button(node_id) {
            if let Some(method) = dom.attr(node_id, "formmethod") {
                return method;
            }
        }
        dom.attr(form_id, "method").unwrap_or("GET")
    }

    /// Find the form action URL, method, and enctype for a submit button identified by DOM node_id.
    /// Returns (action, method, enctype).
    pub fn form_action_for_node(&self, node_id: usize) -> Option<(String, String, String)> {
        let dom = self.dom_val.as_ref()?;
        let id = self.find_form_for_node(node_id)?;
        // A button may bring its own address and format.
        let own = |name: &str| dom.attr(node_id, name).filter(|value| !value.is_empty() && self.node_is_submit_button(node_id));
        let action = own("formaction").or(dom.attr(id, "action")).unwrap_or("");
        let method = self.submission_method(id, node_id);
        // No network action exists, even for a dialog form with no ancestor dialog.
        if method.eq_ignore_ascii_case("dialog") {
            return None;
        }
        let enctype = own("formenctype").or(dom.attr(id, "enctype"))
            .unwrap_or("application/x-www-form-urlencoded");
        return Some((
            String::from(action),
            method.to_ascii_uppercase(),
            String::from(enctype),
        ));
    }

    fn find_form_for_node(&self, node_id: usize) -> Option<usize> {
        let dom = self.dom_val.as_ref()?;
        Self::find_form_for_node_in_dom(dom, node_id)
    }

    fn find_form_for_node_in_dom(dom: &dom::Dom, node_id: usize) -> Option<usize> {
        if let Some(form_attr) = dom.attr(node_id, "form") {
            // An explicit association supersedes ancestry even if it is invalid.
            if form_attr.is_empty() {
                return None;
            }
            return (0..dom.nodes.len())
                .find(|&id| dom.attr(id, "id") == Some(form_attr))
                .filter(|&id| dom.tag(id) == Some(dom::Tag::Form));
        }

        let mut cur = Some(node_id);
        while let Some(id) = cur {
            if dom.tag(id) == Some(dom::Tag::Form) {
                return Some(id);
            }
            cur = dom.get(id).parent;
        }
        None
    }

    /// Collect form data for a form containing the given DOM node_id.
    /// Used for canvas-based submit hit regions.
    pub fn collect_form_data_for_node(&self, node_id: usize) -> Vec<(String, String)> {
        self.form_entries(node_id).into_iter().map(|(name, value, _)| (name, value)).collect()
    }

    /// The entries of the form this element belongs to. A file field has the
    /// name of its file as value, and its own number.
    fn form_entries(&self, node_id: usize) -> Vec<(String, String, Option<usize>)> {
        let dom = match self.dom_val.as_ref() {
            Some(d) => d,
            None => return Vec::new(),
        };

        let form_id = match Self::find_form_for_node_in_dom(dom, node_id) {
            Some(id) => id,
            None => return Vec::new(),
        };

        // A hidden input may have no layout box. Walk the document in tree
        // order (including external form owners), consulting native widgets
        // only for live edited values. Detached nodes are absent from this walk.
        let controls: BTreeMap<_, _> = self
            .renderer
            .form_controls
            .iter()
            .map(|fc| (fc.node_id, fc))
            .collect();
        let mut data = Vec::new();
        let mut files = Vec::new();
        let mut stack = alloc::vec![0];
        while let Some(id) = stack.pop() {
            let tag = dom.tag(id);
            if matches!(tag, Some(dom::Tag::Template | dom::Tag::Datalist)) {
                continue;
            }
            let children = &dom.get(id).children;
            if tag == Some(dom::Tag::Fieldset) && dom.attr(id, "disabled").is_some() {
                // Only the first legend is exempt from a fieldset's disabled state.
                if let Some(&legend) = children
                    .iter()
                    .find(|&&c| dom.tag(c) == Some(dom::Tag::Legend))
                {
                    stack.push(legend);
                }
                continue;
            }
            stack.extend(children.iter().rev().copied());
            if !matches!(
                tag,
                Some(dom::Tag::Input | dom::Tag::Button | dom::Tag::Textarea | dom::Tag::Select)
            ) {
                continue;
            }
            let name = dom.attr(id, "name").unwrap_or("");
            if name.is_empty()
                || dom.attr(id, "disabled").is_some()
                || Self::find_form_for_node_in_dom(dom, id) != Some(form_id)
            {
                continue;
            }
            let kind = dom.attr(id, "type").unwrap_or("");
            if file_input::is_file_input(dom, id) {
                files.push((data.len(), id));
                data.push((String::from(name), String::from(dom.attr(id, "value").unwrap_or(""))));
                continue;
            }
            let is_hidden = tag == Some(dom::Tag::Input) && kind.eq_ignore_ascii_case("hidden");
            let is_submitter = id == node_id
                && (tag == Some(dom::Tag::Button)
                    || (tag == Some(dom::Tag::Input) && kind.eq_ignore_ascii_case("submit")));
            if is_hidden || is_submitter {
                data.push((
                    String::from(name),
                    String::from(dom.attr(id, "value").unwrap_or("")),
                ));
                continue;
            }
            let Some(fc) = controls.get(&id) else {
                // Not on the page, for example display:none. It counts all the same.
                let value = match tag {
                    Some(dom::Tag::Button) => None,
                    Some(dom::Tag::Select) => {
                        let options = Self::select_option_nodes(dom, id);
                        options.iter().find(|&&option| dom.attr(option, "selected").is_some()).or(options.first())
                            .map(|&option| dom.attr(option, "value").map_or_else(|| String::from(dom.text_content(option).trim()), String::from))
                    }
                    Some(dom::Tag::Textarea) => Some(dom.attr(id, "value").map_or_else(|| dom.text_content(id), String::from)),
                    _ if Self::is_choice(dom, id) => dom.attr(id, "checked").map(|_| dom.attr(id, "value").unwrap_or("on").into()),
                    _ if ["submit", "button", "reset", "image"].iter().any(|own| kind.eq_ignore_ascii_case(own)) => None,
                    _ => Some(dom.attr(id, "value").unwrap_or("").into()),
                };
                data.extend(value.map(|value| (String::from(name), value)));
                continue;
            };

            match fc.kind {
                FormFieldKind::TextInput | FormFieldKind::Password | FormFieldKind::Number => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let mut buf = [0u8; 2048];
                    let len = ctrl.get_text(&mut buf);
                    let val = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
                    data.push((String::from(name), String::from(val)));
                }
                FormFieldKind::Date | FormFieldKind::Month | FormFieldKind::Week => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    // DatePicker stores packed u32: unpack to ISO date string.
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let packed = ctrl.get_state();
                    let val = format_packed_date(packed, fc.kind);
                    data.push((String::from(name), val));
                }
                FormFieldKind::Time => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let packed = ctrl.get_state();
                    let val = format_packed_time(packed);
                    data.push((String::from(name), val));
                }
                FormFieldKind::DatetimeLocal => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let packed = ctrl.get_state();
                    let date_part = format_packed_date(packed, FormFieldKind::Date);
                    let time_part = format_packed_time(packed);
                    let mut val = date_part;
                    val.push('T');
                    val.push_str(&time_part);
                    data.push((String::from(name), val));
                }
                FormFieldKind::Color => {
                    if fc.control_id == 0 {
                        let val = dom.attr(fc.node_id, "value").unwrap_or("#000000");
                        data.push((String::from(name), String::from(val)));
                        continue;
                    }
                    // ColorWell stores the color as u32 ARGB via get_state().
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let argb = ctrl.get_state();
                    let r = (argb >> 16) & 0xFF;
                    let g = (argb >> 8) & 0xFF;
                    let b = argb & 0xFF;
                    let mut hex = String::from("#");
                    let hex_digit = |n: u32| -> char {
                        if n < 10 {
                            (b'0' + n as u8) as char
                        } else {
                            (b'a' + (n - 10) as u8) as char
                        }
                    };
                    hex.push(hex_digit(r >> 4));
                    hex.push(hex_digit(r & 0xF));
                    hex.push(hex_digit(g >> 4));
                    hex.push(hex_digit(g & 0xF));
                    hex.push(hex_digit(b >> 4));
                    hex.push(hex_digit(b & 0xF));
                    data.push((String::from(name), hex));
                }
                FormFieldKind::Checkbox => {
                    if fc.control_id == 0 {
                        let checked = dom.attr(fc.node_id, "checked").is_some();
                        if checked {
                            let val = dom.attr(fc.node_id, "value").unwrap_or("on");
                            data.push((String::from(name), String::from(val)));
                        }
                        continue;
                    }
                    let ctrl = ui::Control::from_id(fc.control_id);
                    if ctrl.get_state() != 0 {
                        let val = dom.attr(fc.node_id, "value").unwrap_or("on");
                        data.push((String::from(name), String::from(val)));
                    }
                }
                FormFieldKind::Radio => {
                    if fc.control_id == 0 {
                        let checked = dom.attr(fc.node_id, "checked").is_some();
                        if checked {
                            let val = dom.attr(fc.node_id, "value").unwrap_or("");
                            data.push((String::from(name), String::from(val)));
                        }
                        continue;
                    }
                    let ctrl = ui::Control::from_id(fc.control_id);
                    if ctrl.get_state() != 0 {
                        let val = dom.attr(fc.node_id, "value").unwrap_or("");
                        data.push((String::from(name), String::from(val)));
                    }
                }
                FormFieldKind::Textarea => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let mut buf = [0u8; 8192];
                    let len = ctrl.get_text(&mut buf);
                    let val = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
                    data.push((String::from(name), String::from(val)));
                }
                FormFieldKind::Select => {
                    if fc.control_id == 0 {
                        let option_nodes = Self::select_option_nodes(dom, fc.node_id);
                        let mut selected_value = None;
                        for option_id in option_nodes {
                            if dom.attr(option_id, "selected").is_some() {
                                let txt = dom.text_content(option_id);
                                let val = dom.attr(option_id, "value").unwrap_or(txt.trim());
                                selected_value = Some(String::from(val));
                                break;
                            }
                        }
                        let val = selected_value.unwrap_or_default();
                        data.push((String::from(name), val));
                        continue;
                    }
                    // Get selected index from the native DropDown widget.
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let sel_idx = ctrl.get_state() as usize;
                    let val = self.select_option_value(dom, fc.node_id, sel_idx);
                    data.push((String::from(name), val));
                }
                FormFieldKind::Range => {
                    if fc.control_id == 0 {
                        let val = dom.attr(fc.node_id, "value").unwrap_or("50");
                        data.push((String::from(name), String::from(val)));
                        continue;
                    }
                    // Slider state is 0..100. Map back to min..max range.
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let pct = ctrl.get_state() as f32 / 100.0;
                    let min_f: f32 = dom
                        .attr(fc.node_id, "min")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0.0);
                    let max_f: f32 = dom
                        .attr(fc.node_id, "max")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(100.0);
                    let step_f: f32 = dom
                        .attr(fc.node_id, "step")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(1.0);
                    let raw = min_f + pct * (max_f - min_f);
                    let snapped = if step_f > 0.0 {
                        let steps = (raw - min_f) / step_f;
                        let rounded_steps = if steps >= 0.0 {
                            (steps + 0.5) as i32
                        } else {
                            (steps - 0.5) as i32
                        } as f32;
                        (rounded_steps * step_f + min_f).min(max_f).max(min_f)
                    } else {
                        raw
                    };
                    let val = format_range_value(snapped);
                    data.push((String::from(name), val));
                }
                _ => {}
            }
        }

        let mut entries: Vec<_> = data.into_iter().map(|(name, value)| (name, value, None)).collect();
        for (at, id) in files {
            entries[at].2 = Some(id);
        }
        entries
    }

    /// Look up the value of the nth `<option>` within a `<select>` node.
    /// Walks the DOM children (including `<optgroup>` wrappers).
    fn select_option_value(&self, dom: &dom::Dom, select_node: usize, idx: usize) -> String {
        let mut count = 0usize;
        let children = &dom.get(select_node).children;
        for &cid in children {
            if dom.tag(cid) == Some(dom::Tag::Optgroup) {
                // Optgroup label entry.
                if count == idx {
                    return String::new(); // optgroup separator has no value
                }
                count += 1;
                let group_children = &dom.get(cid).children;
                for &gcid in group_children {
                    if dom.tag(gcid) == Some(dom::Tag::Option) {
                        if count == idx {
                            let txt = dom.text_content(gcid);
                            let val = dom.attr(gcid, "value").unwrap_or(txt.trim());
                            return String::from(val);
                        }
                        count += 1;
                    }
                }
            } else if dom.tag(cid) == Some(dom::Tag::Option) {
                if count == idx {
                    let txt = dom.text_content(cid);
                    let val = dom.attr(cid, "value").unwrap_or(txt.trim());
                    return String::from(val);
                }
                count += 1;
            }
        }
        String::new()
    }

    /// Scroll the innermost vertical overflow region on the hit path. Only
    /// the topmost element participates, so a dialog shields the page below.
    pub fn scroll_overflow_at(&mut self, x: i32, y: i32, pixels: i32) -> bool {
        let Some(root) = self.layout_root.as_ref() else { return false };
        let Some(hit_test::Hit { node: hit, scrollers, .. }) = hit_test::hit_test(root, x, y) else {
            return false;
        };
        if self.mouse_target(Some(hit)).is_some_and(|hit| self.dispatch_frame_scroll(hit, x, y, pixels)) {
            return true;
        }
        let Some(root) = self.layout_root.as_ref() else { return false };
        for id in scrollers {
            let scrollable = self.resolved_styles_cache.get(id).is_some_and(|s| {
                matches!(s.overflow_y, style::OverflowVal::Auto | style::OverflowVal::Scroll)
            });
            if scrollable {
                if let Some(bx) = overflow_box(root, id) {
                    let top = bx.scroll_top.saturating_add(pixels).clamp(0, bx.scroll_limit());
                    if top != bx.scroll_top {
                        let left = bx.scroll_left;
                        self.cancel_smooth_scroll(id);
                        self.set_scroll_offsets_for_node(id, top, left);
                        self.refresh_overflow_positions();
                        return true;
                    }
                }
            }
        }
        false
    }

    // Child coordinates in the display list and control hit regions both
    // change on scroll. Rebuild them without recomputing layout or styles.
    fn refresh_overflow_positions(&mut self) {
        let Some(root) = self.layout_root.as_mut() else { return };
        Self::apply_scroll_offsets_to_layout(&self.scroll_offsets, root);
        if let Some(dom) = self.dom_val.as_ref() {
            self.js_runtime.page_width = self.page_width;
            self.js_runtime.move_geometry(root, dom, &self.resolved_styles_cache);
        }
        self.render_cached_geometry();
    }

    fn current_scroll_offsets_for_node(&self, node_id: usize) -> (i32, i32) {
        self.scroll_offsets
            .iter()
            .find(|(id, _, _)| *id == node_id)
            .map(|(_, top, left)| (*top, *left))
            .unwrap_or((0, 0))
    }

    fn node_uses_smooth_scroll(&self, node_id: usize) -> bool {
        self.resolved_styles_cache
            .get(node_id)
            .map(|style| style.scroll_behavior == style::ScrollBehaviorVal::Smooth)
            .unwrap_or(false)
    }

    fn set_scroll_offsets_for_node(&mut self, node_id: usize, top: i32, left: i32) {
        let (top, left) = (top.max(0), left.max(0));
        if self.current_scroll_offsets_for_node(node_id) == (top, left) {
            return;
        }
        self.js_runtime.record_scroll(node_id, top, left);
        if let Some(entry) = self
            .scroll_offsets
            .iter_mut()
            .find(|(id, _, _)| *id == node_id)
        {
            entry.1 = top.max(0);
            entry.2 = left.max(0);
        } else {
            self.scroll_offsets.push((node_id, top.max(0), left.max(0)));
        }
    }

    fn cancel_smooth_scroll(&mut self, node_id: usize) {
        self.smooth_scrolls
            .retain(|scroll| scroll.node_id != node_id);
    }

    fn start_or_update_smooth_scroll(&mut self, node_id: usize, target_top: i32, target_left: i32) {
        let (start_top, start_left) = self.current_scroll_offsets_for_node(node_id);
        if let Some(existing) = self
            .smooth_scrolls
            .iter_mut()
            .find(|scroll| scroll.node_id == node_id)
        {
            existing.start_top = start_top;
            existing.start_left = start_left;
            existing.target_top = target_top.max(0);
            existing.target_left = target_left.max(0);
            existing.elapsed_ms = 0;
            return;
        }
        self.smooth_scrolls.push(PendingSmoothScroll {
            node_id,
            start_top,
            start_left,
            target_top: target_top.max(0),
            target_left: target_left.max(0),
            elapsed_ms: 0,
            duration_ms: 220,
        });
    }

    /// Extract scroll offset mutations from the pending mutation list and merge
    /// them into `self.scroll_offsets`, optionally scheduling smooth scrolling.
    /// Comes after `apply_mutations`, so that new elements have their number.
    fn extract_scroll_offsets(&mut self, dom: &dom::Dom, mutations: &[js::DomMutation]) {
        #[derive(Clone, Copy)]
        struct ScrollRequest {
            node_id: i64,
            top: Option<i32>,
            left: Option<i32>,
            smooth: Option<bool>,
        }

        let mut requests: Vec<ScrollRequest> = Vec::new();
        for m in mutations {
            match m {
                js::DomMutation::SetScrollTop {
                    node_id,
                    value,
                    smooth,
                } => {
                    if let Some(req) = requests.iter_mut().find(|req| req.node_id == *node_id) {
                        req.top = Some(*value);
                        if smooth.is_some() {
                            req.smooth = *smooth;
                        }
                    } else {
                        requests.push(ScrollRequest {
                            node_id: *node_id,
                            top: Some(*value),
                            left: None,
                            smooth: *smooth,
                        });
                    }
                }
                js::DomMutation::SetScrollLeft {
                    node_id,
                    value,
                    smooth,
                } => {
                    if let Some(req) = requests.iter_mut().find(|req| req.node_id == *node_id) {
                        req.left = Some(*value);
                        if smooth.is_some() {
                            req.smooth = *smooth;
                        }
                    } else {
                        requests.push(ScrollRequest {
                            node_id: *node_id,
                            top: None,
                            left: Some(*value),
                            smooth: *smooth,
                        });
                    }
                }
                _ => {}
            }
        }

        for req in requests {
            let Some(node) = self.js_runtime.resolve_style_node(req.node_id) else { continue };
            // The page scrolls in its view, not as a box of its own.
            if node < dom.nodes.len() && matches!(dom.tag(node), Some(dom::Tag::Html | dom::Tag::Body)) {
                self.page_scroll_request = req.top.or(self.page_scroll_request);
                continue;
            }
            let (current_top, current_left) = self.current_scroll_offsets_for_node(node);
            let target_top = req.top.unwrap_or(current_top).max(0);
            let target_left = req.left.unwrap_or(current_left).max(0);
            let use_smooth = req
                .smooth
                .unwrap_or_else(|| self.node_uses_smooth_scroll(node));
            if use_smooth && (target_top != current_top || target_left != current_left) {
                self.start_or_update_smooth_scroll(node, target_top, target_left);
            } else {
                self.cancel_smooth_scroll(node);
                self.set_scroll_offsets_for_node(node, target_top, target_left);
            }
        }
    }

    /// Contents that became shorter cannot stay scrolled as far as before.
    fn limit_scroll_offsets(&mut self, root: &layout::LayoutBox) {
        let beyond: Vec<_> = self.scroll_offsets.iter().filter(|(_, top, _)| *top > 0).filter_map(|&(id, top, left)| {
            let limit = overflow_box(root, id)?.scroll_limit();
            (top > limit).then_some((id, limit, left))
        }).collect();
        for (id, top, left) in beyond {
            self.set_scroll_offsets_for_node(id, top, left);
        }
    }

    /// Recursively apply stored scroll offsets to LayoutBoxes that match node IDs.
    fn apply_scroll_offsets_to_layout(offsets: &[(usize, i32, i32)], root: &mut layout::LayoutBox) {
        let offset = |bx: &layout::LayoutBox| {
            let id = bx.node_id.filter(|_| bx.overflow_hidden)?;
            offsets.iter().find(|(node, _, _)| *node == id).map(|&(_, top, left)| (top, left))
        };
        layout::change(root, |bx| offset(bx).is_some_and(|offset| offset != (bx.scroll_top, bx.scroll_left)), |bx| {
            if let Some((top, left)) = offset(bx) {
                (bx.scroll_top, bx.scroll_left) = (top, left);
            }
        });
    }

    fn advance_smooth_scrolls(&mut self, delta_ms: u64) -> bool {
        if self.smooth_scrolls.is_empty() {
            return false;
        }

        let step_ms = delta_ms.min(u32::MAX as u64) as u32;
        let mut changed = false;
        let mut updates: Vec<(usize, i32, i32)> = Vec::new();
        for idx in (0..self.smooth_scrolls.len()).rev() {
            let scroll = &mut self.smooth_scrolls[idx];
            scroll.elapsed_ms = scroll.elapsed_ms.saturating_add(step_ms);
            let duration = scroll.duration_ms.max(1);
            let t =
                (scroll.elapsed_ms.min(duration) as i32 * 10000 / duration as i32).clamp(0, 10000);
            let eased = style::apply_timing(style::TimingFunction::EaseInOut, t);
            let top = scroll.start_top
                + (((scroll.target_top - scroll.start_top) as i64 * eased as i64) / 10000) as i32;
            let left = scroll.start_left
                + (((scroll.target_left - scroll.start_left) as i64 * eased as i64) / 10000) as i32;
            updates.push((scroll.node_id, top, left));
            changed = true;
            if scroll.elapsed_ms >= duration {
                updates.push((scroll.node_id, scroll.target_top, scroll.target_left));
                self.smooth_scrolls.swap_remove(idx);
            }
        }

        if changed {
            for (node_id, top, left) in updates {
                self.set_scroll_offsets_for_node(node_id, top, left);
            }
            self.refresh_overflow_positions();
        }
        changed
    }

    /// The content of an inline element has no box around it that could carry
    /// its opacity. The layout hands it to each part.
    fn shares_its_line(&self, dom: &dom::Dom, id: usize) -> bool {
        self.resolved_styles_cache.get(id).is_some_and(|style| style.display == style::Display::Inline)
            && dom.nodes.get(id).is_some_and(|node| !node.children.is_empty())
    }

    fn classify_pending_mutations(&self, dom: &dom::Dom) -> MutationImpact {
        let mut impact = MutationImpact::None;
        for m in &self.js_runtime.mutations {
            match m {
                js::DomMutation::SetCookie { .. }
                | js::DomMutation::FormSubmit { .. }
                | js::DomMutation::ChooseFiles { .. }
                | js::DomMutation::FormReset { .. } => {}
                js::DomMutation::SetScrollTop { .. } | js::DomMutation::SetScrollLeft { .. } => {
                    if impact == MutationImpact::None {
                        impact = MutationImpact::Paint;
                    }
                }
                js::DomMutation::SetStyleProperty { node_id, property, value } => {
                    // The document canvas can extend beyond the element's box.
                    // Recompute the propagated color instead of repainting only
                    // the body's occupied tile range.
                    if matches!(property.as_str(), "background" | "background-color")
                        && self.js_runtime.resolve_style_node(*node_id)
                            .filter(|&id| id < dom.nodes.len())
                            .is_some_and(|id| matches!(dom.tag(id), Some(dom::Tag::Html | dom::Tag::Body)))
                    {
                        return MutationImpact::LayoutRestyle;
                    }
                    // Removal may expose an inherited or stylesheet value.
                    if value.trim().is_empty() {
                        return MutationImpact::LayoutRestyle;
                    }
                    if property == "opacity" && self.js_runtime.resolve_style_node(*node_id).is_some_and(|id| self.shares_its_line(dom, id)) {
                        return MutationImpact::LayoutRestyle;
                    }
                    if Self::style_property_is_paint_only(property) {
                        if impact == MutationImpact::None {
                            impact = MutationImpact::Paint;
                        }
                    } else if Self::style_property_can_reuse_cached_styles(property) {
                        impact = MutationImpact::LayoutReuseStyles;
                    } else {
                        return MutationImpact::LayoutRestyle;
                    }
                }
                js::DomMutation::SetAttribute { name, .. }
                | js::DomMutation::RemoveAttribute { name, .. } => {
                    if self.mutation_is_form_state_attribute(m) {
                        if impact == MutationImpact::None {
                            impact = MutationImpact::Paint;
                        }
                        continue;
                    }
                    impact = if self.attribute_change_requires_style_recalc(name) {
                        MutationImpact::LayoutRestyle
                    } else {
                        MutationImpact::LayoutReuseStyles
                    };
                    if impact == MutationImpact::LayoutRestyle {
                        return impact;
                    }
                }
                _ => return MutationImpact::LayoutRestyle,
            }
        }
        impact
    }

    fn mutation_is_form_state_attribute(&self, mutation: &js::DomMutation) -> bool {
        let Some(dom) = self.dom_val.as_ref() else {
            return false;
        };
        let (node_id, name) = match mutation {
            js::DomMutation::SetAttribute { node_id, name, .. }
            | js::DomMutation::RemoveAttribute { node_id, name } => (*node_id, name.as_str()),
            _ => return false,
        };
        let Ok(node_id) = usize::try_from(node_id) else {
            return false;
        };
        if node_id >= dom.nodes.len() {
            return false;
        }

        let attr = name.trim().to_ascii_lowercase();
        match attr.as_str() {
            "value" => matches!(dom.tag(node_id), Some(dom::Tag::Input | dom::Tag::Textarea)),
            "checked" => dom.tag(node_id) == Some(dom::Tag::Input),
            "selected" => dom.tag(node_id) == Some(dom::Tag::Option),
            _ => false,
        }
    }

    fn attribute_change_requires_style_recalc(&self, name: &str) -> bool {
        let n = name.trim().to_ascii_lowercase();
        // The inline `style` attribute always rewrites computed style.
        // Private marks stand for states that selectors ask for.
        if n == "style" || n.starts_with('\0') {
            return true;
        }
        // Attributes consulted directly by style resolution — UA overrides
        // (`[hidden]`, `<input type=hidden>`, `<dialog open>`), presentational
        // hints (`align`), and the backing state read while matching structural
        // / form pseudo-classes (`:disabled`, `:required`, …).  These affect the
        // computed style regardless of whether an author selector names them, so
        // they always force a restyle.  Kept deliberately over-inclusive: an
        // unnecessary restyle is cheap, a missed one is a correctness bug.
        if attr_is_style_affecting(&n) {
            return true;
        }
        // Otherwise only attributes that some *active* selector keys on can
        // change styling.  This is the common framework case — toggling
        // `data-*` / `aria-*` that no rule references skips the restyle.  Until
        // the stylesheets are prepared we cannot know, so stay conservative.
        match self.prepared_stylesheets.as_ref() {
            Some(prepared) => prepared.attribute_can_affect_style(&n),
            None => true,
        }
    }

    /// Rebuild the CSS rule indexes only when a mutation can change the
    /// stylesheet text or its place in document order. Mutating a class or
    /// inline declaration changes matching, not the set of available rules.
    fn mutations_may_change_stylesheets(mutations: &[js::DomMutation]) -> bool {
        use js::DomMutation::*;
        mutations.iter().any(|mutation| {
            if let SetAttribute { name, .. } | RemoveAttribute { name, .. } = mutation {
                return ["media", "rel", "disabled"].iter().any(|known| name.eq_ignore_ascii_case(known));
            }
            matches!(
                mutation,
                StyleSheetChanged
                    | SetTextContent { .. }
                    | SetInnerHTML { .. }
                    | SetOuterHTML { .. }
                    | AppendChild { .. }
                    | InsertBefore { .. }
                    | ReplaceChild { .. }
                    | RemoveChild { .. }
                    | RemoveNode { .. }
            )
        })
    }

    fn can_reuse_cached_styles_for_mutations(
        &self,
        dom: &dom::Dom,
        mutations: &[js::DomMutation],
    ) -> bool {
        if self.resolved_styles_cache.len() != dom.nodes.len()
            || self.resolved_pseudo_styles.before.len() != dom.nodes.len()
            || self.resolved_pseudo_styles.after.len() != dom.nodes.len()
        {
            return false;
        }
        mutations.iter().all(|m| match m {
            js::DomMutation::RemoveNode { .. } => true,
            js::DomMutation::SetStyleProperty { property, .. } => {
                Self::style_property_can_reuse_cached_styles(property)
            }
            js::DomMutation::SetAttribute { name, .. }
            | js::DomMutation::RemoveAttribute { name, .. } => {
                !self.attribute_change_requires_style_recalc(name)
            }
            _ => false,
        })
    }

    fn style_property_can_reuse_cached_styles(property: &str) -> bool {
        matches!(
            property.trim().to_ascii_lowercase().as_str(),
            "display"
                | "width"
                | "height"
                | "min-width"
                | "max-width"
                | "min-height"
                | "max-height"
                | "margin"
                | "margin-top"
                | "margin-right"
                | "margin-bottom"
                | "margin-left"
                | "padding"
                | "padding-top"
                | "padding-right"
                | "padding-bottom"
                | "padding-left"
                | "border"
                | "border-top"
                | "border-right"
                | "border-bottom"
                | "border-left"
                | "border-width"
                | "border-style"
                | "border-radius"
                | "border-top-width"
                | "border-right-width"
                | "border-bottom-width"
                | "border-left-width"
                | "border-top-style"
                | "border-right-style"
                | "border-bottom-style"
                | "border-left-style"
                | "box-sizing"
                | "overflow"
                | "overflow-x"
                | "overflow-y"
                | "position"
                | "top"
                | "right"
                | "bottom"
                | "left"
                | "z-index"
                | "float"
                | "clear"
                | "flex"
                | "flex-grow"
                | "flex-shrink"
                | "flex-basis"
                | "flex-direction"
                | "flex-wrap"
                | "justify-content"
                | "align-items"
                | "align-self"
                | "align-content"
                | "order"
                | "grid-gap"
                | "grid-row-gap"
                | "grid-column-gap"
                | "gap"
                | "row-gap"
                | "column-gap"
                | "grid-template"
                | "grid-template-rows"
                | "grid-template-columns"
                | "grid-template-areas"
        )
    }

    fn style_property_is_paint_only(property: &str) -> bool {
        // Visibility is inherited. Restyle the subtree so descendants and
        // their hit regions follow the parent while explicit overrides survive.
        matches!(
            property.trim().to_ascii_lowercase().as_str(),
            "color"
                | "background"
                | "background-color"
                | "opacity"
                | "border-color"
                | "border-top-color"
                | "border-right-color"
                | "border-bottom-color"
                | "border-left-color"
                | "outline-color"
                | "text-decoration-color"
        )
    }

    fn parse_opacity_value(value: &str) -> Option<i32> {
        let s = value.trim();
        if s.is_empty() {
            return None;
        }
        if let Some(percent) = s.strip_suffix('%') {
            let p = percent.trim().parse::<i32>().ok()?;
            return Some(((p * 255) / 100).clamp(0, 255));
        }
        let f = s.parse::<f32>().ok()?;
        Some((f.clamp(0.0, 1.0) * 255.0) as i32)
    }

    fn apply_paint_only_mutation_to_layout(mutation: &js::DomMutation, root: &mut LayoutBox) {
        let js::DomMutation::SetStyleProperty {
            node_id,
            property,
            value,
        } = mutation
        else {
            return;
        };

        layout::change(root, |bx| bx.node_id == Some(*node_id as usize), |bx| {
            match property.trim().to_ascii_lowercase().as_str() {
                "color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.color = c;
                    }
                }
                "background" | "background-color" => {
                    if value.trim().eq_ignore_ascii_case("transparent") {
                        bx.bg_color = 0;
                    } else if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.bg_color = c;
                    }
                }
                "opacity" => {
                    if let Some(opacity) = Self::parse_opacity_value(value) {
                        bx.opacity = opacity;
                    }
                }
                "border-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.border_color = c;
                        bx.border_top_color = c;
                        bx.border_right_color = c;
                        bx.border_bottom_color = c;
                        bx.border_left_color = c;
                    }
                }
                "border-top-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.border_top_color = c;
                    }
                }
                "border-right-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.border_right_color = c;
                    }
                }
                "border-bottom-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.border_bottom_color = c;
                    }
                }
                "border-left-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.border_left_color = c;
                    }
                }
                "outline-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.effects.outline_color = c;
                    }
                }
                "text-decoration-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.text_decoration_color = c;
                    }
                }
                _ => {}
            }
        });
    }

    fn apply_paint_only_mutations_to_layout(mutations: &[js::DomMutation], root: &mut LayoutBox) {
        for mutation in mutations {
            Self::apply_paint_only_mutation_to_layout(mutation, root);
        }
    }

    fn select_node_for_option(dom: &dom::Dom, option_id: usize) -> Option<usize> {
        let parent = dom.get(option_id).parent?;
        if dom.tag(parent) == Some(dom::Tag::Select) {
            return Some(parent);
        }
        if dom.tag(parent) == Some(dom::Tag::Optgroup) {
            let grandparent = dom.get(parent).parent?;
            if dom.tag(grandparent) == Some(dom::Tag::Select) {
                return Some(grandparent);
            }
        }
        None
    }

    fn selected_index_for_select(dom: &dom::Dom, select_id: usize) -> i32 {
        let mut selected_idx = -1;
        let mut opt_count = 0i32;
        let mut first_enabled_idx = -1;
        let children = dom.get(select_id).children.clone();
        for cid in children {
            if dom.tag(cid) == Some(dom::Tag::Optgroup) {
                opt_count += 1;
                let group_children = dom.get(cid).children.clone();
                for gcid in group_children {
                    if dom.tag(gcid) != Some(dom::Tag::Option) {
                        continue;
                    }
                    if dom.attr(gcid, "disabled").is_none() && first_enabled_idx < 0 {
                        first_enabled_idx = opt_count;
                    }
                    if dom.attr(gcid, "selected").is_some() && selected_idx < 0 {
                        selected_idx = opt_count;
                    }
                    opt_count += 1;
                }
            } else if dom.tag(cid) == Some(dom::Tag::Option) {
                if dom.attr(cid, "disabled").is_none() && first_enabled_idx < 0 {
                    first_enabled_idx = opt_count;
                }
                if dom.attr(cid, "selected").is_some() && selected_idx < 0 {
                    selected_idx = opt_count;
                }
                opt_count += 1;
            }
        }
        if selected_idx >= 0 {
            selected_idx
        } else if first_enabled_idx >= 0 {
            first_enabled_idx
        } else {
            0
        }
    }

    fn apply_form_state_mutation_to_layout(
        dom: &dom::Dom,
        mutation: &js::DomMutation,
        root: &mut LayoutBox,
    ) {
        let (node_id, name) = match mutation {
            js::DomMutation::SetAttribute { node_id, name, .. }
            | js::DomMutation::RemoveAttribute { node_id, name } => (*node_id, name.as_str()),
            _ => return,
        };
        let Ok(node_id) = usize::try_from(node_id) else {
            return;
        };
        if node_id >= dom.nodes.len() {
            return;
        }

        let attr = name.trim().to_ascii_lowercase();
        let select_update = if attr == "selected" && dom.tag(node_id) == Some(dom::Tag::Option) {
            Self::select_node_for_option(dom, node_id)
                .map(|select_id| (select_id, Self::selected_index_for_select(dom, select_id)))
        } else {
            None
        };
        let select = select_update.map(|(select_id, _)| select_id);
        layout::change(root, |bx| bx.node_id.is_some_and(|id| id == node_id || Some(id) == select),
            |bx| Self::apply_form_state_to_layout_box(dom, node_id, attr.as_str(), select_update, bx));
    }

    fn apply_form_state_to_layout_box(
        dom: &dom::Dom,
        node_id: usize,
        attr: &str,
        select_update: Option<(usize, i32)>,
        bx: &mut LayoutBox,
    ) {
        if bx.node_id == Some(node_id) {
            match attr {
                "value" => {
                    bx.form.value = dom.attr(node_id, "value").map(String::from);
                    if matches!(
                        bx.form_field,
                        Some(
                            FormFieldKind::TextInput
                                | FormFieldKind::Password
                                | FormFieldKind::Number
                                | FormFieldKind::File
                        )
                    ) {
                        bx.text = bx.form.value.clone();
                    }
                }
                "checked" => {
                    if matches!(
                        bx.form_field,
                        Some(FormFieldKind::Checkbox | FormFieldKind::Radio)
                    ) {
                        bx.form.checked = dom.attr(node_id, "checked").is_some();
                    }
                }
                _ => {}
            }
        }

        if let Some((select_id, selected_idx)) = select_update {
            if bx.node_id == Some(select_id) && bx.form_field == Some(FormFieldKind::Select) {
                bx.form.selected_index = selected_idx;
                if let Some(options) = bx.form.options.as_ref() {
                    bx.text = options
                        .split('|')
                        .nth(selected_idx.max(0) as usize)
                        .map(String::from);
                }
            }
        }
    }

    fn apply_form_state_mutations_to_layout(
        dom: &dom::Dom,
        mutations: &[js::DomMutation],
        root: &mut LayoutBox,
    ) {
        for mutation in mutations {
            Self::apply_form_state_mutation_to_layout(dom, mutation, root);
        }
    }

    fn form_state_visual_node_id(dom: &dom::Dom, mutation: &js::DomMutation) -> Option<usize> {
        match mutation {
            js::DomMutation::SetAttribute { node_id, name, .. }
            | js::DomMutation::RemoveAttribute { node_id, name } => {
                let node_id = usize::try_from(*node_id).ok()?;
                if node_id >= dom.nodes.len() {
                    return None;
                }
                if name.eq_ignore_ascii_case("selected")
                    && dom.tag(node_id) == Some(dom::Tag::Option)
                {
                    Self::select_node_for_option(dom, node_id).or(Some(node_id))
                } else {
                    Some(node_id)
                }
            }
            _ => None,
        }
    }

    fn paint_mutation_visual_node_id(dom: &dom::Dom, mutation: &js::DomMutation) -> Option<usize> {
        match mutation {
            js::DomMutation::SetScrollTop { node_id, .. }
            | js::DomMutation::SetScrollLeft { node_id, .. } => usize::try_from(*node_id).ok(),
            js::DomMutation::SetStyleProperty { node_id, .. } => usize::try_from(*node_id).ok(),
            js::DomMutation::SetAttribute { .. } | js::DomMutation::RemoveAttribute { .. } => {
                Self::form_state_visual_node_id(dom, mutation)
            }
            _ => None,
        }
    }

    fn y_range_intersects_viewport(&self, y: i32, h: i32) -> bool {
        let viewport_top = self.scroll_state_y();
        let viewport_bottom = viewport_top + self.viewport_height.max(1) as i32;
        let margin = (self.viewport_height.max(1) as i32 / 4).clamp(96, 384);
        let y0 = y;
        let y1 = y.saturating_add(h.max(1));
        y0 < viewport_bottom + margin && y1 > viewport_top - margin
    }

    fn paint_mutation_y_range(
        &self,
        dom: &dom::Dom,
        mutations: &[js::DomMutation],
    ) -> Option<(i32, i32)> {
        let mut y0 = i32::MAX;
        let mut y1 = i32::MIN;
        for mutation in mutations {
            let node_id = Self::paint_mutation_visual_node_id(dom, mutation)?;
            let (_, y, _, h) = self.node_bounds(node_id)?;
            y0 = y0.min(y);
            y1 = y1.max(y.saturating_add(h.max(1)));
        }
        if y0 == i32::MAX || y1 <= y0 {
            None
        } else {
            Some((y0, y1 - y0))
        }
    }

    fn refresh_paint_mutation_tiles(
        &mut self,
        dom: &dom::Dom,
        mutations: &[js::DomMutation],
    ) -> bool {
        let Some((y, h)) = self.paint_mutation_y_range(dom, mutations) else {
            return false;
        };
        let Some(root) = self.layout_root.as_ref() else {
            return false;
        };
        self.renderer.refresh_paint_y_range(root, y, h);
        if self.y_range_intersects_viewport(y, h) {
            self.pending_tiles = true;
        }
        true
    }

    fn mutation_target_node_id(mutation: &js::DomMutation) -> Option<usize> {
        match mutation {
            js::DomMutation::SetAttribute { node_id, .. }
            | js::DomMutation::RemoveAttribute { node_id, .. }
            | js::DomMutation::SetTextContent { node_id, .. }
            | js::DomMutation::SetInnerHTML { node_id, .. }
            | js::DomMutation::SetOuterHTML { node_id, .. }
            | js::DomMutation::SetStyleProperty { node_id, .. }
            | js::DomMutation::RemoveNode { node_id } => usize::try_from(*node_id).ok(),
            js::DomMutation::SetScrollTop { node_id, .. }
            | js::DomMutation::SetScrollLeft { node_id, .. } => usize::try_from(*node_id).ok(),
            _ => None,
        }
    }

    fn mutation_allows_incremental_layout(mutation: &js::DomMutation) -> bool {
        matches!(
            mutation,
            js::DomMutation::SetAttribute { .. }
                | js::DomMutation::RemoveAttribute { .. }
                | js::DomMutation::SetTextContent { .. }
                | js::DomMutation::SetStyleProperty { .. }
                | js::DomMutation::SetInnerHTML { .. }
                | js::DomMutation::SetOuterHTML { .. }
                | js::DomMutation::RemoveNode { .. }
        )
    }

    fn mutation_requires_parent_rebuild(mutation: &js::DomMutation) -> bool {
        matches!(
            mutation,
            js::DomMutation::SetInnerHTML { .. }
            | js::DomMutation::SetOuterHTML { .. }
            | js::DomMutation::RemoveNode { .. }
        )
    }

    fn node_supports_incremental_layout(style: &style::ComputedStyle) -> bool {
        style.float == FloatVal::None
            && !matches!(style.position, Position::Absolute | Position::Fixed)
            && matches!(
                style.display,
                Display::Block
                    | Display::FlowRoot
                    | Display::Flex
                    | Display::InlineFlex
                    | Display::Grid
                    | Display::InlineGrid
                    | Display::ListItem
            )
    }

    fn nearest_incremental_reflow_candidate(
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        node_id: usize,
    ) -> Option<(usize, usize)> {
        if node_id >= dom.nodes.len() {
            return None;
        }
        let mut cur = Some(node_id);
        while let Some(id) = cur {
            if id < styles.len() && Self::node_supports_incremental_layout(&styles[id]) {
                let parent = dom.nodes.get(id).and_then(|n| n.parent)?;
                if Self::parent_supports_incremental_child_reflow(dom, styles, parent) {
                    return Some((id, parent));
                }
            }
            cur = dom.nodes.get(id).and_then(|n| n.parent);
        }
        None
    }

    fn build_incremental_relayout_plan(
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        mutations: &[js::DomMutation],
    ) -> Option<IncrementalRelayoutPlan> {
        // Every target looks at all children of its parent. After many
        // changes a pass over the page, which keeps what is unchanged, is
        // cheaper. Boxes in a shadow tree do not follow the document's order.
        if mutations.len() > 64 || (0..dom.nodes.len()).any(|id| dom.is_shadow_root(id)) {
            return None;
        }
        let mut single_target = None;
        let mut single_parent = None;
        let mut target_nodes = Vec::new();
        let mut rebuild_parent_children = false;

        for mutation in mutations {
            if !Self::mutation_allows_incremental_layout(mutation) {
                return None;
            }
            let node_id = Self::mutation_target_node_id(mutation)?;
            let (candidate, parent) =
                Self::nearest_incremental_reflow_candidate(dom, styles, node_id)?;
            match (single_target, single_parent) {
                (Some(existing_target), Some(existing_parent))
                    if existing_target != candidate || existing_parent != parent =>
                {
                    if existing_parent != parent {
                        return None;
                    }
                }
                (None, None) => {
                    single_target = Some(candidate);
                    single_parent = Some(parent);
                }
                _ => {}
            }
            if !target_nodes.contains(&candidate) {
                target_nodes.push(candidate);
            }
            if Self::mutation_requires_parent_rebuild(mutation) {
                rebuild_parent_children = true;
            }
        }

        Some(IncrementalRelayoutPlan {
            parent_node: single_parent?,
            target_nodes,
            rebuild_parent_children,
        })
    }

    fn parent_supports_incremental_child_reflow(
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        parent_node: usize,
    ) -> bool {
        if parent_node >= styles.len() {
            return false;
        }
        let parent_style = &styles[parent_node];
        if !matches!(
            parent_style.display,
            Display::Block | Display::FlowRoot | Display::ListItem
        ) {
            return false;
        }
        dom.get(parent_node).children.iter().all(|&child| {
            if child >= styles.len() {
                return false;
            }
            let st = &styles[child];
            st.display == Display::None
                || (Self::node_supports_incremental_layout(st) && st.display != Display::Contents)
        })
    }

    // A block rebuild only knows the parent dimensions. Fixed descendants
    // need the viewport alignment pass from a page layout, even when their
    // wrapper is in flow. Inspect the new boxes since a mutation may have
    // just inserted the overlay and subtree flags have not been computed yet.
    fn needs_viewport_alignment(bx: &LayoutBox) -> bool {
        bx.is_fixed || bx.children.iter().any(Self::needs_viewport_alignment)
    }

    // The local reflow path assumes the previous layout child participates
    // in block flow and the structural rebuild only iterates DOM children.
    // Generated boxes break both assumptions. Let the normal block pass
    // position them, even if a class change just removed the pseudo style.
    fn needs_generated_child_layout(
        parent: &LayoutBox,
        id: usize,
        pseudo: &style::PseudoStyles,
    ) -> bool {
        pseudo.before.get(id).is_some_and(Option::is_some)
            || pseudo.after.get(id).is_some_and(Option::is_some)
            || parent.children.iter().any(|b| b.is_out_of_flow || b.is_fixed)
    }

    fn reflow_target_child_in_parent(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        parent_box: &mut LayoutBox,
        parent_node: usize,
        target_node: usize,
    ) -> bool {
        if Self::needs_generated_child_layout(parent_box, parent_node, pseudo_styles)
            || !Self::parent_supports_incremental_child_reflow(dom, styles, parent_node)
        {
            return false;
        }

        let Some(target_index) = parent_box
            .children
            .iter()
            .position(|child| child.node_id == Some(target_node))
        else {
            return false;
        };

        let content_width = parent_box.width
            - parent_box.padding.left
            - parent_box.padding.right
            - parent_box.border_left_width
            - parent_box.border_right_width;
        if content_width <= 0 {
            return false;
        }

        let old_child = &parent_box.children[target_index];
        let old_flow_extent = old_child.y + old_child.height + old_child.margin.bottom;
        let mut new_child = layout::block::build_block(
            dom,
            styles,
            pseudo_styles,
            target_node,
            content_width,
            &self.images,
            self.page_width,
            parent_box.height,
        );
        if Self::needs_viewport_alignment(&new_child) {
            return false;
        }
        if !self.scroll_offsets.is_empty() {
            Self::apply_scroll_offsets_to_layout(&self.scroll_offsets, &mut new_child);
        }

        let parent_style = &styles[parent_node];
        let base_x = parent_box.border_left_width + parent_box.padding.left;
        new_child.x = base_x + new_child.margin.left;
        let total_child_w = new_child.width + new_child.margin.left + new_child.margin.right;
        if parent_style.text_align == TextAlignVal::Center {
            if total_child_w < content_width {
                new_child.x = base_x + (content_width - total_child_w) / 2;
            }
        } else if parent_style.text_align == TextAlignVal::Right {
            if total_child_w < content_width {
                new_child.x = base_x + content_width - total_child_w;
            }
        }

        new_child.y = if target_index == 0 {
            parent_box.border_top_width + parent_box.padding.top + new_child.margin.top
        } else {
            let prev = &parent_box.children[target_index - 1];
            let collapsed = core::cmp::max(prev.margin.bottom, new_child.margin.top);
            prev.y + prev.height + collapsed
        };

        let new_flow_extent = new_child.y + new_child.height + new_child.margin.bottom;
        let delta = new_flow_extent - old_flow_extent;
        parent_box.children[target_index] = new_child;

        if delta != 0 {
            for sibling in parent_box.children.iter_mut().skip(target_index + 1) {
                if sibling.is_fixed || sibling.is_out_of_flow {
                    continue;
                }
                sibling.y += delta;
            }
            parent_box.height = (parent_box.height + delta).max(1);
        }

        true
    }

    fn reflow_target_children_in_parent(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        parent_box: &mut LayoutBox,
        parent_node: usize,
        target_nodes: &[usize],
    ) -> bool {
        if target_nodes.is_empty()
            || !Self::parent_supports_incremental_child_reflow(dom, styles, parent_node)
        {
            return false;
        }

        let mut targets: Vec<(usize, usize)> = Vec::new();
        for &target_node in target_nodes {
            let Some(index) = parent_box
                .children
                .iter()
                .position(|child| child.node_id == Some(target_node))
            else {
                return false;
            };
            targets.push((index, target_node));
        }
        targets.sort_by_key(|(index, _)| *index);

        let mut changed = false;
        for (_, target_node) in targets {
            if self.reflow_target_child_in_parent(
                dom,
                styles,
                pseudo_styles,
                parent_box,
                parent_node,
                target_node,
            ) {
                changed = true;
            } else {
                return false;
            }
        }
        changed
    }

    fn relayout_child_box_in_parent(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        parent_box: &LayoutBox,
        parent_node: usize,
        child_node: usize,
        prev_sibling: Option<&LayoutBox>,
    ) -> Option<LayoutBox> {
        if child_node >= styles.len() {
            return None;
        }
        let child_style = &styles[child_node];
        if matches!(child_style.display, Display::None | Display::Contents) {
            return None;
        }

        let content_width = parent_box.width
            - parent_box.padding.left
            - parent_box.padding.right
            - parent_box.border_left_width
            - parent_box.border_right_width;
        if content_width <= 0 {
            return None;
        }

        let mut child = layout::block::build_block(
            dom,
            styles,
            pseudo_styles,
            child_node,
            content_width,
            &self.images,
            self.page_width,
            parent_box.height,
        );
        if !self.scroll_offsets.is_empty() {
            Self::apply_scroll_offsets_to_layout(&self.scroll_offsets, &mut child);
        }

        let parent_style = &styles[parent_node];
        let base_x = parent_box.border_left_width + parent_box.padding.left;
        child.x = base_x + child.margin.left;
        let total_child_w = child.width + child.margin.left + child.margin.right;
        if parent_style.text_align == TextAlignVal::Center {
            if total_child_w < content_width {
                child.x = base_x + (content_width - total_child_w) / 2;
            }
        } else if parent_style.text_align == TextAlignVal::Right {
            if total_child_w < content_width {
                child.x = base_x + content_width - total_child_w;
            }
        }

        child.y = if let Some(prev) = prev_sibling {
            let collapsed = core::cmp::max(prev.margin.bottom, child.margin.top);
            prev.y + prev.height + collapsed
        } else {
            parent_box.border_top_width + parent_box.padding.top + child.margin.top
        };

        Some(child)
    }

    fn rebuild_parent_children_in_place(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        parent_box: &mut LayoutBox,
        parent_node: usize,
    ) -> bool {
        if Self::needs_generated_child_layout(parent_box, parent_node, pseudo_styles)
            || !Self::parent_supports_incremental_child_reflow(dom, styles, parent_node)
        {
            return false;
        }

        let old_children_bottom = parent_box
            .children
            .last()
            .map(|child| child.y + child.height + child.margin.bottom)
            .unwrap_or(parent_box.border_top_width + parent_box.padding.top);
        let min_tail = parent_box.border_bottom_width + parent_box.padding.bottom;
        let noncontent_tail = (parent_box.height - old_children_bottom).max(min_tail);

        let mut new_children = Vec::new();
        for &child_node in &dom.get(parent_node).children {
            let prev = new_children.last();
            if let Some(child) = self.relayout_child_box_in_parent(
                dom,
                styles,
                pseudo_styles,
                parent_box,
                parent_node,
                child_node,
                prev,
            ) {
                if Self::needs_viewport_alignment(&child) {
                    return false;
                }
                new_children.push(child);
            }
        }

        let new_children_bottom = new_children
            .last()
            .map(|child| child.y + child.height + child.margin.bottom)
            .unwrap_or(parent_box.border_top_width + parent_box.padding.top);
        parent_box.children = new_children.into();
        parent_box.height = (new_children_bottom + noncontent_tail).max(1);
        true
    }

    fn apply_incremental_layout_for_node_in_box(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        bx: &mut LayoutBox,
        target_node: usize,
    ) -> bool {
        let target_parent = dom.nodes.get(target_node).and_then(|n| n.parent);
        if let Some(parent_node) = target_parent {
            if bx.node_id == Some(parent_node)
                && self.reflow_target_child_in_parent(
                    dom,
                    styles,
                    pseudo_styles,
                    bx,
                    parent_node,
                    target_node,
                )
            {
                return true;
            }
        }

        for child in &mut bx.children {
            if self.apply_incremental_layout_for_node_in_box(
                dom,
                styles,
                pseudo_styles,
                child,
                target_node,
            ) {
                return true;
            }
        }
        false
    }

    fn apply_incremental_layout_for_targets_in_box(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        bx: &mut LayoutBox,
        parent_node: usize,
        target_nodes: &[usize],
        rebuild_parent_children: bool,
    ) -> bool {
        if bx.node_id == Some(parent_node) {
            if rebuild_parent_children
                && self.rebuild_parent_children_in_place(
                    dom,
                    styles,
                    pseudo_styles,
                    bx,
                    parent_node,
                )
            {
                return true;
            }
            if self.reflow_target_children_in_parent(
                dom,
                styles,
                pseudo_styles,
                bx,
                parent_node,
                target_nodes,
            ) {
                return true;
            }
        }

        for child in &mut bx.children {
            if self.apply_incremental_layout_for_targets_in_box(
                dom,
                styles,
                pseudo_styles,
                child,
                parent_node,
                target_nodes,
                rebuild_parent_children,
            ) {
                return true;
            }
        }
        false
    }

    fn apply_incremental_layout_for_node(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        target_node: usize,
    ) -> bool {
        let Some(mut root) = self.layout_root.take() else {
            return false;
        };

        if !self.apply_incremental_layout_for_node_in_box(
            dom,
            styles,
            pseudo_styles,
            &mut root,
            target_node,
        ) {
            self.layout_root = Some(root);
            return false;
        }

        layout::compute_subtree_bottom(&mut root, None);
        let height = document_height(dom, styles, &root, self.viewport_height);
        if self.available_page_width(dom, styles, height) != self.page_width {
            // A gutter change invalidates every line, not just this subtree.
            self.layout_root = Some(root);
            return false;
        }
        self.paint_width = document_paint_width(dom, styles, &root, self.page_width);
        self.total_height_val = normalize_document_height(height, self.viewport_height);
        self.layout_root = Some(root);
        self.refresh_render_surface_for_layout(dom, styles);
        true
    }

    fn apply_incremental_relayout_plan(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        plan: &IncrementalRelayoutPlan,
    ) -> bool {
        let Some(mut root) = self.layout_root.take() else {
            return false;
        };

        if !self.apply_incremental_layout_for_targets_in_box(
            dom,
            styles,
            pseudo_styles,
            &mut root,
            plan.parent_node,
            &plan.target_nodes,
            plan.rebuild_parent_children,
        ) {
            self.layout_root = Some(root);
            return false;
        }

        layout::compute_subtree_bottom(&mut root, None);
        let height = document_height(dom, styles, &root, self.viewport_height);
        if self.available_page_width(dom, styles, height) != self.page_width {
            // A gutter change invalidates every line, not just this subtree.
            self.layout_root = Some(root);
            return false;
        }
        self.paint_width = document_paint_width(dom, styles, &root, self.page_width);
        self.total_height_val = normalize_document_height(height, self.viewport_height);
        self.layout_root = Some(root);
        self.refresh_render_surface_for_layout(dom, styles);
        true
    }

    fn refresh_render_surface_for_layout(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
    ) {
        let bg_color = resolve_root_background_color(dom, styles, self.base_background);
        if !self.headless {
            self.color_page(bg_color);
        }
        self.bg_color_cached = bg_color;
        let doc_w = self.paint_width.max(1) as u32;
        let doc_h = (self.total_height_val as u32).max(1);
        if !self.headless {
            self.content_view.set_size(doc_w, doc_h);
        }

        let Some(root) = self.layout_root.as_ref() else {
            return;
        };

        // A local subtree replacement may have moved following siblings.
        let mut altered = self.altered_nodes();
        // Only animations put other values on top of the cached ones.
        let known = self.since_cascade().filter(|_| {
            !altered.is_empty() || core::ptr::eq(styles, self.resolved_styles_cache.as_slice())
        });
        altered.extend_from_slice(known.unwrap_or_default());
        let basis = js::StyleBasis::new(&self.style_reuse, known.is_some(), altered);
        self.js_runtime.page_width = self.page_width;
        self.js_runtime.update_geometry(root, dom, styles, basis, self.style_reuse.variables(), &self.resolved_pseudo_styles, self.prepared_stylesheets.clone());

        #[cfg(feature = "host")]
        if libjs::debug_flag!("SURF_DEBUG_RENDER_REFRESH") {
            eprintln!(
                "[libwebview] refresh render surface: doc={}x{} root_h={}",
                doc_w, doc_h, root.height
            );
        }

        self.render_cached_geometry();
    }

    fn render_cached_geometry(&mut self) {
        let Some(root) = self.layout_root.as_ref() else { return };
        let doc_w = self.paint_width.max(1) as u32;
        let doc_h = (self.total_height_val as u32).max(1);
        let bg_color = self.bg_color_cached;
        // Cached-style relayouts can change geometry, so a paint-only refresh
        // would reuse a stale display list and stale tile commands. Rebuild the
        // render surface from the new layout tree instead, around the user's
        // current scroll position (this path only runs for re-layouts).
        let max_scroll = (doc_h as i32).saturating_sub(self.viewport_height as i32).max(0);
        let render_scroll_y = self.scroll_state_y().clamp(0, max_scroll);
        self.shown_scroll_y = render_scroll_y;
        self.js_runtime.set_stuck(root.follow_view(render_scroll_y, self.viewport_height as i32).stuck);
        self.renderer.clear();
        self.pending_tiles = self.renderer.render(
            root,
            &self.content_view,
            &self.images,
            doc_w,
            doc_h,
            self.viewport_height,
            render_scroll_y,
            bg_color,
            self.link_cb,
            self.link_cb_ud,
            self.submit_cb,
            self.submit_cb_ud,
            true,
        );
        self.last_render_scroll_y = render_scroll_y;
    }

    pub(crate) fn resolve_variables(&self, node: usize, text: &str) -> Option<String> {
        let text = self.style_reuse.resolve_variables(self.dom()?, node, text)?;
        let dark = self.resolved_style_ref(node).is_some_and(|style| style.color_scheme == style::ColorSchemeVal::Dark);
        Some(style::pick_scheme(text, dark))
    }

    fn resolved_style_cache_matches_dom(&self, dom: &dom::Dom) -> bool {
        self.resolved_styles_cache.len() == dom.nodes.len()
            && self.resolved_pseudo_styles.before.len() == dom.nodes.len()
            && self.resolved_pseudo_styles.after.len() == dom.nodes.len()
            && self.resolved_styles_viewport_width == self.viewport_width
            && self.resolved_styles_viewport_height == self.viewport_height
            && self.resolved_selector_state == self.selector_state
            && !self.style_reuse.misses_fonts()
    }

    fn can_reuse_cached_styles_for_full_relayout(&self, dom: &dom::Dom) -> bool {
        !self.inline_sheets_dirty
            && !self.keyframes_dirty
            && self.resolved_style_cache_matches_dom(dom)
    }

    fn update_resolved_style_cache(
        &mut self,
        styles: &Arc<Vec<style::ComputedStyle>>,
        pseudo_styles: &style::PseudoStyles,
        old_images: Option<Vec<(usize, String)>>,
    ) {
        if self.image_usage_cache_valid
            && !old_images.is_some_and(|old| {
                old.iter().map(|(id, url)| (*id, url.as_str())).eq(Self::generated_image_sources(styles, pseudo_styles))
            })
        {
            self.invalidate_image_usage_cache();
        }
        self.resolved_styles_cache = Arc::clone(styles);
        self.set_directly = None;
        self.resolved_pseudo_styles.clone_from(pseudo_styles);
        self.resolved_styles_viewport_width = self.viewport_width;
        self.resolved_styles_viewport_height = self.viewport_height;
        self.resolved_selector_state = self.selector_state;
    }

    fn rebuild_keyframes_if_dirty(&mut self) {
        if !self.keyframes_dirty {
            return;
        }
        self.keyframes = self.ordered_sheets(self.viewport_width, self.viewport_height as i32)
            .into_iter().flat_map(|sheet| sheet.keyframes.iter().cloned()).collect();
        self.keyframes_dirty = false;
    }

    /// Nodes with values that `apply_animation_overrides_to_styles` sets.
    fn altered_nodes(&self) -> Vec<usize> {
        let completed = self.js_runtime.completed_animations.iter().map(|(node, _, _)| *node);
        completed.chain(self.anim_overrides.iter().chain(&self.running_values).map(|(node, _)| *node))
            .chain(self.animated_styles.passed.iter().copied()).collect()
    }

    /// The cached styles get other values for these nodes, call before.
    fn note_direct(&mut self, nodes: impl Iterator<Item = usize>) {
        if self.style_reuse.holds(&self.resolved_styles_cache) {
            self.set_directly = Some((self.style_reuse.last_pass().0, Vec::new()));
        }
        if let Some((_, known)) = &mut self.set_directly {
            for node in nodes {
                if !known.contains(&node) {
                    known.push(node);
                }
            }
        }
    }

    /// Where the cached styles differ from those of the last cascade, None if
    /// that is not known.
    fn since_cascade(&self) -> Option<&[usize]> {
        if self.style_reuse.holds(&self.resolved_styles_cache) {
            return Some(&[]);
        }
        let (pass, nodes) = self.set_directly.as_ref()?;
        (*pass == self.style_reuse.last_pass().0).then_some(nodes)
    }

    fn apply_animation_overrides_to_styles(
        &mut self,
        d: &dom::Dom,
        styles: &mut Arc<Vec<style::ComputedStyle>>,
        generated: &mut style::PseudoStyles,
    ) {
        self.running_values = if self.anim_overrides.is_empty() {
            self.js_runtime.running_values(&self.keyframes, &self.resolved_styles_cache)
        } else {
            Vec::new()
        };
        if self.anim_overrides.is_empty() && self.running_values.is_empty()
            && self.js_runtime.completed_animations.is_empty()
        {
            self.animated_styles = Default::default();
            return;
        }
        let pass = if self.style_reuse.holds(styles) { self.style_reuse.last_pass().0 } else { 0 };
        let mut kept = core::mem::take(&mut self.animated_styles);
        kept.follow(styles, pass, self.style_reuse.last_pass().1);
        kept.altered = self.altered_nodes();
        #[cfg(test)]
        assert!(kept.styles == *styles, "kept styles differ from the cascade");
        self.apply_overrides(d, Arc::make_mut(&mut kept.styles).as_mut_slice(), &mut kept.passed);
        kept.pass_to_generated(generated);
        *styles = Arc::clone(&kept.styles);
        self.animated_styles = kept;
    }

    fn apply_overrides(&self, d: &dom::Dom, styles: &mut [style::ComputedStyle], passed: &mut Vec<usize>) {
        let root_fs = if !styles.is_empty() {
            styles[0].font_size
        } else {
            style::FontSize::MEDIUM
        };
        let completed = self.js_runtime.completed_animations.iter()
            .map(|(node, _, declarations)| (node, declarations));
        for (node_id, decls) in completed.chain(self.anim_overrides.iter().chain(&self.running_values).map(|(id, ds)| (id, ds))) {
            if *node_id < styles.len() {
                let parent_style = d
                    .nodes
                    .get(*node_id)
                    .and_then(|n| n.parent)
                    .and_then(|pid| styles.get(pid))
                    .cloned();
                let parent_fs = {
                    let pid = d.nodes.get(*node_id).and_then(|n| n.parent).unwrap_or(0);
                    if pid < styles.len() {
                        styles[pid].font_size
                    } else {
                        root_fs
                    }
                };
                let before = animated_styles::Inherited::of(&styles[*node_id]);
                for decl in decls {
                    style::apply_declaration(
                        &mut styles[*node_id],
                        decl,
                        parent_style.as_ref(),
                        parent_fs,
                        root_fs,
                    );
                }
                before.pass_on(d, *node_id, styles, passed);
            }
        }
    }

    fn do_layout_and_render_with_cached_styles(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
    ) {
        self.lay_out_with_cached_styles(d, incremental_mutations);
        if self.containers_differ(0) {
            self.do_layout_and_render(d, None);
        }
    }

    fn lay_out_with_cached_styles(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
    ) {
        self.layouts += 1;
        let anchors = self.note_anchors(d);
        self.lay_out_again(d, incremental_mutations);
        self.hold_anchors(d, anchors);
    }

    fn lay_out_again(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
    ) {
        self.js_runtime.withdraw_seed();
        activate_fonts(ActiveFonts {
            page: self.web_fonts.clone(),
            system: self.system_fonts.clone(),
        });
        if !self.resolved_style_cache_matches_dom(d) {
            self.lay_out_rounds(d, incremental_mutations, true);
            return;
        }

        if let Some(mutations) = incremental_mutations {
            let has_style_mutations = mutations
                .iter()
                .any(|m| matches!(m, js::DomMutation::SetStyleProperty { .. }));

            if !has_style_mutations {
                if let Some(plan) =
                    Self::build_incremental_relayout_plan(d, &self.resolved_styles_cache, mutations)
                {
                    let mut styles = self.resolved_styles_cache.clone();
                    let mut pseudo_styles = self.resolved_pseudo_styles.clone();
                    self.apply_animation_overrides_to_styles(d, &mut styles, &mut pseudo_styles);
                    if plan.target_nodes.len() == 1 {
                        let target_node = plan.target_nodes[0];
                        if self.apply_incremental_layout_for_node(
                            d,
                            &styles,
                            &pseudo_styles,
                            target_node,
                        ) {
                            debug_surf!(
                                "[webview] incremental relayout reused cached styles for subtree {}",
                                target_node
                            );
                            return;
                        }
                    } else if self.apply_incremental_relayout_plan(
                        d,
                        &styles,
                        &pseudo_styles,
                        &plan,
                    ) {
                        debug_surf!(
                            "[webview] incremental relayout reused cached styles for parent {} ({} children, rebuild={})",
                            plan.parent_node,
                            plan.target_nodes.len(),
                            plan.rebuild_parent_children
                        );
                        return;
                    }
                }
            } else {
                let direct = Self::directly_set(mutations);
                let mut styles = self.resolved_styles_cache.clone();
                let mut pseudo_styles = self.resolved_pseudo_styles.clone();
                Self::apply_style_mutations_to_cached_styles(d, Arc::make_mut(&mut styles).as_mut_slice(), mutations);
                if let Some(plan) = Self::build_incremental_relayout_plan(d, &styles, mutations) {
                    // First, because the new layout already refreshes the
                    // values that scripts ask for.
                    self.note_direct(direct.into_iter());
                    self.resolved_styles_cache = styles.clone();
                    let mut shown = styles;
                    self.apply_animation_overrides_to_styles(d, &mut shown, &mut pseudo_styles);
                    if plan.target_nodes.len() == 1 {
                        let target_node = plan.target_nodes[0];
                        if self.apply_incremental_layout_for_node(
                            d,
                            &shown,
                            &pseudo_styles,
                            target_node,
                        ) {
                            debug_surf!(
                                "[webview] incremental relayout reused cached styles for subtree {} after local style update",
                                target_node
                            );
                            return;
                        }
                    } else if self.apply_incremental_relayout_plan(
                        d,
                        &shown,
                        &pseudo_styles,
                        &plan,
                    ) {
                        debug_surf!(
                            "[webview] incremental relayout reused cached styles for parent {} after local style update ({} children, rebuild={})",
                            plan.parent_node,
                            plan.target_nodes.len(),
                            plan.rebuild_parent_children
                        );
                        return;
                    }
                }
            }
        }

        let mut styles = self.resolved_styles_cache.clone();
        if let Some(mutations) = incremental_mutations {
            Self::apply_style_mutations_to_cached_styles(
                d,
                Arc::make_mut(&mut styles).as_mut_slice(),
                mutations,
            );
        }
        let mut pseudo_styles = self.resolved_pseudo_styles.clone();
        if let Some(mutations) = incremental_mutations {
            // Only values changed, no generated content.
            self.note_direct(Self::directly_set(mutations).into_iter());
            self.resolved_styles_cache = Arc::clone(&styles);
        }
        self.apply_animation_overrides_to_styles(d, &mut styles, &mut pseudo_styles);

        self.layout_root = None;
        let layout_budget = self.layout_budget_for_document(d);
        let style_budget = self.style_budget_for_document(d);
        if style_budget.is_none() {
            let mut reuse = self.take_layout_reuse();
            // The styles of the last cascade, with values set by scripts.
            let (pass, _) = self.style_reuse.last_pass();
            let known = if self.since_cascade().is_some() { pass } else { 0 };
            let mut altered = self.altered_nodes();
            altered.extend_from_slice(self.since_cascade().unwrap_or_default());
            reuse.begin(d, &self.images, known, known, core::iter::empty(), altered,
                Self::generated_image_sources(&styles, &pseudo_styles));
            pseudo_styles.reuse.put(reuse);
        } else {
            self.layout_reuse = None;
        }
        let mut root = self.layout_page(
            d, &styles, &mut pseudo_styles, layout_budget, style_budget,
        );
        self.layout_reuse = pseudo_styles.reuse.take().map(|reuse| Arc::new(*reuse));
        if !self.scroll_offsets.is_empty() {
            if layout_budget.is_none() && style_budget.is_none() {
                self.limit_scroll_offsets(&root);
            }
            Self::apply_scroll_offsets_to_layout(&self.scroll_offsets, &mut root);
        }
        let raw_height = document_height(d, &styles, &root, self.viewport_height);
        self.total_height_val = normalize_document_height(raw_height, self.viewport_height);
        self.layout_root = Some(root);
        self.deferred_full_layout_pending = Self::budgeted_layout_still_truncated(
            raw_height,
            layout_budget,
            style_budget,
            d.nodes.len(),
        );
        if !self.deferred_full_layout_pending {
            self.clear_deferred_layout_state();
        }
        self.refresh_render_surface_for_layout(d, &styles);
    }

    /// The nodes that `apply_style_mutations_to_cached_styles` looks at.
    fn directly_set(mutations: &[js::DomMutation]) -> Vec<usize> {
        mutations.iter().filter_map(|mutation| match mutation {
            js::DomMutation::SetStyleProperty { node_id, .. } => usize::try_from(*node_id).ok(),
            _ => None,
        }).collect()
    }

    fn apply_style_mutations_to_cached_styles(
        dom: &dom::Dom,
        styles: &mut [style::ComputedStyle],
        mutations: &[js::DomMutation],
    ) {
        let root_fs = styles.first().map(|s| s.font_size).unwrap_or(style::FontSize::MEDIUM);
        for mutation in mutations {
            let js::DomMutation::SetStyleProperty {
                node_id,
                property,
                value,
            } = mutation
            else {
                continue;
            };
            if !Self::style_property_can_reuse_cached_styles(property) {
                continue;
            }
            let Ok(node_id) = usize::try_from(*node_id) else {
                continue;
            };
            if node_id >= styles.len() {
                continue;
            }
            let parent_fs = dom.nodes[node_id]
                .parent
                .and_then(|pid| styles.get(pid))
                .map(|s| s.font_size)
                .unwrap_or(root_fs);
            let parent_style = dom.nodes[node_id]
                .parent
                .and_then(|pid| styles.get(pid))
                .cloned();
            let decls = crate::css::parse_inline_style(&alloc::format!("{}: {}", property, value));
            for decl in &decls {
                style::apply_declaration(
                    &mut styles[node_id],
                    decl,
                    parent_style.as_ref(),
                    parent_fs,
                    root_fs,
                );
            }
        }
    }

    // A dialog inserted beyond the progressive style or layout budget may
    // itself prevent scrolling. Complete the document before the next paint.
    fn inserted_dialog(&self, dom: &dom::Dom, first_new: usize, changes: &[js::DomMutation]) -> bool {
        let promoted = changes.iter().filter_map(|m| match m {
            js::DomMutation::SetAttribute { node_id, name, .. } if name == "role" || name == "open" => {
                self.js_runtime.resolve_style_node(*node_id).filter(|id| *id < first_new)
            }
            _ => None,
        });
        (first_new..dom.nodes.len()).chain(promoted).any(|id| {
            let dialog = dom.attr(id, "role").is_some_and(|role| {
                role.eq_ignore_ascii_case("dialog") || role.eq_ignore_ascii_case("alertdialog")
            }) || (dom.tag(id) == Some(dom::Tag::Dialog) && dom.attr(id, "open").is_some());
            if !dialog || dom.attr(id, "hidden").is_some() {
                return false;
            }
            let mut current = id;
            while let Some(parent) = dom.get(current).parent {
                if dom.tag(parent) == Some(dom::Tag::Template) {
                    return false;
                }
                current = parent;
            }
            current == 0
        })
    }

    // JS builds subtrees at the arena tail, even when mounting them near the
    // start of the page. A progressive cascade limited to the parser prefix
    // would otherwise leave them display:none until the next scroll upgrade.
    fn mounted_outside_cascade(
        &self, dom: &dom::Dom, first_new: usize, changes: &[js::DomMutation],
    ) -> bool {
        use js::DomMutation::*;
        let Some(limit) = self.style_budget_for_document(dom) else { return false };
        // Also cover a detached subtree assembled during an earlier event.
        let moved = changes.iter().filter_map(|change| {
            let id = match change {
                AppendChild { child_id, .. } => child_id,
                InsertBefore { new_child_id, .. } | ReplaceChild { new_child_id, .. } => new_child_id,
                _ => return None,
            };
            self.js_runtime.resolve_style_node(*id).filter(|&id| id >= limit && id < first_new)
        });
        (first_new.max(limit)..dom.nodes.len()).chain(moved).any(|id| {
            let Some(parent) = dom.get(id).parent else { return false };
            if parent >= limit || self.node_bounds(parent).is_none() {
                return false;
            }
            match &dom.get(id).node_type {
                dom::NodeType::Comment(_) => false,
                dom::NodeType::Text(text) => !text.trim().is_empty(),
                dom::NodeType::Element { tag, .. } => !matches!(
                    tag, dom::Tag::Script | dom::Tag::Style | dom::Tag::Link
                        | dom::Tag::Meta | dom::Tag::Template
                ),
            }
        })
    }

    fn flush_pending_mutations(&mut self, dom: &mut dom::Dom) -> MutationImpact {
        self.title_dirty |= self.js_runtime.mutations.iter().any(|change| matches!(change,
            js::DomMutation::SetTextContent { .. } | js::DomMutation::AppendChild { .. }
            | js::DomMutation::RemoveChild { .. } | js::DomMutation::RemoveNode { .. }
            | js::DomMutation::ReplaceChild { .. } | js::DomMutation::InsertBefore { .. }
            | js::DomMutation::SetInnerHTML { .. } | js::DomMutation::SetOuterHTML { .. }
        ));
        // A stylesheet may have arrived in the same event batch as a
        // scroll or paint-only script write. A mutation-local fast path
        // would consume the layout request before CSS image discovery.
        let sheets_changed = self.prepared_stylesheets.is_none() || self.inline_sheets_dirty;
        let impact = if sheets_changed {
            MutationImpact::LayoutRestyle
        } else {
            self.classify_pending_mutations(dom)
        };
        let mut pending_mutations = self.js_runtime.mutations.clone();
        if impact == MutationImpact::None {
            let id_map = self.js_runtime.apply_mutations(dom);
            Self::repair_detached_iframes(dom, &pending_mutations, &id_map);
            self.sync_dom_value_mutations_into_native_controls(dom, &pending_mutations, &id_map);
            return MutationImpact::None;
        }

        if impact != MutationImpact::Paint {
            self.invalidate_image_usage_cache();
        }
        let first_new = dom.nodes.len();
        let id_map = self.js_runtime.apply_mutations(dom);
        self.extract_scroll_offsets(dom, &pending_mutations);
        let impact = if self.deferred_full_layout_pending && self.inserted_dialog(dom, first_new, &pending_mutations) {
            self.clear_deferred_layout_state();
            MutationImpact::LayoutRestyle
        } else if self.mounted_outside_cascade(dom, first_new, &pending_mutations) {
            // Styles are indexed by arena ID. Retain the pixel layout budget
            // while resolving through the newly mounted descendant IDs.
            self.deferred_style_node_budget = dom.nodes.len();
            MutationImpact::LayoutRestyle
        } else {
            impact
        };
        for m in &mut pending_mutations {
            let style_id = match m {
                js::DomMutation::SetStyleProperty { node_id, .. } => {
                    let real = self.js_runtime.resolve_style_node(*node_id);
                    if let Some(real) = real {
                        // Paint and layout both address real, committed nodes.
                        *node_id = real as i64;
                    }
                    real
                }
                js::DomMutation::SetAttribute { node_id, name, .. }
                | js::DomMutation::RemoveAttribute { node_id, name }
                    if name.trim().eq_ignore_ascii_case("style") =>
                {
                    self.js_runtime.resolve_style_node(*node_id)
                }
                _ => continue,
            };
            if let Some(real) = style_id {
                if let Some(entry) = self.inline_style_cache.get_mut(real) {
                    *entry = None;
                }
            } else {
                self.inline_style_cache.clear();
            }
        }
        Self::repair_detached_iframes(dom, &pending_mutations, &id_map);
        self.sync_dom_value_mutations_into_native_controls(dom, &pending_mutations, &id_map);
        self.measured = self.js_runtime.take_measured(first_new);
        let impact = self.with_transitions(impact, &pending_mutations);

        match impact {
            MutationImpact::LayoutReuseStyles => {
                if self.can_reuse_cached_styles_for_mutations(dom, &pending_mutations) {
                    if self.paint_script_frame(dom, &pending_mutations) {
                        return impact;
                    }
                    self.do_layout_and_render_with_cached_styles(dom, Some(&pending_mutations));
                } else {
                    self.do_layout_and_render(dom, Some(&pending_mutations));
                }
            }
            MutationImpact::LayoutRestyle => {
                if Self::mutations_may_change_stylesheets(&pending_mutations) {
                    self.inline_sheets_dirty = true;
                }
                let incremental = self.prepared_stylesheets.is_some() && !self.inline_sheets_dirty;
                self.do_layout_and_render(dom, incremental.then_some(pending_mutations.as_slice()));
            }
            MutationImpact::Paint => {
                if self.paint_script_frame(dom, &pending_mutations) {
                    return impact;
                }
                if let Some(root) = self.layout_root.as_mut() {
                    Self::apply_scroll_offsets_to_layout(&self.scroll_offsets, root);
                    Self::apply_paint_only_mutations_to_layout(&pending_mutations, root);
                    if pending_mutations.iter().any(|m| matches!(m,
                        js::DomMutation::SetStyleProperty { property, .. }
                            if property.eq_ignore_ascii_case("opacity")))
                    {
                        self.renderer.sync_control_opacity(root);
                    }
                    Self::apply_form_state_mutations_to_layout(dom, &pending_mutations, root);
                    if pending_mutations.iter().any(|m| matches!(m,
                        js::DomMutation::SetScrollTop { .. } | js::DomMutation::SetScrollLeft { .. }))
                    {
                        self.js_runtime.page_width = self.page_width;
                        self.js_runtime.move_geometry(root, dom, &self.resolved_styles_cache);
                    }
                }

                if !self.refresh_paint_mutation_tiles(dom, &pending_mutations) {
                    self.repaint_from_cached_layout();
                }
            }
            MutationImpact::None => {}
        }

        impact
    }

    fn sync_dom_value_mutations_into_native_controls(
        &self,
        dom: &dom::Dom,
        mutations: &[js::DomMutation],
        id_map: &alloc::collections::BTreeMap<i64, usize>,
    ) {
        fn resolve_id(id: i64, id_map: &alloc::collections::BTreeMap<i64, usize>) -> Option<usize> {
            if id >= 0 {
                Some(id as usize)
            } else {
                id_map.get(&id).copied()
            }
        }

        for mutation in mutations {
            match mutation {
                js::DomMutation::SetAttribute {
                    node_id,
                    name,
                    value,
                } if name.eq_ignore_ascii_case("value") => {
                    let Some(real_id) = resolve_id(*node_id, id_map) else {
                        continue;
                    };
                    for fc in &self.renderer.form_controls {
                        if fc.node_id != real_id || fc.control_id == 0 {
                            continue;
                        }
                        if matches!(
                            fc.kind,
                            FormFieldKind::TextInput
                                | FormFieldKind::Password
                                | FormFieldKind::Number
                                | FormFieldKind::Textarea
                        ) {
                            // Setting the same text would move the cursor.
                            let control = ui::Control::from_id(fc.control_id);
                            let mut shown = [0u8; 8192];
                            let length = control.get_text(&mut shown) as usize;
                            if shown.get(..length) != Some(value.as_bytes()) {
                                control.set_text(value);
                            }
                        }
                    }
                }
                js::DomMutation::SetTextContent { node_id, text } => {
                    let Some(real_id) = resolve_id(*node_id, id_map) else {
                        continue;
                    };
                    if !matches!(dom.tag(real_id), Some(dom::Tag::Textarea)) {
                        continue;
                    }
                    for fc in &self.renderer.form_controls {
                        if fc.node_id != real_id || fc.control_id == 0 {
                            continue;
                        }
                        if matches!(fc.kind, FormFieldKind::Textarea) {
                            ui::Control::from_id(fc.control_id).set_text(text);
                        }
                    }
                }
                js::DomMutation::SetAttribute { node_id, name, .. }
                | js::DomMutation::RemoveAttribute { node_id, name }
                    if name.eq_ignore_ascii_case("checked") =>
                {
                    let Some(real_id) = resolve_id(*node_id, id_map) else {
                        continue;
                    };
                    let checked = dom.attr(real_id, "checked").is_some();
                    for fc in &self.renderer.form_controls {
                        if fc.node_id != real_id || fc.control_id == 0 {
                            continue;
                        }
                        if matches!(fc.kind, FormFieldKind::Checkbox | FormFieldKind::Radio) {
                            ui::Control::from_id(fc.control_id).set_state(if checked {
                                1
                            } else {
                                0
                            });
                        }
                    }
                }
                js::DomMutation::SetAttribute { node_id, name, .. }
                | js::DomMutation::RemoveAttribute { node_id, name }
                    if name.eq_ignore_ascii_case("selected") =>
                {
                    let Some(option_id) = resolve_id(*node_id, id_map) else {
                        continue;
                    };
                    let Some(select_id) = Self::select_node_for_option(dom, option_id) else {
                        continue;
                    };
                    let selected_idx =
                        Self::selected_index_for_select(dom, select_id).max(0) as u32;
                    for fc in &self.renderer.form_controls {
                        if fc.node_id == select_id
                            && fc.kind == FormFieldKind::Select
                            && fc.control_id != 0
                        {
                            ui::Control::from_id(fc.control_id).set_state(selected_idx);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Internal: collect stylesheets, resolve styles, layout, and render controls.
    fn do_layout_and_render(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
    ) {
        self.layout_document(d, incremental_mutations, true);
    }

    fn layout_document(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
        paint: bool,
    ) {
        self.layouts += 1;
        let anchors = self.note_anchors(d);
        self.lay_out_rounds(d, incremental_mutations, paint);
        self.hold_anchors(d, anchors);
    }

    fn lay_out_rounds(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
        paint: bool,
    ) {
        let shown = self.layout_root.is_some();
        let dom_only_first_render = self.dom_only_initial_render_pending
            && self.layout_root.is_none()
            && self.total_height_val == 0;
        // Rules can depend on sizes that only the layout tells. Each round
        // can change the sizes of containers inside others.
        let mut mutations = incremental_mutations;
        for round in 0..4 {
            if self.layout_round(d, mutations, paint, round, shown, dom_only_first_render) {
                break;
            }
            mutations = None;
        }
    }

    /// Width of a page scrollbar where this view has any.
    fn gutter(&self) -> i32 {
        if (!self.headless || self.scroll_gutter) && self.viewport_height > 4 { scroll_metrics::BAR_EXTENT as i32 } else { 0 }
    }

    /// Synchronous geometry reads require current styles and layout. The
    /// child document may perform many such reads before the next composite.
    fn available_page_width(&self, dom: &dom::Dom, styles: &[style::ComputedStyle], height: i32) -> i32 {
        let always = || viewport_style(dom, styles).is_some_and(|s| matches!(s.overflow_y, style::OverflowVal::Scroll));
        if self.gutter() > 0 && (height > self.viewport_height as i32 || always()) {
            (self.viewport_width - self.gutter()).max(1)
        } else {
            self.viewport_width.max(1)
        }
    }

    /// Keep window dimensions stable for resize checks and media queries.
    /// Reuse the last gutter on long pages. Only a change in vertical
    /// overflow requires a second layout, and neither pass paints here.
    fn layout_page(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo: &mut style::PseudoStyles,
        layout_budget: Option<i32>,
        style_budget: Option<usize>,
    ) -> LayoutBox {
        let layout = |width, pseudo: &mut style::PseudoStyles| {
            layout::layout_with_budget(
                dom, styles, pseudo, width, self.viewport_height as i32,
                &self.images, layout_budget, style_budget,
            )
        };
        let mut root = layout(self.page_width, pseudo);
        let width = self.available_page_width(dom, styles, document_height(dom, styles, &root, self.viewport_height));
        if width != self.page_width {
            self.page_width = width;
            drop(root);
            root = layout(width, pseudo);
        }
        // Propagate the child root background to the whole frame canvas,
        // even if the body is shorter. Paint translucent colors only once.
        if let Some(canvas) = &mut self.renderer.frame_canvas {
            let color = core::mem::take(&mut root.bg_color);
            let alpha = color >> 24;
            let channel = |shift: u32| ((color >> shift & 255) * alpha + 127) / 255;
            *canvas = (alpha << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0);
        }
        self.paint_width = document_paint_width(dom, styles, &root, width);
        root
    }

    /// Whether the styles of this layout went by wrong sizes of containers.
    fn containers_differ(&mut self, round: u32) -> bool {
        let Some(root) = &self.layout_root else { return false };
        Arc::make_mut(&mut self.style_reuse).measure_containers(root) && round < 3
    }

    /// Returns false if the styles have to be computed again.
    fn layout_round(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
        paint: bool,
        round: u32,
        had_existing_layout: bool,
        dom_only_first_render: bool,
    ) -> bool {
        activate_fonts(ActiveFonts {
            page: self.web_fonts.clone(),
            system: self.system_fonts.clone(),
        });
        debug_surf!(
            "[webview] do_layout_and_render: {} DOM nodes",
            d.nodes.len()
        );
        // Re-layouts of an already-shown document (progressive budget
        // upgrades, JS mutations, animations) must render around the user's
        // current scroll position. Rendering at 0 left the visible region
        // without any tiles — the whole viewport flashed white until the
        // scroll path slowly re-rasterized it.
        self.ensure_initial_progressive_budget(d);

        // ── Stylesheet pipeline — parse once, reuse on every relayout ────────────
        //
        // `self.default_sheet` is parsed once in `default_stylesheet()`.
        // `self.external_sheets` are parsed once each in `add_stylesheet()`.
        // Only inline `<style>` blocks are re-parsed here because they live in the
        // mutable DOM and may be altered by JS mutations; they are typically tiny.
        //
        // This eliminates the catastrophic O(images × CSS-bytes) re-parse cost
        // visible in logs as repeated 150 KB parses per image load.

        // Phase A: Parse inline <style> blocks — cached across relayouts.
        // Only re-parsed when dirty (new page via set_html, or JS mutations).
        // No script runs now. As the only owner, the cascade can change its
        // results in place.
        self.js_runtime.withdraw_seed();
        if self.inline_sheets_dirty {
            self.prime_inline_stylesheets_from_dom(d);
        }
        debug_surf!(
            "[webview] total stylesheets: {} (1 default + {} external + {} inline)",
            1 + self.external_sheets.len() + self.inline_sheets.len(),
            self.external_sheets.len(),
            self.inline_sheets.len()
        );

        // Phase B: Resolve styles using zero-copy references to pre-parsed sheets.
        let vw = self.viewport_width;
        let vh = if self.viewport_height > 0 {
            self.viewport_height as i32
        } else {
            self.viewport_width
        };
        debug_surf!("[webview] resolve_styles start ({} nodes)", d.nodes.len());
        let style_start_ms = anyos_std::sys::uptime_ms();
        #[cfg(feature = "host")]
        let style_start = std::time::Instant::now();
        if self.prepared_stylesheets.is_none() {
            let mut known = core::mem::take(&mut self.sheet_cache);
            let prepared = style::PreparedStylesheets::prepare_with(&mut known, &self.ordered_sheets(vw, vh), vw, vh);
            self.sheet_cache = known;
            self.prepared_stylesheets = Some(Arc::new(prepared));
        }
        let shown = self.take_shown_styles();
        let prepared = self.prepared_stylesheets.as_ref().unwrap();
        // Styling only the start of a long page pays off for its first
        // picture. A second pass would repeat it without reusing anything.
        if self.deferred_full_layout_pending && self.layout_root.is_some() {
            self.deferred_style_node_budget = d.nodes.len();
        }
        let style_budget = self.style_budget_for_document(d);
        let old_images = self.image_usage_cache_valid
            .then(|| self.generated_image_urls().map(|(id, url)| (id, String::from(url))).collect::<Vec<_>>());
        // The cascade changes the previous styles in place if it is their
        // only owner. Otherwise it leaves them in `style_reuse`.
        if style_budget.is_none() && self.style_reuse.holds(&self.prev_styles) {
            self.prev_styles = Arc::default();
            self.resolved_styles_cache = Arc::default();
        }
        let (styles, mut pseudo_styles) = if let Some(node_budget) = style_budget {
            style::resolve_styles_prepared_budgeted_with_state(
                d,
                prepared,
                vw,
                vh,
                &mut self.inline_style_cache,
                node_budget,
                &self.selector_state,
            )
        } else {
            style::resolve_styles_reusing(
                d,
                prepared,
                vw,
                vh,
                &mut self.inline_style_cache,
                &self.selector_state,
                Arc::make_mut(&mut self.style_reuse),
            )
        };
        // The layout pass, transition history, and relayout cache all read
        // the same base cascade. Only mutation/animation overlays need a copy.
        let mut styles = Arc::new(styles);
        if style_budget.is_none() && self.prev_styles.is_empty() {
            self.prev_styles = self.style_reuse.previous();
        }
        if style_budget.is_none() {
            Arc::make_mut(&mut self.style_reuse).keep(&styles);
        } else {
            Arc::make_mut(&mut self.style_reuse).clear();
            self.layout_reuse = None;
        }
        let _style_elapsed_ms = anyos_std::sys::uptime_ms().wrapping_sub(style_start_ms);
        #[cfg(feature = "host")]
        let style_us = style_start.elapsed().as_micros();
        debug_surf!(
            "[webview] resolve_styles done: {} styles elapsed={}ms style_budget={}",
            styles.len(),
            _style_elapsed_ms,
            style_budget.unwrap_or(0)
        );

        // Collect @keyframes blocks from all stylesheets so the animation
        // tick loop can look them up by name.  Only rebuild when sheets change.
        self.rebuild_keyframes_if_dirty();

        // Register new @keyframe animations for nodes that request them.
        self.js_runtime.start_animations(d, &styles);

        // Detect CSS property changes and start transitions. Later rounds only
        // correct what was never seen.
        match self.style_reuse.replaced() {
            _ if round > 0 => {}
            Some(replaced) if style_budget.is_none() => {
                shown.start_transitions(&mut self.js_runtime, d, Some(replaced), &styles, &styles)
            }
            _ => shown.start_transitions(&mut self.js_runtime, d, None, &self.prev_styles, &styles),
        }
        // Save a snapshot of resolved styles *before* animation overrides
        // so transition detection compares the base styles next time.
        self.prev_styles = Arc::clone(&styles);

        // The first pass styles only the start of the page, whose numbers do
        // not depend on what follows.
        layout::counters::resolve(d, &styles, &mut pseudo_styles);

        // Keep the computed styles that were actually resolved, even for a
        // budgeted first pass. Unresolved slots are display:none placeholders,
        // so cache length by itself does not imply a complete cascade.
        self.update_resolved_style_cache(&styles, &pseudo_styles, old_images);

        // Cache the cascade before applying ephemeral animation values.
        // Subsequent frames can now reuse computed styles safely.
        self.apply_animation_overrides_to_styles(d, &mut styles, &mut pseudo_styles);

        #[cfg(feature = "debug_surf")]
        debug_surf!(
            "[webview]   RSP=0x{:X} heap=0x{:X}",
            debug_rsp(),
            debug_heap_pos()
        );

        let body_id = d.find_body().unwrap_or(0);
        if let Some(mutations) = incremental_mutations {
            if let Some(plan) = Self::build_incremental_relayout_plan(d, &styles, mutations) {
                if plan.target_nodes.len() == 1 {
                    let target_node = plan.target_nodes[0];
                    if self.apply_incremental_layout_for_node(
                        d,
                        &styles,
                        &pseudo_styles,
                        target_node,
                    ) {
                        debug_surf!(
                            "[webview] incremental relayout reused subtree {}",
                            target_node
                        );
                        return !self.containers_differ(round);
                    }
                } else if self.apply_incremental_relayout_plan(d, &styles, &pseudo_styles, &plan) {
                    debug_surf!(
                        "[webview] incremental relayout reused parent {} for {} children (rebuild={})",
                        plan.parent_node,
                        plan.target_nodes.len(),
                        plan.rebuild_parent_children
                    );
                    return !self.containers_differ(round);
                }
            }
        }

        // Drop old layout tree before allocating the new one — avoids holding
        // two full trees in memory simultaneously (can save several MB on complex pages).
        self.layout_root = None;

        // Layout.
        debug_surf!(
            "[webview] layout start (viewport_width={})",
            self.viewport_width
        );
        let layout_budget = self.layout_budget_for_document(d);
        let layout_start_ms = anyos_std::sys::uptime_ms();
        #[cfg(feature = "host")]
        let layout_start = std::time::Instant::now();
        if style_budget.is_none() {
            let mut reuse = self.take_layout_reuse();
            let (pass, replaced) = self.style_reuse.last_pass();
            let previous = if replaced.is_some() { pass - 1 } else { 0 };
            let restyled = replaced.unwrap_or_default().iter().map(|(id, _)| *id);
            reuse.begin(d, &self.images, previous, pass, restyled, self.altered_nodes(),
                Self::generated_image_sources(&styles, &pseudo_styles));
            pseudo_styles.reuse.put(reuse);
        } else {
            self.layout_reuse = None;
        }
        let mut root = self.layout_page(
            d, &styles, &mut pseudo_styles, layout_budget, style_budget,
        );
        self.layout_reuse = pseudo_styles.reuse.take().map(|reuse| Arc::new(*reuse));
        if style_budget.is_none() && Arc::make_mut(&mut self.style_reuse).measure_containers(&root) && round < 3 {
            return false;
        }
        // Apply JS scroll offsets (element.scrollTop/scrollLeft) to layout boxes.
        if !self.scroll_offsets.is_empty() {
            if layout_budget.is_none() && style_budget.is_none() {
                self.limit_scroll_offsets(&root);
            }
            Self::apply_scroll_offsets_to_layout(&self.scroll_offsets, &mut root);
        }
        let raw_height = document_height(d, &styles, &root, self.viewport_height);
        self.total_height_val = normalize_document_height(raw_height, self.viewport_height);
        self.deferred_full_layout_pending = Self::budgeted_layout_still_truncated(
            raw_height,
            layout_budget,
            style_budget,
            d.nodes.len(),
        );
        if !self.deferred_full_layout_pending {
            self.clear_deferred_layout_state();
        }
        let _layout_elapsed_ms = anyos_std::sys::uptime_ms().wrapping_sub(layout_start_ms);
        #[cfg(feature = "host")]
        let layout_us = layout_start.elapsed().as_micros();
        #[cfg(feature = "debug_surf")]
        {
            let box_count = count_layout_boxes(&root);
            debug_surf!(
                "[webview] layout done: {} boxes, height={} elapsed={}ms",
                box_count,
                self.total_height_val,
                _layout_elapsed_ms
            );
            debug_surf!(
                "[webview] deferred budgets: pending={} style_budget={} layout_budget={}px",
                self.deferred_full_layout_pending,
                self.deferred_style_node_budget,
                self.deferred_layout_budget_px
            );
            debug_surf!(
                "[webview]   RSP=0x{:X} heap=0x{:X}",
                debug_rsp(),
                debug_heap_pos()
            );
        }

        if !paint {
            debug_assert!(self.headless);
            self.bg_color_cached = resolve_root_background_color(d, &styles, self.base_background);
            let basis = js::StyleBasis::new(&self.style_reuse, style_budget.is_none(), self.altered_nodes());
            self.js_runtime.page_width = self.page_width;
            self.js_runtime.update_geometry(&root, d, &styles, basis, self.style_reuse.variables(), &pseudo_styles, self.prepared_stylesheets.clone());
            self.layout_root = Some(root);
            return true;
        }

        // Soft-clear: reset hit regions and mark form controls for GC.
        // Canvas and form controls persist across relayouts.
        self.renderer.clear();

        // Sync content view background to the propagated root/html background.
        let bg_color = resolve_root_background_color(d, &styles, self.base_background);
        if !self.headless {
            self.color_page(bg_color);
        }

        // Set content view height to document height.
        let doc_w = self.paint_width as u32;
        let doc_h = (self.total_height_val as u32).max(1);
        if !self.headless {
            self.content_view.set_size(doc_w, doc_h);
        }

        // Cache the resolved root background for scroll re-renders.
        self.bg_color_cached = bg_color;

        // Render into canvas + update form controls.
        // Initial page render starts at scroll_y=0; re-layouts render at the
        // current scroll offset so the visible rows are repainted first.
        let max_scroll = (doc_h as i32).saturating_sub(self.viewport_height as i32).max(0);
        let render_scroll_y = if had_existing_layout {
            self.scroll_state_y().clamp(0, max_scroll)
        } else {
            0
        };
        debug_surf!("[webview] renderer start");
        self.shown_scroll_y = render_scroll_y;
        self.js_runtime.set_stuck(root.follow_view(render_scroll_y, self.viewport_height as i32).stuck);
        let render_start_ms = anyos_std::sys::uptime_ms();
        #[cfg(feature = "host")]
        let paint_start = std::time::Instant::now();
        self.pending_tiles = self.renderer.render(
            &root,
            &self.content_view,
            &self.images,
            doc_w,
            doc_h,
            self.viewport_height,
            render_scroll_y,
            bg_color,
            self.link_cb,
            self.link_cb_ud,
            self.submit_cb,
            self.submit_cb_ud,
            !dom_only_first_render,
        );
        let _render_elapsed_ms = anyos_std::sys::uptime_ms().wrapping_sub(render_start_ms);
        #[cfg(feature = "host")]
        {
            self.full_render_us = [style_us, layout_us, paint_start.elapsed().as_micros()];
        #[cfg(feature = "host")]
        if std::env::var_os("LIBWEBVIEW_TIMING").is_some() {
            let mut connected = 0;
            let mut stack = alloc::vec![0usize];
            while let Some(id) = stack.pop() {
                connected += 1;
                stack.extend(d.nodes.get(id).iter().flat_map(|n| n.children.iter().copied()));
            }
            std::eprintln!("[webview] full render us={:?} nodes={} connected={}",
                self.full_render_us, d.nodes.len(), connected);
        }
        }
        debug_surf!(
            "[webview] renderer done: pending_tiles={} elapsed={}ms",
            self.pending_tiles,
            _render_elapsed_ms
        );
        self.last_render_scroll_y = render_scroll_y;
        self.dom_only_initial_render_pending = false;
        debug_surf!(
            "[webview] renderer done: {} form_controls",
            self.renderer.control_count()
        );
        #[cfg(feature = "debug_surf")]
        debug_surf!(
            "[webview]   RSP=0x{:X} heap=0x{:X}",
            debug_rsp(),
            debug_heap_pos()
        );

        let basis = js::StyleBasis::new(&self.style_reuse, style_budget.is_none(), self.altered_nodes());
        self.js_runtime.page_width = self.page_width;
        self.js_runtime.update_geometry(&root, d, &styles, basis, self.style_reuse.variables(), &pseudo_styles, self.prepared_stylesheets.clone());
        // Cache layout tree for scroll re-renders (no relayout needed on scroll).
        self.layout_root = Some(root);
        self.publish_fonts();
        true
    }

    /// The import with the page's import map applied, see `JsRuntime::mapped_module`.
    pub fn mapped_module(&mut self, page_url: &str, referrer: &str, specifier: &str) -> Option<String> {
        self.js_runtime.mapped_module(self.dom_val.as_ref()?, page_url, referrer, specifier)
    }

    /// Access the JS runtime (e.g. for evaluating additional scripts or reading console).
    pub fn js_runtime(&mut self) -> &mut js::JsRuntime {
        &mut self.js_runtime
    }

    /// Deliver a server-sent event stream notification in the document context.
    pub fn event_source_opened(&mut self, id: u64) -> bool {
        self.deliver_event_source(|runtime, dom| runtime.event_source_opened(dom, id))
    }

    pub fn event_source_bytes(&mut self, id: u64, bytes: &[u8]) -> bool {
        self.deliver_event_source(|runtime, dom| runtime.event_source_bytes(dom, id, bytes))
    }

    pub fn event_source_error(&mut self, id: u64, retry: bool) -> bool {
        self.deliver_event_source(|runtime, dom| runtime.event_source_error(dom, id, retry))
    }

    fn deliver_event_source(&mut self, deliver: impl FnOnce(&mut js::JsRuntime, &dom::Dom)) -> bool {
        let Some(mut dom) = self.dom_val.take() else { return false; };
        deliver(&mut self.js_runtime, &dom);
        let changed = !self.js_runtime.mutations.is_empty();
        if changed {
            self.flush_pending_mutations(&mut dom);
        }
        self.dom_val = Some(dom);
        changed
    }

    /// Get console output from JavaScript execution.
    pub fn js_console(&self) -> &[String] {
        self.js_runtime.get_console()
    }

    /// Clear the current document's developer console.
    pub fn clear_js_console(&mut self) {
        self.js_runtime.console.clear();
    }

    /// Get all rendered form controls (for form submission).
    pub fn form_controls(&self) -> &[FormControl] {
        &self.renderer.form_controls
    }

    /// Drain pending JS-initiated form submissions.
    /// Returns a list of form node IDs that called `form.submit()`.
    pub fn drain_form_submits(&mut self) -> Vec<usize> {
        let mut submits = Vec::new();
        self.js_runtime.mutations.retain(|m| {
            if let js::DomMutation::FormSubmit { form_node_id } = m {
                submits.push(*form_node_id);
                false // remove from mutation list
            } else {
                true
            }
        });
        submits
    }

    /// Drain pending JS-initiated form resets.
    /// Returns a list of form node IDs that called `form.reset()`.
    pub fn drain_form_resets(&mut self) -> Vec<usize> {
        let mut resets = Vec::new();
        self.js_runtime.mutations.retain(|m| {
            if let js::DomMutation::FormReset { form_node_id } = m {
                resets.push(*form_node_id);
                false
            } else {
                true
            }
        });
        resets
    }

    /// Check if a control ID belongs to a submit button (real control or canvas hit).
    pub fn is_submit_button(&self, control_id: u32) -> bool {
        self.submit_node_for_control(control_id).is_some()
    }

    /// Resolve a submit-capable control or canvas hit to its DOM node.
    pub fn submit_node_for_control(&self, control_id: u32) -> Option<usize> {
        if let Some(node_id) = self.canvas_submit_hit(control_id) {
            if self.node_is_submit_button(node_id) {
                return Some(node_id);
            }
            return None;
        }
        self.renderer
            .form_controls
            .iter()
            .find(|fc| {
                fc.control_id == control_id
                    && fc.kind == FormFieldKind::Submit
                    && self.node_is_submit_button(fc.node_id)
            })
            .map(|fc| fc.node_id)
    }

    fn node_is_submit_button(&self, node_id: usize) -> bool {
        let dom = match self.dom_val.as_ref() {
            Some(dom) => dom,
            None => return false,
        };
        match dom.tag(node_id) {
            Some(dom::Tag::Input) => {
                let ty = dom
                    .attr(node_id, "type")
                    .unwrap_or("text")
                    .to_ascii_lowercase();
                ty == "submit" || ty == "image"
            }
            Some(dom::Tag::Button) => {
                let ty = dom
                    .attr(node_id, "type")
                    .unwrap_or("submit")
                    .to_ascii_lowercase();
                ty.is_empty() || ty == "submit"
            }
            _ => false,
        }
    }

    fn repair_detached_iframes(
        dom: &mut dom::Dom,
        mutations: &[js::DomMutation],
        id_map: &alloc::collections::BTreeMap<i64, usize>,
    ) {
        fn resolve_id(id: i64, id_map: &alloc::collections::BTreeMap<i64, usize>) -> Option<usize> {
            if id >= 0 {
                Some(id as usize)
            } else {
                id_map.get(&id).copied()
            }
        }

        let Some(body_id) = dom.find_body() else {
            return;
        };

        let mut inserted = alloc::vec::Vec::new();
        let mut removed = alloc::vec::Vec::new();
        for mutation in mutations {
            match mutation {
                js::DomMutation::AppendChild { child_id, .. }
                | js::DomMutation::InsertBefore {
                    new_child_id: child_id,
                    ..
                } => {
                    if let Some(id) = resolve_id(*child_id, id_map) {
                        inserted.push(id);
                    }
                }
                js::DomMutation::ReplaceChild {
                    new_child_id,
                    old_child_id,
                    ..
                } => {
                    if let Some(id) = resolve_id(*new_child_id, id_map) {
                        inserted.push(id);
                    }
                    if let Some(id) = resolve_id(*old_child_id, id_map) {
                        removed.push(id);
                    }
                }
                js::DomMutation::RemoveChild { child_id, .. }
                | js::DomMutation::RemoveNode { node_id: child_id } => {
                    if let Some(id) = resolve_id(*child_id, id_map) {
                        removed.push(id);
                    }
                }
                _ => {}
            }
        }

        inserted.sort_unstable();
        inserted.dedup();
        removed.sort_unstable();
        removed.dedup();

        for node_id in inserted {
            if node_id == 0
                || node_id == body_id
                || node_id >= dom.nodes.len()
                || removed.binary_search(&node_id).is_ok()
                || dom.nodes[node_id].parent.is_some()
            {
                continue;
            }
            if matches!(
                dom.nodes[node_id].node_type,
                dom::NodeType::Element {
                    tag: dom::Tag::Iframe,
                    ..
                }
            ) {
                dom.append_child(body_id, node_id);
            }
        }
    }

    /// Find the form action URL, method, and enctype for a submit button click.
    /// Returns (action, method, enctype).
    /// Handles both real controls and canvas-based submit hit regions.
    pub fn form_action_for(&self, control_id: u32) -> Option<(String, String, String)> {
        if let Some(node_id) = self.submit_node_for_control(control_id) {
            return self.form_action_for_node(node_id);
        }
        // Legacy: real control lookup.
        let fc = self
            .renderer
            .form_controls
            .iter()
            .find(|fc| fc.control_id == control_id)?;
        self.form_action_for_node(fc.node_id)
    }

    /// Collect form data (name=value pairs) for the form containing `control_id`.
    /// Handles both real controls and canvas-based submit hit regions.
    pub fn collect_form_data(&self, control_id: u32) -> Vec<(String, String)> {
        // Canvas hit-test for submit regions.
        if let Some(node_id) = self.canvas_submit_hit(control_id) {
            return self.collect_form_data_for_node(node_id);
        }
        // Legacy: real control lookup.
        let fc = match self
            .renderer
            .form_controls
            .iter()
            .find(|fc| fc.control_id == control_id)
        {
            Some(f) => f,
            None => return Vec::new(),
        };
        self.collect_form_data_for_node(fc.node_id)
    }
}

/// Format a range slider value as a decimal string.
/// Pack a date/time ISO string into the DateTimePicker u32 format.
fn pack_datetime(year: u32, month: u32, day: u32, hour: u32, minute: u32) -> u32 {
    (minute & 0x3F)
        | ((hour & 0x1F) << 6)
        | ((day & 0x1F) << 11)
        | ((month & 0x0F) << 16)
        | ((year & 0xFFF) << 20)
}

/// Parse a value attribute string into a packed DateTimePicker u32.
fn parse_value_to_packed(val: &str, kind: FormFieldKind) -> u32 {
    match kind {
        FormFieldKind::Date => {
            // "YYYY-MM-DD"
            let b = val.as_bytes();
            if b.len() >= 10 && b[4] == b'-' && b[7] == b'-' {
                let y = parse_decimal(&b[0..4]);
                let m = parse_decimal(&b[5..7]);
                let d = parse_decimal(&b[8..10]);
                pack_datetime(y, m, d, 0, 0)
            } else {
                0
            }
        }
        FormFieldKind::Time => {
            // "HH:MM"
            let b = val.as_bytes();
            if b.len() >= 5 && b[2] == b':' {
                let h = parse_decimal(&b[0..2]);
                let mi = parse_decimal(&b[3..5]);
                pack_datetime(0, 0, 0, h, mi)
            } else {
                0
            }
        }
        FormFieldKind::DatetimeLocal => {
            // "YYYY-MM-DDThh:mm"
            let parts: Vec<&str> = val.split('T').collect();
            if parts.len() >= 2 {
                let db = parts[0].as_bytes();
                let tb = parts[1].as_bytes();
                if db.len() >= 10 && tb.len() >= 5 {
                    let y = parse_decimal(&db[0..4]);
                    let mo = parse_decimal(&db[5..7]);
                    let d = parse_decimal(&db[8..10]);
                    let h = parse_decimal(&tb[0..2]);
                    let mi = parse_decimal(&tb[3..5]);
                    pack_datetime(y, mo, d, h, mi)
                } else {
                    0
                }
            } else {
                0
            }
        }
        FormFieldKind::Month => {
            // "YYYY-MM"
            let b = val.as_bytes();
            if b.len() >= 7 && b[4] == b'-' {
                let y = parse_decimal(&b[0..4]);
                let m = parse_decimal(&b[5..7]);
                pack_datetime(y, m, 1, 0, 0)
            } else {
                0
            }
        }
        FormFieldKind::Week => {
            // "YYYY-Www"
            let b = val.as_bytes();
            if b.len() >= 8 && b[4] == b'-' && b[5] == b'W' {
                let y = parse_decimal(&b[0..4]);
                let w = parse_decimal(&b[6..8]);
                pack_datetime(y, 1, w, 0, 0) // store week as day
            } else {
                0
            }
        }
        _ => 0,
    }
}

fn parse_decimal(b: &[u8]) -> u32 {
    let mut n: u32 = 0;
    for &c in b {
        if c >= b'0' && c <= b'9' {
            n = n * 10 + (c - b'0') as u32;
        }
    }
    n
}

/// Unpack DatePicker/DateTimePicker state and format as ISO date string.
/// Bit layout: minute(0-5), hour(6-10), day(11-15), month(16-19), year(20-31).
fn unpack_datetime(packed: u32) -> (u32, u32, u32, u32, u32) {
    let minute = packed & 0x3F;
    let hour = (packed >> 6) & 0x1F;
    let day = (packed >> 11) & 0x1F;
    let month = (packed >> 16) & 0x0F;
    let year = (packed >> 20) & 0xFFF;
    (year, month, day, hour, minute)
}

fn format_packed_date(packed: u32, kind: FormFieldKind) -> String {
    let (year, month, day, _, _) = unpack_datetime(packed);
    let mut s = String::new();
    // YYYY
    format_u32_padded(&mut s, year, 4);
    s.push('-');
    format_u32_padded(&mut s, month, 2);
    match kind {
        FormFieldKind::Month => {} // YYYY-MM
        FormFieldKind::Week => {
            // YYYY-Www — simplified: use day as week number.
            s.push_str("-W");
            format_u32_padded(&mut s, day.max(1), 2);
        }
        _ => {
            // YYYY-MM-DD
            s.push('-');
            format_u32_padded(&mut s, day, 2);
        }
    }
    s
}

fn format_packed_time(packed: u32) -> String {
    let (_, _, _, hour, minute) = unpack_datetime(packed);
    let mut s = String::new();
    format_u32_padded(&mut s, hour, 2);
    s.push(':');
    format_u32_padded(&mut s, minute, 2);
    s
}

/// Append a u32 as a zero-padded decimal with exactly `width` digits.
fn format_u32_padded(s: &mut String, n: u32, width: usize) {
    let mut buf = [b'0'; 8];
    let mut v = n;
    let mut i = width;
    while i > 0 {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
    }
    for &b in &buf[..width] {
        s.push(b as char);
    }
}

fn format_range_value(v: f32) -> String {
    let mut s = String::new();
    if v < 0.0 {
        s.push('-');
    }
    let abs_v = if v < 0.0 { -v } else { v };
    let i = abs_v as u32;
    let frac = ((abs_v - i as f32) * 100.0 + 0.5) as u32;
    format_u32_into(&mut s, i);
    if frac > 0 {
        s.push('.');
        if frac < 10 {
            s.push('0');
        }
        format_u32_into(&mut s, frac);
        // Strip trailing zero.
        if s.ends_with('0') {
            s.pop();
        }
    }
    s
}

fn color_to_hex(color: u32) -> String {
    let r = (color >> 16) & 0xFF;
    let g = (color >> 8) & 0xFF;
    let b = color & 0xFF;
    let mut hex = String::from("#");
    let hex_digit = |n: u32| -> char {
        if n < 10 {
            (b'0' + n as u8) as char
        } else {
            (b'a' + (n - 10) as u8) as char
        }
    };
    hex.push(hex_digit(r >> 4));
    hex.push(hex_digit(r & 0xF));
    hex.push(hex_digit(g >> 4));
    hex.push(hex_digit(g & 0xF));
    hex.push(hex_digit(b >> 4));
    hex.push(hex_digit(b & 0xF));
    hex
}

fn hsv_to_rgb_u32(h_deg: u32, s: u32, v: u32) -> u32 {
    let h = h_deg % 360;
    let region = h / 60;
    let remainder = (h % 60) * 255 / 60;
    let p = v.saturating_mul(255 - s) / 255;
    let q = v.saturating_mul(255 - (s.saturating_mul(remainder) / 255)) / 255;
    let t = v.saturating_mul(255 - (s.saturating_mul(255 - remainder) / 255)) / 255;
    let (r, g, b) = match region {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    0xFF000000 | (r << 16) | (g << 8) | b
}

/// Append a u32 as decimal text.
fn format_u32_into(s: &mut String, mut n: u32) {
    if n == 0 {
        s.push('0');
        return;
    }
    let start = s.len();
    while n > 0 {
        s.push((b'0' + (n % 10) as u8) as char);
        n /= 10;
    }
    // Reverse the digits we just pushed.
    let bytes = unsafe { s.as_bytes_mut() };
    bytes[start..].reverse();
}

/// Append an i32 as decimal text.
fn format_i32_into(s: &mut String, n: i32) {
    if n < 0 {
        s.push('-');
        format_u32_into(s, (-(n as i64)) as u32);
    } else {
        format_u32_into(s, n as u32);
    }
}

/// Count total layout boxes in the tree (debug only).
#[cfg(feature = "debug_surf")]
fn count_layout_boxes(root: &LayoutBox) -> usize {
    let mut count = 1usize;
    for child in &root.children {
        count += count_layout_boxes(child);
    }
    count
}

fn overflow_box(root: &LayoutBox, node_id: usize) -> Option<&LayoutBox> {
    if root.overflow_hidden && root.node_id == Some(node_id) {
        return Some(root);
    }
    root.children.iter().find_map(|child| overflow_box(child, node_id))
}

/// Permit wide, in-flow desktop containers to extend the native scroll surface.
/// Fixed overlays, off-canvas menus and overflow-clipped descendants do not
/// determine the page width. Tiles span the full surface, so bound allocation.
fn document_paint_width(
    dom: &dom::Dom,
    styles: &[style::ComputedStyle],
    root: &LayoutBox,
    available: i32,
) -> i32 {
    if dom.active_modal().is_some()
        || viewport_style(dom, styles).is_some_and(|s| matches!(s.overflow_x, style::OverflowVal::Hidden)) {
        return available.max(1);
    }
    fn visit(b: &LayoutBox, parent_x: i32, available: i32, right: &mut i32) {
        if b.is_out_of_flow || b.is_fixed || b.subtree_hidden || b.subtree_width <= available {
            return;
        }
        let x = parent_x.saturating_add(b.x);
        if b.node_id.is_some() && b.width > available && b.height > 0 && x >= 0 && x < available {
            *right = (*right).max(x.saturating_add(b.width));
        }
        if !b.overflow_hidden && !b.clips_across {
            for child in &b.children {
                visit(child, x, available, right);
            }
        }
    }
    let mut right = available;
    visit(root, 0, available, &mut right);
    right.min(available.max(4096)).max(1)
}

/// The root overflow applies to the viewport. For HTML documents with
/// visible root overflow the browser propagates the body's overflow instead.
/// A clipped desktop or full-screen application must not grow scrollbars
/// when an off-screen child moves beyond the viewport.
fn viewport_style<'a>(dom: &dom::Dom, styles: &'a [style::ComputedStyle]) -> Option<&'a style::ComputedStyle> {
    use style::OverflowVal;
    let html = dom.find_html().and_then(|id| styles.get(id));
    html.filter(|s| {
        !matches!(s.overflow_x, OverflowVal::Visible) ||
        !matches!(s.overflow_y, OverflowVal::Visible)
    }).or_else(|| dom.find_body().and_then(|id| styles.get(id)))
}

// A modal can cover the viewport itself, or place a narrower dialog
// above a separate fixed backdrop. Only block document scrolling when
// the visible combination covers the viewport. The locked ScrollView
// then forwards wheel input to the scrollable children of the dialog.
fn viewport_modal(dom: &dom::Dom, root: &LayoutBox, width: i32, height: i32) -> bool {
    #[derive(Default)]
    struct Coverage {
        dialog: bool,
        backdrop: bool,
    }

    fn visit(dom: &dom::Dom, bx: &LayoutBox, w: i32, h: i32, seen: &mut Coverage) -> bool {
        if !bx.subtree_has_viewport_positioned || bx.opacity == 0 {
            return false;
        }
        if bx.is_fixed && !bx.visibility_hidden && !bx.pointer_events_none
            && bx.y <= 0 && bx.y.saturating_add(bx.height) >= h
            && bx.width > 0 && bx.x < w && bx.x.saturating_add(bx.width) > 0
        {
            let covers = bx.x <= 0 && bx.x.saturating_add(bx.width) >= w;
            if bx.node_id.is_some_and(|id| {
                dom.attr(id, "aria-modal").is_some_and(|s| s.eq_ignore_ascii_case("true"))
                    && (dom.tag(id) == Some(dom::Tag::Dialog)
                        || matches!(dom.attr(id, "role"), Some("dialog" | "alertdialog")))
            }) {
                if covers {
                    return true;
                }
                seen.dialog = true;
            } else if covers && bx.bg_color >> 24 != 0 {
                seen.backdrop = true;
            }
            if seen.dialog && seen.backdrop {
                return true;
            }
        }
        bx.children.iter().any(|child| visit(dom, child, w, h, seen))
    }
    visit(dom, root, width, height, &mut Coverage::default())
}

fn document_height(
    dom: &dom::Dom,
    styles: &[style::ComputedStyle],
    root: &LayoutBox,
    viewport_height: u32,
) -> i32 {
    use style::OverflowVal;
    if viewport_style(dom, styles).is_some_and(|s| matches!(s.overflow_y, OverflowVal::Hidden))
        || viewport_modal(dom, root, root.width, viewport_height as i32)
    {
        return viewport_height.max(1) as i32;
    }
    calc_total_height(root)
}

/// Calculate total document height from the root layout box.
/// Fixed-position boxes are excluded — they are viewport-anchored and do not
/// contribute to the scrollable document height.
fn calc_total_height(root: &LayoutBox) -> i32 {
    let mut lowest = root.y + root.height + root.margin.bottom.max(0);
    root.children.iter().rev().for_each(|child| extend_height(child, root.y, &mut lowest));
    lowest
}

/// Nothing is below `subtree_bottom`. As the last box usually is the lowest,
/// most others need not be opened.
fn extend_height(bx: &LayoutBox, parent_y: i32, lowest: &mut i32) {
    let y = parent_y + bx.y;
    if bx.is_fixed || y + bx.subtree_bottom <= *lowest {
        return;
    }
    *lowest = (*lowest).max(y + bx.height);
    // Clipped descendants belong to the nested scroll area. Counting
    // them again makes the outer document move at the inner boundary.
    if !bx.overflow_hidden {
        bx.children.iter().rev().for_each(|child| extend_height(child, y, lowest));
    }
}

fn build_devtools_inspector_report(webview: &WebView, dom: &dom::Dom, node_id: usize) -> String {
    let mut out = String::new();
    let node = &dom.nodes[node_id];

    append_devtools_dom_path(dom, node_id, &mut out);
    if let Some((x, y, w, h)) = webview.node_bounds(node_id) {
        out.push_str(&format!("  {} × {} px     x {}   y {}\n", w, h, x, y));
    }
    out.push('\n');
    append_devtools_node_syntax(node, &mut out);

    if let Some(style) = webview.resolved_style_ref(node_id) {
        out.push_str("\nComputed CSS\n");
        out.push_str(&format!("  display:          {:?}\n", style.display));
        out.push_str(&format!(
            "  position:         {}\n",
            devtools_position_name(style.position)
        ));
        out.push_str(&format!(
            "  color:            {}\n",
            devtools_css_color(style.color)
        ));
        out.push_str(&format!(
            "  background-color: {}\n",
            devtools_css_color(style.background_color)
        ));
        out.push_str(&format!(
            "  font-family:      {}\n",
            style.font_family.as_deref().unwrap_or("(default)")
        ));
        out.push_str(&format!("  font-size:        {}px\n", style.font_size.in_pixels()));
        out.push_str(&format!("  line-height:      {}px\n", style.line_height));
        out.push_str(&format!(
            "  width / height:   {} / {}\n",
            style.width.map_or_else(|| String::from("auto"), |n| format!("{n}px")),
            style.height.map_or_else(|| String::from("auto"), |n| format!("{n}px"))
        ));
        out.push_str(&format!(
            "  margin:           {} {} {} {}\n",
            style.margin_top, style.margin_right, style.margin_bottom, style.margin_left
        ));
        out.push_str(&format!(
            "  border-width:     {} {} {} {}\n",
            style.border_top.width,
            style.border_right.width,
            style.border_bottom.width,
            style.border_left.width
        ));
        out.push_str(&format!(
            "  padding:          {} {} {} {}\n",
            style.padding_top, style.padding_right, style.padding_bottom, style.padding_left
        ));
        out.push_str(&format!(
            "  overflow-x / y:   {:?} / {:?}\n",
            style.overflow_x, style.overflow_y
        ));
        out.push_str(&format!("  z-index:          {}\n", style.z_index));
        if (style.effects.transform_tx, style.effects.transform_ty, style.effects.transform_sx, style.effects.transform_sy,
            style.effects.transform_rotate) != (0, 0, 1000, 1000, 0) {
            out.push_str(&format!(
                "  transform: translate({}px, {}px) scale({}, {}) rotate({}deg)\n",
                style.effects.transform_tx, style.effects.transform_ty, style.effects.transform_sx as f32 / 1000.0,
                style.effects.transform_sy as f32 / 1000.0, style.effects.transform_rotate as f32 / 100.0
            ));
        }
    }
    out
}

fn append_devtools_dom_path(dom: &dom::Dom, mut node_id: usize, out: &mut String) {
    let mut chain: Vec<String> = Vec::new();
    loop {
        if node_id >= dom.nodes.len() {
            break;
        }
        let node = &dom.nodes[node_id];
        match &node.node_type {
            dom::NodeType::Element { tag, attrs } => {
                let mut s = String::from(tag.tag_name());
                if let Some(id) = devtools_attr_value(attrs, "id") {
                    s.push('#');
                    s.push_str(id);
                }
                if let Some(classes) = devtools_attr_value(attrs, "class") {
                    for class in classes.split_whitespace().take(2) {
                        s.push('.');
                        s.push_str(class);
                    }
                }
                chain.push(s);
            }
            dom::NodeType::Comment(_) => chain.push(String::from("#comment")),
            dom::NodeType::Text(_) => chain.push(String::from("#text")),
        }
        match node.parent {
            Some(parent) => node_id = parent,
            None => break,
        }
    }
    chain.reverse();
    out.push_str("  ");
    for (i, item) in chain.iter().enumerate() {
        if i > 0 {
            out.push_str(" > ");
        }
        out.push_str(item);
    }
    out.push('\n');
}

fn append_devtools_node_syntax(node: &dom::DomNode, out: &mut String) {
    match &node.node_type {
        dom::NodeType::Element { tag, attrs } => {
            out.push_str("  <");
            out.push_str(tag.tag_name());
            for attr in attrs {
                out.push('\n');
                out.push_str("    ");
                out.push_str(&attr.name);
                out.push_str("=\"");
                devtools_push_escaped_preview(out, &attr.value, 160);
                out.push('"');
            }
            out.push_str(if attrs.is_empty() { ">\n" } else { "\n  >\n" });
        }
        dom::NodeType::Comment(text) => devtools_push_escaped_preview(out, text, 300),
        dom::NodeType::Text(text) => {
            out.push_str("  \"");
            devtools_push_escaped_preview(out, text.trim(), 300);
            out.push_str("\"\n");
        }
    }
}

fn devtools_attr_value<'a>(attrs: &'a [dom::Attr], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(name))
        .map(|a| a.value.as_str())
}

fn devtools_push_escaped_preview(out: &mut String, value: &str, max_chars: usize) {
    for c in value.chars().take(max_chars) {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '"' => out.push_str("\\\""),
            _ => out.push(c),
        }
    }
    if value.chars().count() > max_chars {
        out.push_str("...");
    }
}

fn devtools_css_color(c: u32) -> String {
    format!(
        "#{:02X}{:02X}{:02X} / {}",
        (c >> 16) & 0xFF,
        (c >> 8) & 0xFF,
        c & 0xFF,
        (c >> 24) & 0xFF
    )
}

fn devtools_position_name(v: style::Position) -> &'static str {
    match v {
        style::Position::Static => "static",
        style::Position::Relative => "relative",
        style::Position::Absolute => "absolute",
        style::Position::Fixed => "fixed",
        style::Position::Sticky => "sticky",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::BoxType;

    fn find_node_by_id(dom: &dom::Dom, id_value: &str) -> usize {
        dom.nodes
            .iter()
            .position(|node| {
                matches!(
                    &node.node_type,
                    dom::NodeType::Element { attrs, .. }
                        if attrs.iter().any(|a| a.name == "id" && a.value == id_value)
                )
            })
            .expect("node id")
    }

    fn find_layout_box_by_node<'a>(bx: &'a LayoutBox, node_id: usize) -> Option<&'a LayoutBox> {
        if bx.node_id == Some(node_id) {
            return Some(bx);
        }
        bx.children
            .iter()
            .find_map(|child| find_layout_box_by_node(child, node_id))
    }

    fn visible_text_children<'a>(bx: &'a LayoutBox) -> impl Iterator<Item = &'a LayoutBox> {
        bx.children.iter().filter(|child| {
            child
                .text
                .as_ref()
                .map(|text| !text.is_empty())
                .unwrap_or(false)
        })
    }

    #[test]
    fn explicit_background_icon_size_is_preserved() {
        let mut view = WebView::new_headless(300, 120);
        view.set_html_no_js(
            "<a id='brand' style='display:inline-block;width:40px;height:17px;background-image:url(icon.svg);background-position:50% 50%;background-size:40px 20px'></a>"
        );
        let id = find_node_by_id(view.dom().unwrap(), "brand");
        let s = view.resolved_style_ref(id).unwrap();
        assert!(matches!(s.backdrop.background_size, crate::style::BackgroundSizeVal::Explicit(40, 20)));
        assert_eq!((s.backdrop.background_position_x, s.backdrop.background_position_y), (5000, 5000));
        assert!(s.backdrop.background_position_x_is_percent && s.backdrop.background_position_y_is_percent);
    }

    #[test]
    fn background_position_uses_remaining_space_for_percentages_and_keywords() {
        for (position, x, y) in [
            ("center", 30, 15),
            ("25% 80%", 15, 24),
            ("right bottom", 60, 30),
            ("6px 3px", 6, 3),
            ("5000px 0px", 5000, 0),
        ] {
            let mut view = WebView::new_headless(120, 80);
            view.set_html_no_js(&alloc::format!(
                "<style>body{{margin:0}}</style><body><div style='width:80px;height:40px;background-image:url(icon.png);background-size:20px 10px;background-repeat:no-repeat;background-position:{position}'></div></body>"
            ));
            view.add_image("icon.png", alloc::vec![0xffaabbcc; 200], 20, 10);
            view.relayout();
            view.render_viewport_at(0);
            let mut pixels = alloc::vec![0; 120 * 80];
            view.snapshot_viewport_pixels(&mut pixels, 120, 80, 0);
            for (i, px) in pixels.iter().enumerate() {
                let inside = (x..x+20).contains(&(i%120)) && (y..y+10).contains(&(i/120));
                assert_eq!(*px == 0xffaabbcc, inside, "{position} pixel {i}");
            }
        }
    }

    /// Colors at some points of a page 100 pixels wide and 40 high.
    #[cfg(test)]
    fn painted(css: &str, points: &[(usize, usize)]) -> Vec<u32> {
        let mut view = WebView::new_headless(100, 40);
        view.set_html_no_js(&alloc::format!(
            "<style>body{{margin:0;background:#fff}}div{{width:80px;height:40px;box-sizing:border-box;{css}}}</style><body><div></div></body>"
        ));
        assert!(!css.contains("url(") || css.ends_with("background:blue") || view.style_image_urls().any(|(_, src, _)| src == "a.png"), "{css}");
        view.add_image("a.png", alloc::vec![0xffff0000; 200], 20, 10);
        view.relayout();
        view.render_viewport_at(0);
        let mut pixels = alloc::vec![0; 100 * 40];
        view.snapshot_viewport_pixels(&mut pixels, 100, 40, 0);
        points.iter().map(|(x, y)| pixels[y * 100 + x] & 0xffffff).collect()
    }

    #[test]
    fn layered_backgrounds_and_masks_follow_their_shorthands() {
        let (red, blue, green, white) = (0xff0000, 0x0000ff, 0x008000, 0xffffff);
        for (css, points, colors) in [
            ("background:url(a.png)", [(1, 1), (79, 39), (81, 1)], [red, red, white]),
            ("background:blue url(a.png) repeat-y right", [(1, 1), (70, 1), (70, 39)], [blue, red, red]),
            ("background:url(a.png) right 10px bottom 5px no-repeat", [(69, 34), (71, 34), (69, 36)], [red, white, white]),
            ("background:url(a.png) 0 0/50% auto no-repeat", [(39, 19), (41, 19), (39, 21)], [red, white, white]),
            ("background:url(a.png) no-repeat,linear-gradient(blue,blue) 100% 0/10px 10px no-repeat green",
                [(1, 1), (75, 5), (40, 30)], [red, blue, green]),
            ("background:url(a.png);background:blue", [(1, 1), (40, 20), (79, 39)], [blue; 3]),
            ("background:blue;mask:url(a.png) center/20px no-repeat", [(40, 20), (28, 20), (40, 10)], [blue, white, white]),
            ("background:blue;-webkit-mask:url(a.png) 0 0/10px 10px repeat-x", [(1, 1), (79, 9), (1, 11)], [blue, blue, white]),
            // Several masks join, the first one on top.
            ("background:blue;mask:linear-gradient(red,red) 0 0/10px 100% no-repeat,linear-gradient(red,red) 100% 0/10px 100% no-repeat",
                [(5, 20), (40, 20), (75, 20)], [blue, white, blue]),
            ("background:blue;mask:linear-gradient(red,red) 0 0/50px 100% no-repeat exclude,linear-gradient(red,red) 100% 0/50px 100% no-repeat",
                [(5, 20), (40, 20), (75, 20)], [blue, white, blue]),
            ("background:blue;mask:linear-gradient(red,red) 0 0/50px 100% no-repeat,linear-gradient(red,red);mask-composite:intersect",
                [(5, 20), (40, 20), (75, 20)], [blue, blue, white]),
            ("background:blue;-webkit-mask:linear-gradient(red,red),linear-gradient(red,red) 0 0/50px 100% no-repeat;-webkit-mask-composite:source-out",
                [(5, 20), (40, 20), (75, 20)], [white, white, blue]),
            // The usual way to paint a border with a gradient.
            ("padding:4px;background:blue;mask:linear-gradient(#fff 0 0) content-box,linear-gradient(#fff 0 0);mask-composite:exclude",
                [(2, 20), (40, 20), (40, 2)], [blue, white, blue]),
            ("padding:10px;background:url(a.png) content-box no-repeat", [(1, 1), (11, 11), (31, 11)], [white, red, white]),
            ("background:linear-gradient(90deg,red 50%,blue 50%)", [(1, 1), (30, 1), (60, 1)], [red, red, blue]),
            // Each layer has its own area, the color that of the lowest one.
            ("border:4px solid transparent;background:linear-gradient(red,red) padding-box,linear-gradient(blue,blue) border-box",
                [(40, 20), (2, 20), (40, 38)], [red, blue, blue]),
            ("border:4px solid transparent;border-radius:12px;background:linear-gradient(red,red) padding-box,blue border-box",
                [(40, 20), (2, 20), (0, 0)], [red, blue, white]),
        ] {
            assert_eq!(painted(css, &points), colors, "{css}");
        }
    }

    #[test]
    fn shadows_leave_out_the_box_and_follow_their_offset() {
        let (red, white) = (0xff0000, 0xffffff);
        for (css, points, colors) in [
            ("width:40px;height:20px;box-shadow:0 4px red", [(10, 10), (10, 22), (45, 10)], [white, red, white]),
            ("width:40px;height:20px;margin:4px;box-shadow:0 0 0 2px red", [(20, 10), (3, 10), (20, 25)], [white, red, red]),
            ("box-shadow:inset 0 -3px red", [(10, 38), (10, 1), (1, 20)], [red, white, white]),
            ("border:2px solid white;box-shadow:inset 3px 0 red", [(3, 20), (1, 20), (77, 20)], [red, white, white]),
        ] {
            assert_eq!(painted(css, &points), colors, "{css}");
        }
    }

    /// Grey values beside a white box as Chrome paints them.
    #[test]
    fn blurred_shadows_fade_like_a_gaussian() {
        for (css, distances, expected) in [
            ("0 0 40px rgba(0,0,0,.3)", [1, 13, 25, 37, 46], [218, 235, 247, 253, 255]),
            ("0 4px 24px 8px rgba(0,0,0,.2)", [1, 10, 19, 28, 37], [218, 232, 245, 253, 255]),
            ("0 0 4px rgba(0,0,0,.5)", [1, 4, 7, 10, 13], [203, 249, 255, 255, 255]),
        ] {
            for radius in [0, 12] {
                let css = alloc::format!("position:absolute;left:50px;top:-50px;width:100px;height:120px;\
                    background:#fff;border-radius:{radius}px;box-shadow:{css}");
                let points = distances.map(|distance| (50 - distance, 14));
                for (shown, wanted) in painted(&css, &points).into_iter().zip(expected) {
                    assert!((shown as u8).abs_diff(wanted) <= 1, "{css}: {} instead of {wanted}", shown as u8);
                }
            }
        }
    }

    #[test]
    fn inline_elements_paint_one_box_per_line() {
        let mut view = WebView::new_headless(200, 200);
        view.set_html_no_js(
            "<style>body{margin:0;font-size:16px}b{border:2px solid red;padding:3px 5px;margin:0 7px}</style>\
             <p id=p style='width:90px;margin:0'>x <b id=b>eins zwei drei vier</b> y</p>",
        );
        let id = find_node_by_id(view.dom().unwrap(), "b");
        let block = find_node_by_id(view.dom().unwrap(), "p");
        let block = find_layout_box_by_node(view.layout_root_ref().unwrap(), block).unwrap();
        let parts: Vec<_> = block.children.iter()
            .flat_map(|line| line.children.iter().filter(|child| child.node_id == Some(id) && child.text.is_none()))
            .collect();
        assert!(parts.len() > 1);
        let last = parts.len() - 1;
        for (i, part) in parts.iter().enumerate() {
            assert_eq!((part.border_left_width, part.border_right_width),
                (if i == 0 { 2 } else { 0 }, if i == last { 2 } else { 0 }));
            assert_eq!((part.border_top_width, part.padding.top), (2, 3));
            assert!(part.width > 7);
        }
    }

    #[test]
    fn scripts_read_custom_properties_and_styles_of_new_elements() {
        let mut view = WebView::new_headless(300, 100);
        view.set_html_no_js("<style>:root{--w:#fff;--none:initial;--empty: ;--on:var(--empty) 7px;--off:var(--none) 8px}\
            .m{--own: calc( 1px + 2px );color:rgb(1,2,3);display:flex}</style><p id=p></p>");
        view.relayout();
        view.execute_js(&[String::from("const g = (e, p) => '[' + getComputedStyle(e).getPropertyValue(p) + ']';\
            const p = document.getElementById('p'), m = document.createElement('div'); m.className = 'm'; p.append(m);\
            console.log(g(p, '--w'), g(p, '--none'), g(p, '--on'), g(p, '--off'), g(p, '--own'));\
            console.log(g(m, '--own'), g(m, '--w'), g(m, 'color'), g(m, 'display'));")]);
        assert_eq!(view.js_console().join(" "),
            "[#fff] [] [7px] [] [] [calc( 1px + 2px )] [#fff] [rgb(1, 2, 3)] [flex]");
    }

    #[test]
    fn sixteenths_of_a_rem_are_whole_pixels() {
        for (css, width) in [
            ("width:.0625rem", 1), ("width:.8125rem", 13), ("width:1.1875em", 19), ("width:2.3125rem", 37),
            ("width:0;margin-left:-.3125rem;padding-left:.6875rem", 11),
            ("width:0;border-left:.0625rem solid", 1), ("width:0;border-left:.2px solid", 1),
            ("width:0;border-left:1.9px solid", 1), ("width:0;border-left:0 solid", 0),
        ] {
            let mut view = WebView::new_headless(300, 100);
            view.set_html_no_js(&alloc::format!("<div id=a style='{css}'></div>"));
            let id = find_node_by_id(view.dom().unwrap(), "a");
            assert_eq!(find_layout_box_by_node(view.layout_root_ref().unwrap(), id).unwrap().width, width, "{css}");
        }
    }

    #[test]
    fn lines_only_end_at_opportunities_and_show_an_ellipsis() {
        let lines = |css: &str, html: &str| {
            let mut view = WebView::new_headless(300, 200);
            view.set_html_no_js(&alloc::format!(
                "<style>body{{margin:0;font-size:16px}}p{{margin:0;width:120px;{css}}}</style><p id=p>{html}</p>"));
            let id = find_node_by_id(view.dom().unwrap(), "p");
            let block = find_layout_box_by_node(view.layout_root_ref().unwrap(), id).unwrap();
            block.children.iter().filter(|line| line.box_type == BoxType::LineBox).map(|line| {
                line.children.iter().filter_map(|run| run.text.as_deref()).collect::<String>()
            }).collect::<Vec<_>>()
        };
        // Elements do not separate words.
        assert_eq!(lines("", "eins zwei<b>drei</b><i>vier</i>"), ["eins", "zweidreivier"]);
        assert_eq!(lines("white-space:nowrap", "<a>eins zwei drei </a><b>vier fünf</b>").len(), 1);
        let cut = lines("white-space:nowrap;overflow:hidden;text-overflow:ellipsis", "<a>eins zwei drei </a><b>vier fünf</b>");
        assert!(cut.len() == 1 && cut[0].ends_with('…') && cut[0].starts_with("eins"), "{cut:?}");
        assert_eq!(lines("overflow:hidden;text-overflow:ellipsis", "kurz"), ["kurz"]);
        // Spaces at the ends take no room.
        for text in ["\n kurz\n ", "<i> kurz</i> ", "kurz <!-- --> "] {
            assert_eq!(lines("float:left;width:auto;white-space:nowrap;overflow:hidden;text-overflow:ellipsis", text), ["kurz"]);
        }
    }

    #[test]
    fn declared_shadow_trees_render_and_are_taken_over_by_scripts() {
        let mut view = WebView::new_headless(300, 200);
        view.set_html_no_js("<x-a id=a><template shadowrootmode=open><style>b{display:block;width:90px}</style>\
            <b><!--m--><slot></slot></b></template>text</x-a><template id=t shadowrootmode=no><i></i></template>");
        let width = |view: &WebView| {
            let dom = view.dom().unwrap();
            let bold = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(dom::Tag::B)).unwrap();
            find_layout_box_by_node(view.layout_root_ref().unwrap(), bold).map(|bx| (bx.width, bx.height > 10))
        };
        assert_eq!(width(&view), Some((90, true)));
        view.execute_js(&[String::from("
            const a = document.getElementById('a'), root = a.shadowRoot;
            console.log(root.mode, root.host === a, root.querySelectorAll('b').length, a.childNodes.length,
                root.querySelector('b').firstChild.nodeType, document.querySelectorAll('b, template').length);
            const same = a.attachShadow({mode: 'open'});
            console.log(same === root, root.childNodes.length);
        ")]);
        assert_eq!(view.js_console(), ["open true 1 1 8 1", "true 0"]);
    }

    #[test]
    fn stretched_lines_and_items_place_their_children() {
        let mut view = WebView::new_headless(600, 400);
        view.set_html_no_js(r#"<style>body{margin:0}div{display:flex}b{display:block;width:10px;height:10px}</style>
            <div style="flex-wrap:wrap;height:80px"><b></b><div id=a style="flex-wrap:wrap;align-items:center"><b id=b></b></div></div>
            <div><b style="height:100px"></b><div id=c style="flex-direction:column"><b></b><b id=d style="margin-top:auto"></b></div></div>
            <div style="flex-wrap:wrap;height:60px;width:20px;align-content:space-between"><b></b><b></b><b id=e></b></div>
            <p id=f style="margin:0;white-space:pre-line;line-height:20px">x  y
            z</p>"#);
        let rect = |name: &str| {
            let dom = view.dom().unwrap();
            view.node_bounds((0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap()).unwrap()
        };
        assert_eq!(rect("a"), (10, 0, 10, 80));
        assert_eq!(rect("b"), (10, 35, 10, 10));
        assert_eq!(rect("c"), (10, 80, 10, 100));
        assert_eq!(rect("d"), (10, 170, 10, 10));
        assert_eq!(rect("e"), (0, 230, 10, 10));
        assert_eq!(rect("f").3, 40);
    }

    #[test]
    fn inline_boxes_ignore_their_width_but_items_take_it() {
        let mut view = WebView::new_headless(600, 200);
        view.set_html_no_js(r#"<style>s{width:7px;height:9px}</style><div style="display:flex">
            <div id=a><a style="display:inline-block"><s>long label</s></a></div><s id=b>x</s>
            <div id=c><p style="display:inline-flex"><s>x</s></p></div></div>"#);
        let width = |name: &str| {
            let dom = view.dom().unwrap();
            let id = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap();
            find_layout_box_by_node(view.layout_root_ref().unwrap(), id).unwrap().width
        };
        assert!(width("a") > 40, "{}", width("a"));
        assert_eq!((width("b"), width("c")), (7, 7));
    }

    #[test]
    fn positioned_boxes_refer_to_their_inline_element() {
        let html = r#"<style>body{margin:0;font:16px/20px Ahem} i{position:absolute} s{text-decoration:none}</style>
            <p style="margin:0">ab<span style="position:relative">cd<i id=a style="left:0;top:100%;width:100%;height:3px"></i
            ></span><span style="position:relative"><i id=b style="right:-10px;top:2px;width:5px;height:5px"></i></span
            >ef<s><i id=c style="display:block;width:4px;height:4px"></i></s>gh</p>"#;
        fn place(bx: &LayoutBox, id: usize, x: i32, y: i32) -> Option<[i32; 4]> {
            let (x, y) = (x + bx.x, y + bx.y);
            if bx.node_id == Some(id) {
                return Some([x, y, bx.width, bx.height]);
            }
            bx.children.iter().find_map(|child| place(child, id, x, y))
        }
        let mut view = WebView::new_headless(400, 200);
        view.set_html_no_js(html);
        let rect = |view: &WebView, name: &str| {
            let dom = view.dom().unwrap();
            let id = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap();
            place(view.layout_root_ref().unwrap(), id, 0, 0).unwrap()
        };
        let [x, y, width, height] = rect(&view, "a");
        assert!(x > 0 && width > 0 && (14..=22).contains(&y), "{x} {y} {width}");
        assert_eq!(height, 3);
        assert_eq!(rect(&view, "b")[0], x + width + 10 - 5);
        // The static position of a block is below the text before it.
        assert_eq!(rect(&view, "c"), [0, 20, 4, 4]);
    }

    #[test]
    fn logical_sizes_and_edges_follow_the_physical_ones() {
        let mut view = WebView::new_headless(600, 200);
        view.set_html_no_js("<style>body{margin:0}#a{inline-size:10px;min-inline-size:50%;padding-inline:8px 16px;\
            margin-block:3px 5px;border-inline-end:4px solid red;border-block-width:1px 2px;border-block-style:solid}\
            #f{float:right;width:40px}#f td{padding:0}#f i{display:block;width:100px}</style>\
            <div id=a></div><table id=f cellspacing=0><tr><td><i></i></table>");
        let dom = view.dom().unwrap();
        let find = |id| find_layout_box_by_node(view.layout_root_ref().unwrap(), find_node_by_id(dom, id)).unwrap();
        let a = find("a");
        assert_eq!((a.width, a.height, a.y), (300 + 24 + 4, 3, 0));
        // A table is never narrower than its content.
        assert_eq!((find("f").x, find("f").width), (500, 100));
    }

    #[test]
    fn generated_content_is_a_flex_item() {
        let mut view = WebView::new_headless(300, 100);
        view.set_html_no_js(
            "<style>body{margin:0}div{display:flex;gap:10px;width:300px}i{width:50px;height:10px}\
             .a::before{content:'';width:16px;height:16px;margin-right:4px}\
             .b{justify-content:space-between}.b::before,.b::after{content:''}</style>\
             <div class=a><i id=a></i></div><div class=b><i id=b></i></div>",
        );
        let x = |name| {
            let id = find_node_by_id(view.dom().unwrap(), name);
            find_layout_box_by_node(view.layout_root_ref().unwrap(), id).unwrap().x
        };
        assert_eq!((x("a"), x("b")), (30, 125));
    }

    #[test]
    fn negative_text_indent_only_offsets_the_first_line() {
        let mut view = WebView::new_headless(640, 480);
        view.set_html_no_js(
            "<a id='brand' style='display:inline-block;width:90px;overflow:hidden;text-indent:-10000px'>Logo<br>Next</a>"
        );
        let id = find_node_by_id(view.dom().unwrap(), "brand");
        let link = find_layout_box_by_node(view.layout_root_ref().unwrap(), id).unwrap();
        let mut text = link.children.iter().flat_map(visible_text_children);
        assert_eq!(text.next().unwrap().x, -10000);
        assert_eq!(text.next().unwrap().x, 0);
    }

    #[test]
    fn dark_canvas_restyles_default_body_text() {
        let mut view = WebView::new_headless(640, 480);
        view.set_html_no_js("<html><body><h1 id='heading'>Heading</h1><p id='explicit' style='color:#123456'>Explicit</p></body></html>");
        view.execute_js(&[String::from("document.documentElement.style.setProperty('color-scheme', 'dark')")]);
        view.relayout();
        let dom = view.dom().unwrap();
        let heading = find_node_by_id(dom, "heading");
        let explicit = find_node_by_id(dom, "explicit");
        assert_eq!(view.resolved_style_ref(heading).unwrap().color, 0xFFFFFFFF);
        assert_eq!(view.resolved_style_ref(explicit).unwrap().color, 0xFF123456);
    }

    #[test]
    fn unknown_keywords_leave_the_earlier_value() {
        let mut view = WebView::new_headless(640, 480);
        view.set_html_no_js("<style>p{white-space:pre-wrap;white-space:-moz-pre-wrap!important;white-space:-o-pre-wrap;\
            text-align:right;text-align:middle;display:flex;display:-ms-flexbox}button{display:inline}</style><p id=p>a</p><button id=b>b</button>");
        let style = |id| view.resolved_style_ref(find_node_by_id(view.dom().unwrap(), id)).unwrap();
        let p = style("p");
        assert!(p.white_space == style::WhiteSpace::PreWrap && p.text_align == style::TextAlignVal::Right);
        assert!(p.display == style::Display::Flex && style("b").display == style::Display::InlineBlock);
    }

    #[test]
    fn link_matches_what_has_an_address() {
        let mut view = WebView::new_headless(640, 480);
        view.set_html_no_js("<style>a:link,a:visited{color:#010203}#c a:any-link{color:#040506}a:not(:link){color:#070809}</style>\
            <a id=a href=x>a</a><a id=b>b</a><p id=c><a id=d href=y>d</a></p>");
        let color = |view: &WebView, id| view.resolved_style_ref(find_node_by_id(view.dom().unwrap(), id)).unwrap().color & 0xFFFFFF;
        assert_eq!(["a", "b", "d"].map(|id| color(&view, id)), [0x010203, 0x070809, 0x040506]);
        view.execute_js(&[String::from("a.removeAttribute('href');b.href='z'")]);
        view.relayout();
        assert_eq!(["a", "b", "d"].map(|id| color(&view, id)), [0x070809, 0x010203, 0x040506]);
    }

    #[test]
    fn light_dark_follows_the_scheme_of_the_element() {
        let mut view = WebView::new_headless(640, 480);
        view.set_html_no_js("<style>:root{color-scheme:light;--c:light-dark(rgb(1, 2, 3), var(--d));--d:#040506}\
            p{background:light-dark(#111111,#222222);border:1px solid light-dark(#333333,#444444);color:var(--c)}\
            #i{color-scheme:dark}#x{background-color:light-dark(red)}</style>\
            <main><p id=p>a</p><p id=i><b id=b style='background-color:LIGHT-DARK(#111111, #222222)'>b</b></p><u id=x>c</u></main>");
        let look = |view: &WebView, id| {
            let style = view.resolved_style_ref(find_node_by_id(view.dom().unwrap(), id)).unwrap();
            (style.background_color & 0xFFFFFF, style.color & 0xFFFFFF)
        };
        assert_eq!(look(&view, "p"), (0x111111, 0x010203));
        assert_eq!(look(&view, "i"), (0x222222, 0x040506));
        assert_eq!(look(&view, "b").0, 0x222222);
        assert_eq!(view.resolved_style_ref(find_node_by_id(view.dom().unwrap(), "x")).unwrap().background_color, 0);
        view.execute_js(&[String::from("document.documentElement.style.colorScheme = 'dark'")]);
        view.relayout();
        assert_eq!(look(&view, "p"), (0x222222, 0x040506));
    }

    #[test]
    fn the_page_background_comes_from_html_then_body_then_the_embedder() {
        let color = |html: &str| {
            let dom = html::parse(html);
            let (styles, _) = style::resolve_styles(&dom, &[], 640, 480, &mut Vec::new());
            resolve_root_background_color(&dom, &styles, 0xFF181818)
        };
        assert_eq!(color("<html><body>x"), 0xFF181818);
        assert_eq!(color("<html><body style='background:#123456'>x"), 0xFF123456);
        assert_eq!(color("<html style='background:#abcdef'><body style='background:#123456'>x"), 0xFFABCDEF);
    }

    #[test]
    fn dark_canvas_defaults_preserve_author_colors() {
        let dom = html::parse(
            "<html style='color-scheme:dark'><body><p id='plain'>plain</p><p id='colored' style='color:#123456'>colored</p></body></html>",
        );
        let (styles, _) = style::resolve_styles(&dom, &[], 640, 480, &mut Vec::new());
        assert_eq!(resolve_root_background_color(&dom, &styles, 0xFFFFFFFF), 0xFF1C1B22);
        assert_eq!(styles[find_node_by_id(&dom, "plain")].color, 0xFFFFFFFF);
        assert_eq!(styles[find_node_by_id(&dom, "colored")].color, 0xFF123456);

        let dom = html::parse("<html style='color-scheme:dark;color:black;background:white'><body><p id='plain'>plain</p></body></html>");
        let (styles, _) = style::resolve_styles(&dom, &[], 640, 480, &mut Vec::new());
        assert_eq!(resolve_root_background_color(&dom, &styles, 0xFFFFFFFF), 0xFFFFFFFF);
        assert_eq!(styles[find_node_by_id(&dom, "plain")].color, 0xFF000000);
    }

    #[test]
    fn navigation_drops_old_styles_and_per_node_effects() {
        let mut view = WebView::new_headless(640, 480);
        view.set_html_dom_only("<div id='card' style='width:100px;height:20px'>first</div>");
        view.relayout();
        let card = find_node_by_id(view.dom().unwrap(), "card");
        let old_styles = Arc::downgrade(&view.prev_styles);
        // Model the last animation tick before a navigation. Node indices
        // are local to the document and can immediately be recycled.
        view.anim_overrides.push((card, css::parse_inline_style("width: 1px")));
        view.scroll_offsets.push((card, 450, 0));
        view.navigate_clear();
        assert!(old_styles.upgrade().is_none());
        assert!(view.scroll_offsets.is_empty());
        view.set_html_dom_only("<div id='card' style='width:300px;height:20px'>second</div>");
        view.relayout();
        assert_eq!(view.node_bounds(card).unwrap().2, 300);
    }

    #[test]
    fn inline_wrap_discards_space_after_overwide_word() {
        let mut wv = WebView::new(220, 160);
        wv.set_url("https://example.test/");
        wv.set_html_no_js(
            r#"
            <html><body>
              <div id="item"><a id="topic">abcdefghij &amp; xyz</a></div>
            </body></html>
            "#,
        );
        wv.add_stylesheet(
            r#"
            body { margin: 0; }
            #item { width: 80px; }
            #topic {
                display: block;
                width: 80px;
                font-family: Ahem;
                font-size: 10px;
                line-height: 12px;
            }
            "#,
        );
        wv.relayout();

        let topic = {
            let dom = wv.dom().expect("dom");
            find_node_by_id(dom, "topic")
        };
        let root = wv.layout_root_ref().expect("layout root");
        let bx = find_layout_box_by_node(root, topic).expect("topic layout box");
        let lines: Vec<&LayoutBox> = bx
            .children
            .iter()
            .filter(|child| child.box_type == BoxType::LineBox)
            .collect();
        assert!(lines.len() >= 2, "expected wrapped inline content");

        for line in lines {
            if let Some(first) = visible_text_children(line).next() {
                assert_ne!(first.text.as_deref(), Some(" "));
            }
            let mut prev_end = i32::MIN;
            for child in visible_text_children(line).filter(|child| {
                child
                    .text
                    .as_ref()
                    .map(|text| !text.trim().is_empty())
                    .unwrap_or(false)
            }) {
                assert!(
                    child.x >= prev_end,
                    "text run {:?} overlaps previous run on the same line",
                    child.text
                );
                prev_end = child.x + child.width;
            }
        }
    }

    #[test]
    fn flex_item_max_content_honors_descendant_min_width() {
        let mut wv = WebView::new(320, 160);
        wv.set_url("https://example.test/");
        wv.set_html_no_js(
            r#"
            <html><body>
              <ul id="bar">
                <li id="item">
                  <button id="nav-button" class="nav_btn">
                    <span>X</span>
                  </button>
                </li>
              </ul>
            </body></html>
            "#,
        );
        wv.add_stylesheet(
            r#"
            body { margin: 0; }
            #bar {
                display: flex;
                width: 120px;
                margin: 0;
                padding: 0;
                list-style: none;
            }
            #item { margin-left: 32px; }
            .nav_btn {
                display: flex;
                flex-direction: column;
                width: 100%;
                min-width: 48px;
                height: 48px;
                padding: 0;
                border: 0;
            }
            "#,
        );
        wv.relayout();

        let (bar, item, button) = {
            let dom = wv.dom().expect("dom");
            (
                find_node_by_id(dom, "bar"),
                find_node_by_id(dom, "item"),
                find_node_by_id(dom, "nav-button"),
            )
        };
        let style = wv.resolved_style_ref(button).expect("button style");
        assert_eq!(style.min_width, 48);
        assert!(matches!(style.display, Display::Flex));
        assert_eq!(style.width_pct, Some(10_000));

        let root = wv.layout_root_ref().expect("layout root");
        let bar_bx = find_layout_box_by_node(root, bar).expect("bar layout box");
        let item_bx = find_layout_box_by_node(root, item).expect("item layout box");
        let bx = find_layout_box_by_node(root, button).expect("button layout box");
        assert_eq!(bar_bx.width, 120);
        assert_eq!(item_bx.width, 48);
        assert_eq!(bx.width, 48);
    }

    #[test]
    fn progress_control_respects_author_size_and_value_ratio() {
        let mut wv = WebView::new(500, 160);
        wv.set_url("https://browserbench.org/Speedometer3.1/");
        wv.set_html_no_js(
            r#"
            <html><body>
              <div id="track"><progress id="progress-completed" max="580" value="290"></progress></div>
            </body></html>
            "#,
        );
        wv.add_stylesheet(
            r#"
            body { margin: 0; }
            #track { width: 400px; }
            #progress-completed {
                width: 100%;
                height: 6px;
                appearance: none;
                border: none;
            }
            "#,
        );
        wv.relayout();

        let progress = {
            let dom = wv.dom().expect("dom");
            find_node_by_id(dom, "progress-completed")
        };
        let root = wv.layout_root_ref().expect("layout root");
        let bx = find_layout_box_by_node(root, progress).expect("progress layout box");

        assert!(matches!(bx.form_field, Some(FormFieldKind::Progress)));
        assert_eq!(bx.width, 400);
        assert_eq!(bx.height, 6);
        assert_eq!(bx.form.value.as_deref(), Some("500"));
    }

    #[test]
    fn js_inserted_elements_are_restyled_against_external_css() {
        let mut wv = WebView::new(800, 600);
        wv.set_url("https://example.test/");
        wv.set_html_no_js("<html><body><div id=\"root\"></div></body></html>");
        wv.add_stylesheet(
            r#"
            .text-white { color: #fff; }
            .surface { background-color: #020617; }
            .hero { font-size: 48px; display: flex; }
            "#,
        );
        wv.relayout();

        assert!(wv.execute_js(&[String::from(
            r#"
            const el = document.createElement('h1');
            el.id = 'hero';
            el.className = 'text-white surface hero';
            el.textContent = 'CoreVM';
            document.getElementById('root').appendChild(el);
            "#,
        )]));

        let hero = {
            let dom = wv.dom().expect("dom");
            find_node_by_id(dom, "hero")
        };
        let style = wv.resolved_style_ref(hero).expect("computed style");

        assert_eq!(style.color, 0xFFFFFFFF);
        assert_eq!(style.background_color, 0xFF020617);
        assert_eq!(style.font_size.px(), 48);
        assert!(matches!(style.display, Display::Flex));
    }

    #[test]
    fn author_layered_css_overrides_browser_defaults() {
        let mut wv = WebView::new(1280, 900);
        wv.set_url("https://example.test/");
        wv.set_html_no_js(
            r##"<html><body class="text-white"><h1 id="hero" class="text-8xl">CoreVM</h1><a id="link" href="#">Link</a></body></html>"##,
        );
        wv.add_stylesheet(
            r#"
            @layer theme {
                :root { --text-8xl: 6rem; --color-white: #fff; }
            }
            @layer base {
                h1, h2, h3, h4, h5, h6 { font-size: inherit; font-weight: inherit; }
                a { color: inherit; text-decoration: inherit; }
            }
            @layer utilities {
                .text-8xl { font-size: var(--text-8xl); }
                .text-white { color: var(--color-white); }
            }
            "#,
        );
        wv.relayout();

        let (hero, link) = {
            let dom = wv.dom().expect("dom");
            (find_node_by_id(dom, "hero"), find_node_by_id(dom, "link"))
        };
        let hero_style = wv.resolved_style_ref(hero).expect("hero style");
        let link_style = wv.resolved_style_ref(link).expect("link style");

        assert_eq!(hero_style.font_size.px(), 96);
        assert_eq!(link_style.color, 0xFFFFFFFF);
        assert!(matches!(link_style.text_decoration, style::TextDeco::None));
    }

    #[test]
    fn hidden_controls_follow_tree_order_and_disabled_fieldsets() {
        let mut wv = WebView::new(800, 600);
        wv.set_html_no_js(
            r#"<form id="lookup">
                <fieldset disabled>
                    <legend><input type="hidden" name="a" value="first"></legend>
                    <legend><input type="hidden" name="skip" value="second"></legend>
                    <input type="hidden" name="skip" value="disabled">
                </fieldset>
                <input type="hidden" name="skip" form="missing">
                <input type="hidden" name="skip" disabled>
                <template><input type="hidden" name="skip"></template>
                <datalist><input type="hidden" name="skip"></datalist>
                <button id="submit" name="a" value="go">Go</button>
                <div style="display:none"><input type="HIDDEN" name="a" value="last"></div>
            </form>
            <input form="lookup" type="hidden" name="external">"#,
        );
        let submit = find_node_by_id(wv.dom().unwrap(), "submit");
        let data = wv.collect_form_data_for_node(submit);
        let pairs: Vec<_> = data.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(
            pairs,
            [("a", "first"), ("a", "go"), ("a", "last"), ("external", "")]
        );
    }

    #[test]
    fn controls_can_be_associated_with_form_attribute() {
        let mut wv = WebView::new(800, 600);
        wv.set_url("https://example.test/");
        wv.set_html_no_js(
            r#"
            <html><body>
              <form id="search" action="/search"></form>
              <input id="q" name="q" form="search" value="test">
              <button id="go" form="search">Search</button>
            </body></html>
            "#,
        );

        let dom = wv.dom().expect("dom");
        let form = find_node_by_id(dom, "search");
        let input = find_node_by_id(dom, "q");
        let button = find_node_by_id(dom, "go");

        assert_eq!(WebView::find_form_for_node_in_dom(dom, input), Some(form));
        assert_eq!(WebView::find_form_for_node_in_dom(dom, button), Some(form));
        assert_eq!(
            wv.form_action_for_node(button),
            Some((
                String::from("/search"),
                String::from("GET"),
                String::from("application/x-www-form-urlencoded"),
            ))
        );
    }

    #[test]
    fn only_real_submit_buttons_submit_forms() {
        let mut wv = WebView::new(800, 600);
        wv.set_url("https://example.test/");
        wv.set_html_no_js(
            r#"
            <html><body>
              <form id="f" action="/search">
                <input id="plain" type="button" value="Plain">
                <button id="button" type="button">No submit</button>
                <button id="submit">Submit</button>
              </form>
            </body></html>
            "#,
        );
        wv.relayout();

        let dom = wv.dom().expect("dom");
        let plain = find_node_by_id(dom, "plain");
        let button = find_node_by_id(dom, "button");
        let submit = find_node_by_id(dom, "submit");

        assert!(!wv.node_is_submit_button(plain));
        assert!(!wv.node_is_submit_button(button));
        assert!(wv.node_is_submit_button(submit));
    }

    #[test]
    fn search_input_respects_author_chrome() {
        let mut view = WebView::new_headless(800, 600);
        view.set_html_no_js(r#"<body>
          <input type=search id=plain>
          <input type=search id=custom style="-webkit-appearance:none;background:transparent">
          <input type=search id=rounded style="display:block;border-radius:6px">
          <input type=search id=solid style="background-color:#ffeedd">
        </body>"#);
        view.relayout();
        let dom = view.dom().unwrap();
        let root = view.layout_root_ref().unwrap();
        for id in ["plain", "custom", "rounded", "solid"] {
            let bx = find_layout_box_by_node(root, find_node_by_id(dom, id)).unwrap();
            assert!(matches!(bx.form_field, Some(FormFieldKind::TextInput)));
            assert_eq!(bx.native_look, id == "plain", "{id}");
        }
    }

    #[test]
    fn block_textarea_keeps_resolved_width() {
        let mut view = WebView::new_headless(900, 547);
        view.set_html_no_js(r#"<style>
            section {width:420px}
            textarea {display:block; box-sizing:border-box; padding:4px; border:2px solid teal}
            #fill {width:100%}
            #part {width:calc(50% - 10px)}
            #bound {width:100%; max-width:320px}
            #grow {flex:1; min-width:0}
        </style><body><section>
          <textarea id=fill name=q rows=1></textarea>
          <textarea id=part></textarea>
          <textarea id=bound></textarea>
          <div style="display:flex"><textarea id=grow></textarea><div style="width:60px"></div></div>
        </section></body>"#);
        view.relayout();
        let dom = view.dom().unwrap();
        let root = view.layout_root_ref().unwrap();
        for (id, width) in [("fill", 420), ("part", 200), ("bound", 320), ("grow", 360)] {
            let bx = find_layout_box_by_node(root, find_node_by_id(dom, id)).unwrap();
            assert_eq!(bx.width, width, "{id}");
        }
    }

    #[test]
    fn search_textarea_is_single_line_submit_control() {
        let mut wv = WebView::new(800, 600);
        wv.set_url("https://www.google.de/");
        wv.set_html_no_js(
            r#"
            <html><body>
              <form id="f" action="/search">
                <textarea id="q" name="q" rows="1"></textarea>
                <input id="go" type="submit" value="Google Suche">
              </form>
            </body></html>
            "#,
        );
        wv.relayout();

        let dom = wv.dom().expect("dom");
        let q = find_node_by_id(dom, "q");
        let root = wv.layout_root_ref().expect("layout root");
        let bx = find_layout_box_by_node(root, q).expect("query layout box");

        assert!(matches!(bx.form_field, Some(FormFieldKind::TextInput)));
        assert!(!bx.form.is_search);
        assert!(bx.height <= 40);
    }

    #[test]
    fn nested_control_hover_enters_and_leaves_each_boundary_once() {
        let mut view = WebView::new_headless(300, 240);
        view.set_html_no_js(r#"<div id="bar"><span id="one">a</span><span id="two">b</span></div>"#);
        view.execute_js(&[String::from(r#"
            for (const id of ['bar','one','two']) {
                const el = document.getElementById(id);
                el.addEventListener('mouseenter', e => console.log('+'+e.target.id));
                el.addEventListener('mouseleave', e => console.log('-'+e.target.id));
            }
        "#)]);
        let dom = view.dom().unwrap();
        let find = |name| (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(name)).unwrap();
        let (one, two) = (Some(find("one")), Some(find("two")));
        let at = hover::MouseAt { x: 1, y: 1, scroll: 0, pressed: false, clicks: 0 };
        for target in [one, two, None] {
            view.move_mouse(target, at);
        }
        assert_eq!(view.js_console().join(" "), "+bar +one -one +two -two -bar");
    }

    #[test]
    fn dynamic_hover_state_restyles_cache_and_matches_ancestors() {
        let mut wv = WebView::new(800, 600);
        wv.set_url("https://example.test/");
        wv.set_html_no_js(
            r#"
            <html><body>
              <div id="menu">
                <span id="item">Products</span>
                <div id="panel">Mega menu</div>
              </div>
            </body></html>
            "#,
        );
        wv.add_stylesheet(
            r#"
            #panel { display: none; }
            #menu:hover #panel { display: block; }
            "#,
        );
        wv.relayout();

        let (item, panel) = {
            let dom = wv.dom().expect("dom");
            (find_node_by_id(dom, "item"), find_node_by_id(dom, "panel"))
        };

        assert!(matches!(
            wv.resolved_style_ref(panel).expect("panel before").display,
            Display::None
        ));

        assert!(wv.set_hovered_node(Some(item)));

        assert!(matches!(
            wv.resolved_style_ref(panel).expect("panel after").display,
            Display::Block
        ));
    }

    #[test]
    fn icon_button_keeps_its_label_and_does_not_navigate_to_a_script_url() {
        let mut view = WebView::new_headless(400, 200);
        view.set_html_no_js(r#"<style>body{margin:0}
          #icon{display:block;width:20px;height:20px;position:relative}
          #icon::after{position:absolute;top:100%;content:attr(aria-label);white-space:nowrap;padding:10px 15px}
        </style><body><a id=icon href=" JaVaScRiPt:void(0)" aria-label="Settings and Quick Links"></a>
        <a id=article href="/javascript:guide">Guide</a></body>"#);
        let dom = view.dom().unwrap();
        let icon = find_node_by_id(dom, "icon");
        let bx = find_layout_box_by_node(view.layout_root.as_ref().unwrap(), icon).unwrap();
        let label = bx.children.iter().find(|c| c.is_out_of_flow).unwrap();
        assert!(label.width > 100);
        assert_eq!(view.link_url_for_node(icon), None);
        assert_eq!(view.link_url_for_node(find_node_by_id(dom,"article")), Some("/javascript:guide"));
    }

    #[test]
    fn out_of_flow_generated_backplate_does_not_push_siblings_on_button_update() {
        let mut view = WebView::new_headless(400, 240);
        view.set_html_no_js(r#"<style>body{margin:0}
            #row{position:relative;height:136px}
            #row::before{content:'';position:absolute;inset:0;background:red;z-index:-1}
            #prev{position:absolute;top:50%;height:20px;width:20px}
            #prev.off{pointer-events:none}
            #pane{height:136px;overflow:hidden}
        </style><body><div id=row><div id=nav><div id=prev class=off></div></div><div id=pane></div></div></body>"#);
        let pane = find_node_by_id(view.dom().unwrap(), "pane");
        let check = |view: &WebView| {
            let root = view.layout_root.as_ref().unwrap();
            assert_eq!(find_layout_box_by_node(root, pane).unwrap().y, 0);
            assert_eq!(view.hit_test_node_viewport(80, 60, 0), Some(pane));
        };
        check(&view);
        assert!(view.execute_js(&[String::from("document.getElementById('prev').className='on'")]));
        check(&view);
    }

    #[test]
    fn fixed_dialog_keeps_viewport_geometry_after_wrapper_mutation() {
        let mut view = WebView::new_headless(900, 600);
        view.set_html_no_js(r#"<html><body style="margin:0"><div id="article" style="height:12000px"></div><div id="wrap">
            <div id="shade" style="position:fixed;top:0;left:0;width:100%;height:100%"></div>
            <div id="dialog" style="position:fixed;top:15%;left:0;right:0;margin:0 auto;width:600px;height:340px"></div>
        </div></body></html>"#);
        view.relayout();
        let dom = view.dom().unwrap();
        let dialog = find_node_by_id(dom, "dialog");
        let shade = find_node_by_id(dom, "shade");
        let check = |view: &WebView| {
            let root = view.layout_root.as_ref().unwrap();
            let panel = find_layout_box_by_node(root, dialog).unwrap();
            assert_eq!((panel.x, panel.y), (150, 90));
            assert_eq!(find_layout_box_by_node(root, shade).unwrap().height, 600);
            assert_eq!(view.hit_test_node_viewport(350, 200, 0), Some(dialog));
        };
        check(&view);
        assert!(view.execute_js(&[String::from(
            "document.getElementById('wrap').style.height='1px'",
        )]));
        check(&view);
        // A structural change in a sibling can also rebuild all children.
        assert!(view.execute_js(&[String::from(
            "document.getElementById('article').innerHTML='<p>Title</p>';
             document.getElementById('wrap').style.height='2px'",
        )]));
        check(&view);
    }

    #[test]
    fn wheel_scrolls_fixed_dialog_and_moves_hit_targets() {
        let mut view = WebView::new(500, 300);
        view.set_html_no_js(r#"<html><body>
            <div id="modal" style="position:fixed;top:0;left:0;width:400px;height:300px;overflow-y:auto">
              <div id="first" style="height:450px"></div>
              <div id="last" style="height:50px"></div>
            </div></body></html>"#);
        view.relayout();
        let dom = view.dom().unwrap();
        let first = find_node_by_id(dom, "first");
        let last = find_node_by_id(dom, "last");
        let modal = find_node_by_id(dom, "modal");
        assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(first));
        assert!(!view.scroll_overflow_at(470, 280, 60));
        assert!(view.scroll_overflow_at(40, 280, 600));
        assert_eq!(view.current_scroll_offsets_for_node(modal), (200, 0));
        assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(last));
        assert!(!view.scroll_overflow_at(40, 280, 60));
        assert!(view.scroll_overflow_at(40, 280, -600));
        assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(first));
    }

    #[test]
    fn wheel_scrolls_retained_overflow_while_script_worker_owns_document() {
        let mut view = WebView::new_headless(500, 300);
        view.set_html_no_js(r#"<body>
            <div style="position:fixed;top:0;left:0;width:400px;height:300px;overflow:auto">
              <div id="first" style="height:450px"></div>
              <div id="last" style="height:50px"></div>
            </div></body>"#);
        let first = find_node_by_id(view.dom().unwrap(), "first");
        let last = find_node_by_id(view.dom().unwrap(), "last");
        let worker = view.take_js_execution_state().unwrap();
        assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(first));
        assert!(!view.scroll_overflow_at(470, 280, 60));
        assert!(view.scroll_overflow_at(40, 280, 600));
        assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(last));
        view.finish_js_execution_state(worker);
        assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(last));
        assert!(view.scroll_overflow_at(40, 280, -600));
        assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(first));
    }

    #[test]
    fn pointer_events_none_hit_testing_passes_through_overlay() {
        let mut wv = WebView::new(800, 600);
        wv.set_url("https://example.test/");
        wv.set_html_no_js(
            r#"
            <html><body>
              <div id="under"></div>
              <div id="cover"><span id="cover-child"></span></div>
            </body></html>
            "#,
        );
        wv.add_stylesheet(
            r#"
            body { margin: 0; }
            #under, #cover {
              position: absolute;
              left: 0;
              top: 0;
              width: 120px;
              height: 120px;
            }
            #under { background: #0a0; }
            #cover { pointer-events: none; z-index: 10; background: rgba(0, 0, 0, .4); }
            #cover-child { display: block; width: 100%; height: 100%; }
            "#,
        );
        wv.relayout();

        let (under, cover_child) = {
            let dom = wv.dom().expect("dom");
            (
                find_node_by_id(dom, "under"),
                find_node_by_id(dom, "cover-child"),
            )
        };

        assert!(matches!(
            wv.resolved_style_ref(cover_child)
                .expect("cover child style")
                .pointer_events,
            style::PointerEventsVal::None
        ));
        assert_eq!(wv.hit_test_node_viewport(10, 10, 0), Some(under));
    }
}

/// One sheet for all pages, frames and measuring copies. Sheets count as equal
/// by their address, so a copy with its own would have to style everything again.
fn default_stylesheet() -> &'static css::Stylesheet {
    use core::sync::atomic::{AtomicPtr, Ordering};
    fn shareable<T: Sync>(value: &'static T) -> &'static T {
        value
    }
    static SHEET: AtomicPtr<css::Stylesheet> = AtomicPtr::new(core::ptr::null_mut());
    let mut sheet = SHEET.load(Ordering::Acquire);
    if sheet.is_null() {
        let own = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(parse_default_stylesheet()));
        sheet = match SHEET.compare_exchange(core::ptr::null_mut(), own, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => own,
            Err(first) => {
                // Another thread was faster. Nobody has seen this one.
                drop(unsafe { alloc::boxed::Box::from_raw(own) });
                first
            }
        };
    }
    // Never freed and never changed from here on.
    shareable(unsafe { &*sheet })
}

fn parse_default_stylesheet() -> css::Stylesheet {
    let mut sheet = css::parse_stylesheet(DEFAULT_CSS);
    sheet.user_agent = true;
    const UA_LAYER: &str = "__anyos_ua_default";
    if !sheet.layer_order.iter().any(|name| name == UA_LAYER) {
        sheet.layer_order.insert(0, String::from(UA_LAYER));
    }
    for rule in &mut sheet.rules {
        rule.layer_name = Some(String::from(UA_LAYER));
        rule.layer_index = Some(0);
    }
    for media_rule in &mut sheet.media_rules {
        for rule in &mut media_rule.rules {
            rule.layer_name = Some(String::from(UA_LAYER));
            rule.layer_index = Some(0);
        }
    }
    sheet
}

/// Browser default CSS, following "Rendering" in the HTML standard (§15.3).
const DEFAULT_CSS: &str = "
head, script, style, link, meta, title, area, base, basefont, datalist, noembed, noframes, param, rp,
audio:not([controls]), dialog:not([open], :popover-open), [popover]:not(:popover-open, dialog[open]) { display: none; }
video { object-fit: contain; }
html, body { display: block; }
body { margin: 8px; }
h1 { font-size: 2em; font-weight: bold; margin: 0.67em 0; }
h2 { font-size: 1.5em; font-weight: bold; margin: 0.83em 0; }
h3 { font-size: 1.17em; font-weight: bold; margin: 1em 0; }
h4 { font-weight: bold; margin: 1.33em 0; }
h5 { font-size: 0.83em; font-weight: bold; margin: 1.67em 0; }
h6 { font-size: 0.67em; font-weight: bold; margin: 2.33em 0; }
p, dl { margin: 1em 0; }
ul, ol, menu, dir { margin: 1em 0; padding-left: 40px; }
menu, dir { display: block; list-style-type: disc; }
ul ul, ul ol, ol ul, ol ol, dl ul, dl ol { margin: 0; }
a[href] { color: #0000ee; text-decoration: underline; }
pre, code, kbd, samp, tt { font-family: monospace; }
pre { margin: 1em 0; }
big { font-size: larger; }
nobr { white-space: nowrap; }
optgroup { font-weight: bold; }
blockquote, figure { margin: 1em 40px; }
hr { margin: 0.5em auto; border: 1px inset gray; }
fieldset { margin: 0 2px; border: 2px groove #c0c0c0; padding: 0.35em 0.75em 0.625em; min-width: min-content; }
legend { padding: 0 2px; }
strong, b { font-weight: bold; }
em, i, cite, dfn, var, address { font-style: italic; }
dialog { left: 0; right: 0; width: fit-content; height: fit-content; margin: auto; border: 3px solid; padding: 1em; }
[popover] {
  position: fixed; left: 0; top: 0; right: 0; bottom: 0; width: fit-content; height: fit-content; margin: auto;
  border: 3px solid; padding: 0.25em; overflow: auto; color: CanvasText; background-color: Canvas;
}
dialog:modal {
  position: fixed; overflow: auto; top: 0; bottom: 0;
  max-width: calc(100% - 6px - 2em); max-height: calc(100% - 6px - 2em);
}
input, select, button, textarea {
  margin: 0; font: 13.3333px sans-serif; letter-spacing: normal; word-spacing: normal; text-transform: none;
  text-indent: 0; text-align: start; color: FieldText; background-color: Field; border: 2px inset #767676;
}
input, textarea { padding: 1px 2px; }
textarea { padding: 2px; font-family: monospace; white-space: pre-wrap; border: 1px solid #767676; }
select { box-sizing: border-box; border: 1px solid #767676; white-space: pre; }
input[type=search i], input[type=checkbox i], input[type=radio i], input[type=color i] { box-sizing: border-box; }
button, input[type=submit i], input[type=reset i], input[type=button i], input[type=image i], input[type=color i] {
  box-sizing: border-box; text-align: center; color: ButtonText; background-color: ButtonFace;
  border: 2px outset #767676; padding: 1px 6px;
}
input[type=color i] { padding: 1px 2px; border: 1px solid #767676; width: 50px; height: 27px; }
input[type=checkbox i], input[type=radio i], input[type=range i], input[type=image i], input[type=file i] {
  padding: 0; border: 0; background-color: transparent;
}
input[type=checkbox i] { margin: 3px 3px 3px 4px; }
input[type=radio i] { margin: 3px 3px 0 5px; }
input[type=range i] { margin: 2px; }
input:disabled, select:disabled, textarea:disabled, button:disabled { color: #10101080; }
progress, meter { box-sizing: border-box; vertical-align: -0.2em; }
marquee { display: inline-block; overflow: hidden; white-space: nowrap; }
";

#[cfg(all(test, feature = "host"))]
#[test]
fn link_completion_order_does_not_change_style_precedence() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_dom_only(r#"<link id="a" rel="stylesheet" href="a.css">
        <style>div {width:140px;height:40px}</style>
        <link id="b" rel="stylesheet" href="b.css"><div id="target"></div>"#);
    let node = |name| {
        let d = view.dom().unwrap();
        (0..d.nodes.len()).find(|&n| d.attr(n, "id") == Some(name)).unwrap()
    };
    let (a, b, target) = (node("a"), node("b"), node("target"));
    for (path, rule) in [
        (alloc::vec![b, usize::MAX], "div {width:180px}"),
        (alloc::vec![a, usize::MAX], "div {width:90px;height:10px}"),
        (alloc::vec![b, 0, usize::MAX], "div {width:160px}"),
    ] {
        let mut sheet = css::parse_stylesheet(rule);
        sheet.source_order = path;
        view.add_parsed_stylesheet(sheet);
    }
    view.relayout();
    let (_, _, w, h) = view.node_bounds(target).unwrap();
    assert_eq!((w, h), (180, 40));
}

#[cfg(all(test, feature = "host"))]
#[test]
fn details_open_and_close_with_their_summary() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html(
        "<style>body{margin:0}</style><details id=d><summary id=s>More</summary><p id=p>Text</p>loose</details>\
         <script>d.addEventListener('toggle',()=>document.title='open='+d.open)</script>",
    );
    let node = |view: &WebView, name: &str| {
        let dom = view.dom().unwrap();
        (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap()
    };
    let (summary, content) = (node(&view, "s"), node(&view, "p"));
    view.relayout();
    assert!(view.node_bounds(content).is_none());
    view.dispatch_click(Some(summary), 30, 5, 0);
    assert!(view.node_bounds(content).is_some());
    view.dispatch_click(Some(summary), 30, 5, 0);
    assert!(view.node_bounds(content).is_none());
}
