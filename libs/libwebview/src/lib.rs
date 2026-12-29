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
mod changes;
mod devtools;
mod rare;
pub mod css;
mod nodes;
mod offscreen;
mod page_extent;
mod page_layout;
mod print_layout;
pub use print_layout::PrintLayout;
pub mod sandbox;
mod scroll_anchor;
mod scrolling;
mod selection;
mod tab_focus;
#[cfg(all(test, feature = "host"))]
mod tab_focus_tests;
#[cfg(all(test, feature = "host"))]
mod radio_focus_tests;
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
mod forms;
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

use devtools::build_devtools_inspector_report;
use forms::values::*;
use page_extent::*;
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
    // The test font has no outline for tilde, even though it has an advance.
    if letter == b'~' as u32 { return 0; }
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
    editor: Option<forms::EditorSelection>,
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
        self.runtime.prepare_for_load(&self.dom, &self.url);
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
    space_target: Option<usize>,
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
    svg_motion: inline_svg::motion::Motion,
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
    /// Where a page without a window is scrolled to.
    offscreen_scroll: i32,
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
            space_target: None,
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
            svg_motion: Default::default(),
            running_values: Vec::new(),
            scroll_offsets: Vec::new(),
            smooth_scrolls: Vec::new(),
            dom_only_initial_render_pending: false,
            selector_state: style::SelectorState::default(),
            js_quiet_timer_ticks: 0,
            js_timer_throttle_accum_ms: 0,
            headless: false,
            offscreen_scroll: 0,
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

    /// Current vertical scroll offset.
    fn scroll_state_y(&self) -> i32 {
        if self.headless {
            self.offscreen_scroll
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
        self.sheets_for(css::Medium::Screen, vw, vh)
    }

    fn sheets_for(&self, medium: css::Medium, vw: i32, vh: i32) -> Vec<&css::Stylesheet> {
        let mut sheets = Vec::with_capacity(1 + self.external_sheets.len() + self.inline_sheets.len());
        sheets.push(self.default_sheet);
        sheets.extend(self.external_sheets.iter().map(|sheet| &**sheet).filter(|sheet| {
            let link = sheet.source_order.first();
            self.link_media.iter().all(|(id, _, media)| Some(id) != link || media.matches_for(medium, vw, vh))
        }));
        for (media, sheet) in &self.inline_sheets {
            if media.matches_for(medium, vw, vh) {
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
        self.svg_motion = Default::default();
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
        self.space_target = None;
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
                let changed = self.js_runtime.sheet_media(i, media);
                let media = changed.as_deref().unwrap_or(media);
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
                    let media = dom.attr(i, "media").unwrap_or("");
                    let media = self.js_runtime.sheet_media(i, media).unwrap_or_else(|| media.into());
                    let source = (i, media, css_text);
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
        self.discard_print();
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
        self.discard_print();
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
        self.discard_print();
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
        self.apply_script_selection();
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
        // The print dialog may finish synchronously or in a nested UI loop.
        // Leave the realm attached. Worker callers retain their pending batch.
        if self.printing() {
            return None;
        }
        self.offer_layout();
        self.publish_fonts();
        if self.layout_root.is_some() {
            // Preserve URL -> node lookups alongside the geometry below.
            self.ensure_image_usage_cache();
        }
        let editor = self.snapshot_editor();
        let dom = self.dom_val.take()?;
        let runtime = core::mem::replace(&mut self.js_runtime, js::JsRuntime::stand_in());
        // The layout belongs to the UI even during a worker handoff. Keep
        // read-only O(1) bounds for viewport prioritisation and image damage.
        self.js_runtime.geometry = runtime.geometry.clone();
        self.js_runtime.storages.session = runtime.storages.session.clone();
        Some(JsExecutionState {
            editor,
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
        self.check_editor_snapshot(state.editor);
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
        self.apply_script_selection();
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
        self.apply_script_selection();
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

        self.js_runtime.prepare_for_load(&dom, &self.current_url);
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
        self.apply_script_selection();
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
            || self.has_active_effects()
    }

    fn has_active_effects(&self) -> bool {
        !self.js_runtime.active_animations.is_empty()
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
                self.js_runtime.prepare_for_load(&dom, &self.current_url);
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
                if fired > 0 { self.apply_script_selection(); }
            }
        } else if run_js_timers {
            self.js_quiet_timer_ticks = 0;
            self.js_timer_throttle_accum_ms = 0;
        }

        // ── 2. CSS animations & transitions ──────────────────────────────────────
        if self.has_active_effects() {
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
            if let Some(dom) = self.dom_val.as_ref() {
                let held = self.js_runtime.completed_animations.iter().map(|(id, _, ds)| (*id, ds));
                self.svg_motion.update(dom, held.chain(overrides.iter().map(|(id, ds)| (*id, ds))));
            }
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
        self.discard_print();
        self.renderer.clear_all();
        self.waiting_frames.clear();
        self.waiting_embedded.clear();
        self.clear_late();
        self.frame_svg = None;
        self.svg_motion = Default::default();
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
        self.js_runtime.activate_popup(true);
        let allowed = self.dispatch_dom_event_and_apply(id, "click", &data);
        self.set_video_click_activation(false);
        self.js_runtime.activate_popup(false);
        if let Some(choice) = choice.filter(|&node| allowed && self.choice_for(id) == Some(node)) {
            self.focus_choice(choice);
            if self.choice_for(id) == Some(choice) {
                self.activate_choice(choice, &data);
            }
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
        self.canvas_viewport_pointer(id).map(|(point, _)| point)
    }

    /// Read the viewport point and button from the same canvas sample.
    pub fn canvas_viewport_pointer(&self, id: u32) -> Option<((i32, i32, i32), u32)> {
        let (x, doc_y, button) = self.renderer.tile_pointer(id)?;
        let scroll = self.scroll_state_y();
        Some(((x, doc_y - scroll, scroll), button))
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
                mouse.suppress_mouse = false;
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
            if down && self.dom_val.as_ref().is_some_and(|dom| Self::is_choice(dom, id)) {
                if !self.dispatch_dom_event_and_apply(id, pointer_name, &at.pointer(true, None)) {
                    let mut pointer = self.js_runtime.mouse_pointer.get();
                    pointer.suppress_mouse = true;
                    self.js_runtime.mouse_pointer.set(pointer);
                } else if self.dispatch_dom_event_and_apply(id, mouse_name, &at.mouse(None)) {
                    self.focus_choice(id);
                }
                return true;
            }
            changed |= self.dispatch_mouse_event_if_listened(id, pointer_name, &at.pointer(true, None));
        }
        if !down {
            self.js_runtime.mouse_pointer.set(js::MousePointer::default());
            if mouse.suppress_mouse { return changed; }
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
        self.js_runtime.prepare_for_event(&dom, &self.current_url, node_id, event_name);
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
        if self.space_target != node_id { self.space_target = None; }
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
        self.space_target = None;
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

    pub(crate) fn resolve_variables(&self, node: usize, text: &str) -> Option<String> {
        let text = self.style_reuse.resolve_variables(self.dom()?, node, text)?;
        let dark = self.resolved_style_ref(node).is_some_and(|style| style.color_scheme == style::ColorSchemeVal::Dark);
        Some(style::pick_scheme(text, dark))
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

#[cfg(test)]
mod tests;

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
hr { margin: 0.5em auto; border: 1px inset; } hr[noshade], hr[color] { border-style: solid; } hr:not([color]) { color: gray; }
fieldset { margin: 0 2px; border: 2px groove #efefef; padding: 0.35em 0.75em 0.625em; min-width: min-content; }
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
