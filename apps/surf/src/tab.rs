// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Per-tab state and navigation logic for the Surf browser.
//!
//! `TabState` holds everything associated with a single browser tab:
//! the `WebView`, URL/history, and page title.  The navigation functions
//! (`navigate`, `navigate_post`, `go_back`, `go_forward`, `reload`) submit
//! fetch requests to the background network worker and return immediately,
//! keeping the UI thread responsive.

mod history;

use crate::script_order::{self, Next, Slot};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const SYSTEM_FONT_REGULAR: u32 = 0;
const SYSTEM_FONT_BOLD: u32 = 1;
const SYSTEM_FONT_ITALIC: u32 = 3;
const SYSTEM_FONT_MONO: u32 = 4;
const LOCAL_RESOURCE_LOAD_DEPTH_LIMIT: usize = 8;

fn register_builtin_web_fonts(wv: &mut libwebview::WebView) {
    for family in [
        "sans-serif",
        "arial",
        "helvetica",
        "helvetica neue",
        "verdana",
        "tahoma",
        "trebuchet ms",
        "system-ui",
        "-apple-system",
        "blinkmacsystemfont",
        "segoe ui",
        "roboto",
        "lato",
        "open sans",
        "source sans pro",
        "noto sans",
        "ubuntu",
        "cantarell",
        "fira sans",
        "droid sans",
        "liberation sans",
        "serif",
        "georgia",
        "times new roman",
        "times",
        "palatino",
        "palatino linotype",
        "book antiqua",
        "linux libertine o",
        "linux libertine",
        "charter",
    ] {
        wv.register_system_font(family, SYSTEM_FONT_REGULAR);
        wv.register_system_font_with_style(family, 700, false, SYSTEM_FONT_BOLD);
        wv.register_system_font_with_style(family, 400, true, SYSTEM_FONT_ITALIC);
    }

    for family in [
        "monospace",
        "courier new",
        "courier",
        "consolas",
        "monaco",
        "lucida console",
        "source code pro",
        "fira mono",
        "fira code",
        "ubuntu mono",
        "droid sans mono",
        "anonymous pro",
        "liberation mono",
    ] {
        wv.register_system_font(family, SYSTEM_FONT_MONO);
    }
}

fn local_file_url(path: &str) -> crate::http::Url {
    crate::http::Url {
        scheme: String::from("file"),
        host: String::new(),
        port: 0,
        path: String::from(path),
    }
}

fn read_local_text(path: &str) -> Option<String> {
    let bytes = anyos_std::fs::read_to_vec(path).ok()?;
    Some(crate::resources::decode_http_body(&bytes, ""))
}

/// Keep file resources on the local navigation path. Resolve URLs before
/// decoding so the decoder can update the webview without borrowing its DOM.
pub(crate) fn load_local_images(tab_index: usize, document_path: &str) -> bool {
    let mut keys = alloc::collections::BTreeSet::new();
    {
        let view = &crate::state().tabs[tab_index].webview;
        let Some(dom) = view.dom() else { return false };
        for id in 0..dom.nodes.len() {
            if matches!(dom.tag(id), Some(libwebview::dom::Tag::Img | libwebview::dom::Tag::Video)) || dom.has_tag_name(id, "a-img") {
                if let Some(src) = dom.picture_url(id) {
                    keys.insert(src);
                }
            }
        }
        keys.extend(view.style_image_urls().map(|(_, src, _)| String::from(src)));
    }
    let mut changed = false;
    for key in keys {
        let (bytes, svg) = if crate::resources::inline_image(&key) {
            let Some(data) = crate::resources::inline_bytes(tab_index, &key) else { continue };
            data
        } else {
            let Some(path) = crate::local_address::path_of(document_path, &key) else { continue };
            let Ok(bytes) = anyos_std::fs::read_to_vec(&path) else { continue };
            (bytes, path.to_ascii_lowercase().ends_with(".svg"))
        };
        if svg {
            crate::resources::decode_svg_no_relayout(&bytes, &key, tab_index);
        } else {
            crate::resources::decode_raster_no_relayout(&bytes, &key, tab_index);
        }
        changed = true;
    }
    changed
}

fn load_local_stylesheet_with_imports(
    tab_index: usize,
    css_path: &str,
    seen: &mut Vec<String>,
    depth: usize,
) -> usize {
    if depth > LOCAL_RESOURCE_LOAD_DEPTH_LIMIT || seen.iter().any(|path| path == css_path) {
        return 0;
    }
    seen.push(String::from(css_path));

    let Some(css_text) = read_local_text(css_path) else {
        crate::surf_log!("[surf] local CSS load failed: {}", css_path);
        return 0;
    };

    {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            return 0;
        }
        st.tabs[tab_index].webview.add_stylesheet(&css_text);
    }

    let imports = {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            Vec::new()
        } else {
            st.tabs[tab_index]
                .webview
                .last_stylesheet_imports()
                .to_vec()
        }
    };

    let mut loaded = 1usize;
    for import in imports {
        if let Some(path) = crate::local_address::path_of(css_path, &import) {
            loaded += load_local_stylesheet_with_imports(tab_index, &path, seen, depth + 1);
        }
    }
    loaded
}

fn load_local_stylesheets(tab_index: usize, document_path: &str) -> usize {
    let hrefs = {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            return 0;
        }
        let Some(dom) = st.tabs[tab_index].webview.dom() else {
            return 0;
        };
        let mut hrefs = Vec::new();
        for (node_id, node) in dom.nodes.iter().enumerate() {
            if !matches!(
                node.node_type,
                libwebview::dom::NodeType::Element {
                    tag: libwebview::dom::Tag::Link,
                    ..
                }
            ) {
                continue;
            }
            let rel = dom.attr(node_id, "rel").unwrap_or("");
            if !rel
                .split_ascii_whitespace()
                .any(|token| token.eq_ignore_ascii_case("stylesheet"))
            {
                continue;
            }
            if let Some(href) = dom.attr(node_id, "href") {
                if !href.is_empty() {
                    hrefs.push(String::from(href));
                }
            }
        }
        hrefs
    };

    let mut seen = Vec::new();
    let mut loaded = 0usize;
    for href in hrefs {
        if let Some(path) = crate::local_address::path_of(document_path, &href) {
            loaded += load_local_stylesheet_with_imports(tab_index, &path, &mut seen, 0);
        }
    }
    loaded
}

fn load_local_module_dependencies(
    tab_index: usize,
    referrer_path: &str,
    source: &str,
    seen: &mut Vec<String>,
    depth: usize,
) {
    if depth >= LOCAL_RESOURCE_LOAD_DEPTH_LIMIT {
        return;
    }

    let page_url = {
        let st = crate::state();
        st.tabs
            .get(tab_index)
            .and_then(|tab| tab.current_url.as_ref())
            .map(crate::ui::format_url)
            .unwrap_or_default()
    };
    let current_page_id = cached_vike_page_id(tab_index);
    let specs = libwebview::js::extract_module_specifiers_for_page_with_page_id(
        source,
        &page_url,
        current_page_id.as_deref(),
    );

    for specifier in specs {
        let Some(path) = crate::local_address::path_of(referrer_path, &specifier) else {
            continue;
        };
        let url = local_file_url(&path);
        let key = crate::ui::format_url(&url);
        if seen.iter().any(|existing| existing == &key) {
            continue;
        }
        let Some(text) = read_local_text(&path) else {
            crate::surf_log!("[surf] local module load failed: {} ({})", specifier, path);
            continue;
        };
        seen.push(key);
        crate::register_module_source_aliases(tab_index, &specifier, &url, &text);
        load_local_module_dependencies(tab_index, &path, &text, seen, depth + 1);
    }
}

// ═══════════════════════════════════════════════════════════
// Per-tab state
// ═══════════════════════════════════════════════════════════

/// Everything associated with one browser tab.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PageLoadPhase {
    Idle,
    FetchingDocument,
    ParsingDocument,
    LoadingSubresources,
    Interactive,
    Failed,
}

pub(crate) struct PageLoadState {
    pub(crate) cancelled: Arc<AtomicBool>,
    /// How far the network has come with the document, see `load_progress::STEPS`.
    pub(crate) step: Arc<AtomicU32>,
    /// Generation counter for the current navigation.
    pub(crate) generation: u32,
    /// A menu command received while the worker holds this document.
    pub(crate) print_requested: bool,
    /// Replace the current history entry only after a successful navigation.
    pub(crate) replace_history: bool,
    /// An entry of the history is opened again: back, forward or reload.
    pub(crate) revisit: bool,
    /// Coarse-grained page lifecycle phase for the active document.
    pub(crate) phase: PageLoadPhase,
    /// Number of external script fetches still outstanding.
    pub(crate) pending_script_count: usize,
    /// Number of external stylesheet fetches still outstanding.
    pub(crate) pending_stylesheet_count: usize,
    /// Number of async script fetches still outstanding. They delay load.
    pub(crate) pending_async_count: usize,
}

#[derive(Clone)]
pub(crate) struct DeferredImageRequest {
    pub(crate) node_id: usize,
    pub(crate) dom_index: usize,
    pub(crate) src: String,
    pub(crate) url: crate::http::Url,
    pub(crate) priority: crate::net_worker::ImagePriority,
    pub(crate) width: Option<i32>,
    pub(crate) height: Option<i32>,
    pub(crate) lazy_requested: bool,
    pub(crate) high_priority: bool,
    pub(crate) generation: u32,
}

#[derive(Clone)]
pub(crate) struct ImageRequestAlias {
    pub(crate) request_key: String,
    pub(crate) src: String,
}

#[derive(Clone)]
pub(crate) struct InlineSvgCacheEntry {
    pub(crate) input: Option<libwebview::inline_svg::PaintKey>,
    pub(crate) content_hash: u64,
}

impl Drop for PageLoadState {
    fn drop(&mut self) {
        crate::page_numbers::PAGES.end(self.generation);
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl PageLoadState {
    fn new() -> Self {
        Self {
            generation: 0,
            print_requested: false,
            cancelled: Arc::new(AtomicBool::new(false)),
            step: Default::default(),
            replace_history: false,
            revisit: false,
            phase: PageLoadPhase::Idle,
            pending_script_count: 0,
            pending_stylesheet_count: 0,
            pending_async_count: 0,
        }
    }

    pub(crate) fn begin_navigation(&mut self, generation: u32, replace_history: bool) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.cancelled = Arc::new(AtomicBool::new(false));
        self.step = Default::default();
        self.generation = generation;
        self.print_requested = false;
        self.replace_history = replace_history;
        self.revisit = false;
        self.phase = PageLoadPhase::FetchingDocument;
        self.pending_script_count = 0;
        self.pending_stylesheet_count = 0;
        self.pending_async_count = 0;
    }

    pub(crate) fn begin_parse(&mut self) {
        self.phase = PageLoadPhase::ParsingDocument;
    }

    pub(crate) fn begin_subresource_load(&mut self, stylesheets: usize, scripts: usize) {
        self.phase = if stylesheets == 0 && scripts == 0 {
            PageLoadPhase::Interactive
        } else {
            PageLoadPhase::LoadingSubresources
        };
        self.pending_stylesheet_count = stylesheets;
        self.pending_script_count = scripts;
        self.pending_async_count = 0;
    }

    pub(crate) fn on_stylesheets_added(&mut self, count: usize) {
        self.pending_stylesheet_count += count;
        if count > 0 {
            self.phase = PageLoadPhase::LoadingSubresources;
        }
    }

    pub(crate) fn on_stylesheet_finished(&mut self) {
        if self.pending_stylesheet_count > 0 {
            self.pending_stylesheet_count -= 1;
        }
    }

    pub(crate) fn on_script_finished(&mut self) {
        if self.pending_script_count > 0 {
            self.pending_script_count -= 1;
        }
    }

    pub(crate) fn mark_interactive(&mut self) {
        self.phase = PageLoadPhase::Interactive;
        self.pending_script_count = 0;
        self.pending_async_count = 0;
    }

    pub(crate) fn mark_failed(&mut self) {
        self.phase = PageLoadPhase::Failed;
        self.pending_script_count = 0;
        self.pending_stylesheet_count = 0;
        self.pending_async_count = 0;
    }

    pub(crate) fn generation_matches(&self, generation: u32) -> bool {
        self.generation == generation
    }
}

impl TabState {
    pub(crate) fn accepts_frame_response(&self, node: usize, revision: u64, src: &str) -> bool {
        self.frame_revisions.get(&node) == Some(&revision)
            && self.webview.accepts_frame_response(node, src)
    }

    pub(crate) fn begin_frame_navigation(&mut self, node: usize) -> u64 {
        let revision = self.frame_revisions.entry(node).or_default();
        *revision += 1;
        *revision
    }

    /// Drop image work only once a replacement document takes over.
    pub(crate) fn clear_document_images_and_view(&mut self) {
        self.webview.navigate_clear();
        self.deferred_images.clear();
        self.requested_image_urls.clear();
        self.image_request_aliases.clear();
        self.requested_iframe_snapshots.clear();
        self.frame_revisions.clear();
        self.deferred_images_inflight.clear();
        self.early_images_inflight.clear();
    }

    /// What relative addresses of the page start from.
    pub(crate) fn base_url(&self) -> Option<crate::http::Url> {
        let page = self.current_url.as_ref()?;
        Some(self.webview.dom().map_or_else(|| page.clone(), |dom| crate::http::document_base(page, dom)))
    }

    /// The next script that is not async.
    pub(crate) fn next_script(&self) -> Next {
        use libwebview::js::ScriptMode;
        let slots = self.pending_scripts.iter().enumerate().map(|(index, text)| {
            let mode = self.pending_script_modes.get(index).unwrap_or(&ScriptMode::Blocking);
            let slot = match mode {
                ScriptMode::Async => Slot::Skip,
                _ if self.awaited_scripts.get(index) == Some(&true) => Slot::Loading,
                _ if text.is_none() => Slot::Skip,
                ScriptMode::Module => Slot::Module(self.script_modules.get(index).map_or("", |name| name)),
                _ => Slot::Classic,
            };
            (slot, matches!(mode, ScriptMode::Defer | ScriptMode::Module))
        });
        script_order::next(slots, &self.modules)
    }

    pub(crate) fn ready_for_script_execution(&self) -> bool {
        !matches!(self.load_state.phase, PageLoadPhase::FetchingDocument | PageLoadPhase::Failed)
            && self.load_state.pending_stylesheet_count == 0
            && self.next_script() != Next::Wait
    }

    pub(crate) fn clear_scripts(&mut self) {
        self.pending_scripts.clear();
        self.pending_script_modes.clear();
        self.pending_script_labels.clear();
        self.awaited_scripts.clear();
        self.script_modules.clear();
        self.modules.clear();
    }
}

/// Vike page id of the tab's current document, cached per load generation
/// (the id is embedded in the initial HTML and does not change during load).
pub(crate) fn cached_vike_page_id(tab_index: usize) -> Option<String> {
    let st = crate::state();
    let tab = st.tabs.get_mut(tab_index)?;
    let generation = tab.load_state.generation;
    if let Some((cached_gen, ref id)) = tab.vike_page_id_cache {
        if cached_gen == generation {
            return id.clone();
        }
    }
    let id = tab
        .webview
        .dom()
        .and_then(libwebview::js::extract_vike_page_id_from_dom);
    tab.vike_page_id_cache = Some((generation, id.clone()));
    id
}

pub(crate) struct TabState {
    pub(crate) net_selection: Option<u32>,
    pub(crate) net_entries: Vec<crate::devtools::NetEntry>,
    pub(crate) nav_start_ms: u32,
    pub(crate) debugger: crate::debugger::Page,
    /// HTML rendering widget for this tab.
    pub(crate) webview: libwebview::WebView,
    pub(crate) context: libwebview::js::BrowsingContext,
    pub(crate) popup: Option<(String, libwebview::js::BrowsingContext)>,
    pub(crate) media: Option<crate::media::Player>,
    pub(crate) pending_video: Option<crate::media::PendingVideo>,
    pub(crate) video_activation: Option<u32>,
    pub(crate) deferred_video: Option<crate::media::DeferredVideo>,
    /// Displayed URL text (may differ from `current_url` during redirects).
    pub(crate) url_text: String,
    /// Search for what was typed if its host does not exist.
    pub(crate) search_instead: Option<String>,
    /// The server was refused; a warning covers the page.
    pub(crate) not_opened: Option<crate::not_opened::Refusal>,
    pub(crate) other_browser: crate::other_browser::Notice,
    /// The document on its way answers a form that was posted.
    pub(crate) posted: bool,
    /// Parsed URL of the currently loaded page.
    pub(crate) current_url: Option<crate::http::Url>,
    /// `<title>` extracted from the last loaded page.
    pub(crate) page_title: String,
    pub(crate) pending_site: Option<crate::start_page::Visit>,
    pub(crate) preview_of: Option<String>,
    /// Current tab favicon pixels (ARGB8888), normally 16x16.
    pub(crate) favicon_pixels: Vec<u32>,
    pub(crate) favicon_w: u32,
    pub(crate) favicon_h: u32,
    /// Absolute favicon URL already requested for this navigation.
    pub(crate) requested_favicon_url: String,
    history: history::History,
    /// Where the reader was on the pages of the history.
    pub(crate) places: crate::places::Places,
    /// Defer toolbar traversal until the worker returns the originating DOM.
    pending_traversal: Option<bool>,
    /// Short status string shown in the status bar.
    pub(crate) status_text: String,
    /// Whether this tab is currently loading (navigation in progress).
    pub(crate) is_loading: bool,
    pub(crate) progress: crate::load_progress::LoadProgress,
    /// Last script destination, dispatch time, and consecutive requests.
    /// User navigation resets this so an automatic reload loop cannot
    /// monopolize the tab or repeatedly discard an in-flight response.
    pub(crate) script_navigation: Option<(String, u32, u8)>,
    /// Structured loader state for the current page.
    pub(crate) load_state: PageLoadState,
    /// Pending script slots — one entry per `<script>` tag in document order.
    /// `Some(text)` = fetched but not executed yet, `None` = either still
    /// pending externally or already executed.
    pub(crate) pending_scripts: Vec<Option<String>>,
    /// Execution mode for each pending script slot.
    pub(crate) pending_script_modes: Vec<libwebview::js::ScriptMode>,
    /// Human-readable script label per slot for logging/debugging.
    pub(crate) pending_script_labels: Vec<String>,
    /// External scripts of the document that have not arrived.
    pub(crate) awaited_scripts: Vec<bool>,
    /// Address of each module script, empty for classic ones.
    pub(crate) script_modules: Vec<String>,
    pub(crate) modules: script_order::ModuleGraph,
    /// Cached Vike page id of the current document, keyed by load generation.
    /// Extracting it walks the whole DOM; module-heavy pages (40+ chunks)
    /// repeated that walk per finished module download.
    pub(crate) vike_page_id_cache: Option<(u32, Option<String>)>,
    /// Deferred image requests that are intentionally not submitted yet.
    pub(crate) deferred_images: Vec<DeferredImageRequest>,
    /// Canonical image request keys already submitted or deferred during this navigation.
    pub(crate) requested_image_urls: Vec<String>,
    /// DOM image `src` aliases covered by canonical image requests.
    pub(crate) image_request_aliases: Vec<ImageRequestAlias>,
    /// Iframe snapshot keys already queued during this navigation.
    pub(crate) requested_iframe_snapshots: Vec<String>,
    /// Form navigations replace the child document without changing iframe.src.
    pub(crate) frame_revisions: alloc::collections::BTreeMap<usize, u64>,
    /// Keep the bounded submitted batch until completion. A cancelled
    /// generation produces no completion for a retained document.
    pub(crate) deferred_images_inflight: Vec<DeferredImageRequest>,
    /// Pre-layout images have a separate admission budget. If cancelled,
    /// they resume through the normal viewport-ranked queue.
    pub(crate) early_images_inflight: Vec<DeferredImageRequest>,
    pub(crate) stylesheet_links: crate::stylesheet_loads::StylesheetLoads,
    /// External CSS has completed and background images should be discovered
    /// after the next layout refreshes the computed-style cache.
    pub(crate) css_background_scan_pending: bool,
    /// The current document changed scale before image requests could resume.
    pub(crate) density_images_pending: bool,
    /// Fingerprints of inline SVGs already rasterised for this document.
    /// Inline drawings were made before their styles were known, or have text,
    /// whose fonts may still arrive: look again after the next layout.
    pub(crate) inline_svgs_wait: bool,
    pub(crate) inline_svg_cache: alloc::collections::BTreeMap<usize, InlineSvgCacheEntry>,
    pub(crate) svg_sprites: crate::svg_sprites::SpriteStore,
    /// Number of JS console lines already mirrored to Surf's system log.
    pub(crate) js_console_logged_len: usize,
    /// True while DOM + JS runtime are detached and executing on the JS worker.
    pub(crate) js_worker_busy: bool,
    pub(crate) pending_pointer: crate::pointer::PointerQueue,
    pub(crate) pending_submit: Option<crate::callbacks::PendingSubmit>,
    pub(crate) pending_keys: Vec<crate::keyboard::PageInput>,
    pub(crate) timer_clock: crate::timer::TimerClock,
}

impl TabState {
    /// Create a new, blank tab.
    pub(crate) fn new() -> Self {
        let mut webview = libwebview::WebView::new(900, 606);
        register_builtin_web_fonts(&mut webview);
        webview.enable_tab_navigation();
        webview.set_av1_decoder_probe(libvideo::supports_av1);
        webview.require_video_activation(crate::media::VIDEO_ACTIVATION_MS);
        webview.enable_video_playback(
            anyos_std::fs::stat("/Libraries/Codecs/ffmpeg.so", &mut [0; 7]) == 0,
        );
        Self {
            webview,
            context: Default::default(),
            popup: None,
            media: None,
            pending_video: None,
            video_activation: None,
            deferred_video: None,
            url_text: String::new(),
            search_instead: None,
            not_opened: None,
            other_browser: Default::default(),
            posted: false,
            current_url: None,
            page_title: String::new(),
            pending_site: None,
            preview_of: None,
            favicon_pixels: Vec::new(),
            favicon_w: 0,
            favicon_h: 0,
            requested_favicon_url: String::new(),
            history: Default::default(),
            places: Default::default(),
            pending_traversal: None,
            status_text: status("Ready"),
            is_loading: false,
            progress: Default::default(),
            script_navigation: None,
            net_selection: None,
            net_entries: Vec::new(),
            nav_start_ms: anyos_std::sys::uptime_ms(),
            debugger: Default::default(),
            load_state: PageLoadState::new(),
            pending_scripts: Vec::new(),
            pending_script_modes: Vec::new(),
            pending_script_labels: Vec::new(),
            awaited_scripts: Vec::new(),
            script_modules: Vec::new(),
            modules: Default::default(),
            vike_page_id_cache: None,
            deferred_images: Vec::new(),
            requested_image_urls: Vec::new(),
            image_request_aliases: Vec::new(),
            requested_iframe_snapshots: Vec::new(),
            frame_revisions: alloc::collections::BTreeMap::new(),
            deferred_images_inflight: Vec::new(),
            early_images_inflight: Vec::new(),
            stylesheet_links: Default::default(),
            css_background_scan_pending: false,
            density_images_pending: false,
            inline_svgs_wait: false,
            inline_svg_cache: alloc::collections::BTreeMap::new(),
            svg_sprites: Default::default(),
            js_console_logged_len: 0,
            js_worker_busy: false,
            pending_pointer: crate::pointer::PointerQueue::default(),
            pending_keys: Vec::new(),
            pending_submit: None,
            timer_clock: crate::timer::TimerClock::default(),
        }
    }

    pub(crate) fn record_history(&mut self, url: &str) {
        self.history.record(url, self.load_state.replace_history, &mut self.places);
    }

    pub(crate) fn update_history(&mut self, url: &str, replace: bool) {
        self.history.update(url, replace, &mut self.places);
    }

    pub(crate) fn history_position(&self) -> Option<usize> {
        self.history.current()
    }

    /// The addresses before this page, the last one first.
    pub(crate) fn earlier(&self) -> impl Iterator<Item = &str> {
        (1..).map_while(|steps: isize| self.history.destination(-steps).map(|(_, url)| url))
    }

    /// Remember where the reader is, before the view shows something else.
    pub(crate) fn leave_place(&mut self) {
        let own = !self.js_worker_busy && self.webview.js_runtime().restores_scrolling();
        let top = self.webview.scroll_view().scroll_offsets().1;
        self.places.leave((!own).then_some(top));
    }

    /// The current entry of the history is on the screen from now on.
    pub(crate) fn show_place(&mut self, revisited: bool) {
        let top = self.webview.scroll_view().scroll_offsets().1;
        let now = anyos_std::sys::uptime_ms();
        self.places.show(self.history.current(), revisited, top, now);
        if self.places.waiting() {
            crate::ensure_place_timer();
        }
    }

    /// A new document starts at its top.
    pub(crate) fn start_at_top(&mut self) {
        self.density_images_pending = false;
        self.leave_place();
        self.webview.scroll_view().set_scroll_offsets(0, 0);
    }

    /// Returns `true` when the history has an earlier entry to go back to.
    pub(crate) fn can_go_back(&self) -> bool {
        self.not_opened.is_some() || self.history.destination(-1).is_some()
    }

    /// Returns `true` when the history has a later entry to go forward to.
    pub(crate) fn can_go_forward(&self) -> bool {
        self.history.destination(1).is_some()
    }

    /// Short text used as the tab-bar label for this tab.
    pub(crate) fn tab_label(&self) -> String {
        let base = if let Some(refusal) = &self.not_opened {
            &refusal.host
        } else if !self.page_title.is_empty() {
            &self.page_title
        } else if !self.url_text.is_empty() {
            &self.url_text
        } else {
            anyos_std::i18n::t("New Tab")
        };
        String::from(base)
    }
}

// ═══════════════════════════════════════════════════════════
// Navigation
// ═══════════════════════════════════════════════════════════

/// A text for the status line in the language of the user.
pub(crate) fn status(text: &str) -> String {
    String::from(anyos_std::i18n::t(text))
}

/// Navigate the active tab to `url_str` using a GET request.
///
/// For `file://` URLs the file is read from the local filesystem and
/// rendered directly without going through the network worker.
/// For `http://` and `https://` URLs the fetch is submitted to the
/// background network worker and returns immediately.
pub(crate) fn navigate(url_str: &str) {
    crate::ui::accept_address();
    navigate_with_history(url_str, false);
}

/// Open what was typed into the address bar, or search for it.
pub(crate) fn open_typed(text: &str) {
    use crate::address::{self, Entry};
    if text.trim().is_empty() {
        return;
    }
    let st = crate::state();
    let search = address::template(&st.config.search_engine, &st.config.search_url)
        .map(|template| address::search_url(template, text));
    let (url, instead) = match (address::read(text), search) {
        (Entry::Address { url, guessed }, search) => (url, search.filter(|_| guessed)),
        (Entry::Words, Some(url)) => (url, None),
        (Entry::Words, None) => {
            st.tabs[st.active_tab].status_text = status("This is not a valid address.");
            crate::ui::update_status();
            return;
        }
    };
    open_from_bar(&url, instead);
}

/// Search for these words, even if they look like an address.
pub(crate) fn search(words: &str) {
    let config = &crate::state().config;
    if let Some(template) = crate::address::template(&config.search_engine, &config.search_url) {
        open_from_bar(&crate::address::search_url(template, words), None);
    }
}

fn open_from_bar(url: &str, instead: Option<String>) {
    let st = crate::state();
    st.tabs[st.active_tab].url_text = libwebview::url_privacy::display_url(url);
    navigate(url);
    st.tabs[st.active_tab].search_instead = instead;
    // The keys now belong to the page, and the next click into the address
    // field selects the address again.
    st.tabs[st.active_tab].webview.scroll_view().focus();
}

/// The navigation ended without replacing the current document.
pub(crate) fn stay(index: usize) {
    stay_with_status(index, status("Done"));
}

pub(crate) fn stay_with_status(index: usize, message: String) {
    let tab = &mut crate::state().tabs[index];
    tab.is_loading = false;
    tab.history.cancel_traversal();
    tab.js_console_logged_len = tab.webview.js_console().len();
    tab.status_text = message;
    if let Some(url) = tab.current_url.clone() {
        tab.load_state.mark_interactive();
        let generation = tab.load_state.generation;
        // Old worker jobs are cancelled at navigation start. Preserve any
        // live jobs when returning to the same document a second time.
        for active in [&mut tab.early_images_inflight, &mut tab.deferred_images_inflight] {
            tab.deferred_images.extend(active.extract_if(.., |image| image.generation != generation));
        }
        tab.deferred_images.iter_mut().for_each(|image| image.generation = generation);
        tab.url_text = libwebview::url_privacy::display_url(&crate::ui::format_url(&url));
        if let Some(dom) = tab.webview.dom() {
            crate::resources::queue_favicon(dom, &url, index);
        }
        if tab.density_images_pending {
            crate::rendering::refresh_density_images(index);
        } else {
            crate::pump_deferred_images_for_tab(index);
        }
    } else {
        tab.load_state.mark_failed();
        tab.url_text.clear();
    }
    let st = crate::state();
    if st.active_tab == index {
        let text = st.tabs[index].url_text.clone();
        crate::ui::follow_address(&text);
        crate::ui::update_status();
    }
    crate::ui::update_tab_labels();
    crate::schedule_js_runtime_timer();
}

/// Stay in the document if only the fragment differs (HTML, 7.4.2.3.3).
fn follow_fragment(tab: &mut TabState, target: &str) -> bool {
    let Some((base, fragment)) = target.split_once('#') else { return false };
    let Some(current) = tab.current_url.as_ref().map(crate::ui::format_url) else { return false };
    if tab.is_loading || tab.js_worker_busy || current.split('#').next() != Some(base) {
        return false;
    }
    // The script side also updates location and reports the change.
    let mut script = String::from("location.hash='#");
    for c in fragment.chars() {
        match c {
            '\'' | '\\' | '\n' | '\r' => script.push_str(&alloc::format!("\\x{:02x}", c as u32)),
            _ => script.push(c),
        }
    }
    script.push('\'');
    tab.webview.execute_js(&[script]);
    tab.webview.follow_fragment(fragment);
    true
}

pub(crate) fn navigate_with_history(url_str: &str, replace: bool) {
    open(url_str, Visit::Navigate { replace });
}

enum Visit {
    Navigate { replace: bool },
    Traverse(usize),
    Reload,
}

fn open(url_str: &str, visit: Visit) {
    // A redirect on traversal or reload updates the selected entry and
    // preserves the forward path.
    let (replace, revisit) = match visit {
        Visit::Navigate { replace } => (replace, false),
        Visit::Traverse(_) | Visit::Reload => (true, true),
    };
    let st = crate::state();
    st.tabs[st.active_tab].script_navigation = None;
    st.tabs[st.active_tab].search_instead = None;
    st.tabs[st.active_tab].not_opened = None;
    st.tabs[st.active_tab].posted = false;
    st.tabs[st.active_tab].history.cancel_traversal();
    // A retry can have the same path and fragment as the hidden old page.
    if !matches!(visit, Visit::Reload)
        && st.tabs[st.active_tab].load_state.phase != PageLoadPhase::Failed
        && follow_fragment(&mut st.tabs[st.active_tab], url_str)
    {
        if let Visit::Traverse(pos) = visit {
            st.tabs[st.active_tab].history.select(pos);
        }
        crate::ensure_anim_timer();
        return;
    }
    crate::surf_log!("[surf] navigating to: {}", url_str);
    crate::resize_active_webview_now();

    if let Visit::Traverse(pos) = visit {
        st.tabs[st.active_tab].history.begin_traversal(pos);
    }

    // Handle file:// URLs locally — no network needed.
    if url_str.starts_with("file://") {
        navigate_file(&url_str[7..], replace, revisit);
        return;
    }

    let url = match crate::http::parse_url(url_str) {
        Ok(u) => u,
        Err(_) => {
            st.tabs[st.active_tab].history.cancel_traversal();
            st.tabs[st.active_tab].status_text = status("This is not a valid address.");
            crate::ui::update_status();
            return;
        }
    };

    // Bump generation so stale resource results are discarded.
    let generation = crate::net_worker::new_generation(st.tabs[st.active_tab].load_state.generation);
    st.tabs[st.active_tab]
        .load_state
        .begin_navigation(generation, replace);
    st.tabs[st.active_tab].load_state.revisit = revisit;
    st.tabs[st.active_tab].favicon_pixels.clear();
    st.tabs[st.active_tab].favicon_w = 0;
    st.tabs[st.active_tab].favicon_h = 0;
    st.tabs[st.active_tab].requested_favicon_url.clear();
    st.tabs[st.active_tab].timer_clock.reset();
    st.tabs[st.active_tab].js_console_logged_len = 0;
    st.tabs[st.active_tab].pending_keys.clear();
    st.tabs[st.active_tab].pending_pointer.clear();
    st.tabs[st.active_tab].pending_submit = None;
    st.tabs[st.active_tab].pending_traversal = None;
    st.tabs[st.active_tab].js_worker_busy = false;
    crate::devtools::reset_for_navigation();

    // Update UI to show loading state.
    st.tabs[st.active_tab].is_loading = true;
    let mut loading_msg = status("Loading: ");
    loading_msg.push_str(&libwebview::url_privacy::display_url(url_str));
    st.tabs[st.active_tab].status_text = loading_msg;
    crate::ui::update_status();
    crate::ui::update_tab_labels();

    // Clone cookies for the worker thread.
    let cookies = st.cookies.clone();

    // Submit to worker — returns immediately.
    crate::net_worker::submit(crate::net_worker::FetchRequest::Navigate {
        tab_index: st.active_tab,
        url,
        cookies,
        generation,
        step: st.tabs[st.active_tab].load_state.step.clone(),
    });
    crate::ensure_net_poll_timer();
}

/// Navigate the active tab using a form POST request.
///
/// Submits the fetch to the background network worker and returns
/// immediately, just like `navigate()`.
pub(crate) fn navigate_post(url_str: &str, posted: crate::http::Posted) {
    crate::ui::accept_address();
    let st = crate::state();
    st.tabs[st.active_tab].script_navigation = None;
    st.tabs[st.active_tab].search_instead = None;
    st.tabs[st.active_tab].not_opened = None;
    st.tabs[st.active_tab].posted = true;
    st.tabs[st.active_tab].history.cancel_traversal();

    let url = match crate::http::parse_url(url_str) {
        Ok(u) => u,
        Err(_) => {
            st.tabs[st.active_tab].status_text = status("This is not a valid address.");
            crate::ui::update_status();
            return;
        }
    };

    let generation = crate::net_worker::new_generation(st.tabs[st.active_tab].load_state.generation);
    st.tabs[st.active_tab]
        .load_state
        .begin_navigation(generation, false);
    st.tabs[st.active_tab].favicon_pixels.clear();
    st.tabs[st.active_tab].favicon_w = 0;
    st.tabs[st.active_tab].favicon_h = 0;
    st.tabs[st.active_tab].requested_favicon_url.clear();
    st.tabs[st.active_tab].timer_clock.reset();
    st.tabs[st.active_tab].js_console_logged_len = 0;
    st.tabs[st.active_tab].pending_keys.clear();
    st.tabs[st.active_tab].pending_pointer.clear();
    st.tabs[st.active_tab].pending_submit = None;
    st.tabs[st.active_tab].pending_traversal = None;
    st.tabs[st.active_tab].js_worker_busy = false;
    crate::devtools::reset_for_navigation();

    st.tabs[st.active_tab].is_loading = true;
    st.tabs[st.active_tab].status_text = status("Submitting...");
    crate::ui::update_status();
    crate::ui::update_tab_labels();

    let cookies = st.cookies.clone();

    crate::net_worker::submit(crate::net_worker::FetchRequest::NavigatePost {
        tab_index: st.active_tab,
        url,
        posted,
        cookies,
        generation,
        step: st.tabs[st.active_tab].load_state.step.clone(),
    });
    crate::ensure_net_poll_timer();
}

/// Navigate to a local file on the filesystem.
///
/// Reads the file at `path` (the part after `file://`) and renders it
/// directly in the active tab.  No network worker is involved.
fn navigate_file(path: &str, replace: bool, revisit: bool) {
    let st = crate::state();
    let tab_idx = st.active_tab;

    let generation = crate::net_worker::new_generation(st.tabs[tab_idx].load_state.generation);
    st.tabs[tab_idx].pending_keys.clear();
    st.tabs[tab_idx].pending_pointer.clear();
    st.tabs[tab_idx].pending_submit = None;
    st.tabs[tab_idx].load_state.begin_navigation(generation, replace);
    st.tabs[tab_idx].pending_traversal = None;
    st.tabs[tab_idx].js_worker_busy = false;
    st.tabs[tab_idx].js_console_logged_len = 0;
    st.tabs[tab_idx].favicon_pixels.clear();
    st.tabs[tab_idx].favicon_w = 0;
    st.tabs[tab_idx].favicon_h = 0;
    st.tabs[tab_idx].requested_favicon_url.clear();
    st.tabs[tab_idx].timer_clock.reset();
    st.tabs[tab_idx].is_loading = true;

    st.tabs[tab_idx].status_text = status("Loading file...");
    crate::ui::update_status();
    crate::ui::update_tab_labels();

    if path.rsplit_once('.').is_some_and(|(_, ext)| {
        ext.eq_ignore_ascii_case("webm") || ext.eq_ignore_ascii_case("mp4")
    }) {
        crate::media::open(tab_idx, local_file_url(path), crate::media::Source::File(path));
        return;
    }
    // Read the file from disk.
    let body = match anyos_std::fs::read_to_vec(path) {
        Ok(data) => data,
        Err(_) => {
            let mut msg = status("File not found: ");
            msg.push_str(path);
            st.tabs[tab_idx].history.cancel_traversal();
            st.tabs[tab_idx].load_state.mark_failed();
            st.tabs[tab_idx].is_loading = false;
            st.tabs[tab_idx].status_text = msg;
            crate::ui::update_status();
            crate::ui::update_tab_labels();
            return;
        }
    };

    crate::media::clear(tab_idx);
    // Convert body to string (UTF-8 or Latin-1 fallback).
    let mime = crate::plain_document::local_type(path);
    if mime.is_empty() && crate::http::download::binary(&body) {
        st.tabs[tab_idx].history.cancel_traversal();
        st.tabs[tab_idx].load_state.mark_failed();
        st.tabs[tab_idx].is_loading = false;
        st.tabs[tab_idx].status_text = String::from(anyos_std::i18n::t("Surf cannot show this file."));
        crate::ui::update_status();
        crate::ui::update_tab_labels();
        return;
    }
    let html = crate::resources::decode_http_body(&body, "");
    let html = crate::plain_document::wrap(mime, &html, &crate::local_address::of_path(path)).unwrap_or(html);

    // Build a file:// URL for display and history.
    let mut url_str = String::from("file://");
    url_str.push_str(path);

    // Build a pseudo-Url for base URL resolution (relative links).
    let base_url = crate::http::Url {
        scheme: String::from("file"),
        host: String::new(),
        port: 0,
        path: String::from(path),
    };

    // Clear all state from the previous page (DOM, layout, images, JS, CSS).
    st.tabs[tab_idx].start_at_top();
    st.tabs[tab_idx].clear_document_images_and_view();
    st.tabs[tab_idx].clear_scripts();
    st.tabs[tab_idx].stylesheet_links.clear();
    st.tabs[tab_idx].css_background_scan_pending = false;
    st.tabs[tab_idx].inline_svg_cache.clear();
    st.tabs[tab_idx].svg_sprites.clear();
    st.tabs[tab_idx].webview.set_url(&url_str);
    st.tabs[tab_idx].current_url = Some(base_url.clone());

    // Parse the HTML first, then drive scripts through Surf's normal worker
    // pipeline.  This keeps file:// test runs aligned with HTTP navigation.
    st.tabs[tab_idx].load_state.begin_parse();
    st.tabs[tab_idx].webview.set_base_background(0xFFFF_FFFF);
    st.tabs[tab_idx].webview.set_html_dom_only(&html);
    let local_stylesheets = load_local_stylesheets(tab_idx, path);
    if local_stylesheets > 0 {
        crate::surf_log!(
            "[surf] loaded {} local stylesheet(s) for {}",
            local_stylesheets,
            path
        );
    }
    st.tabs[tab_idx].webview.relayout();

    let images = load_local_images(tab_idx, path);
    let icons = crate::resources::queue_inline_svgs(&st.tabs[tab_idx].webview, &base_url, tab_idx);
    if images || icons {
        st.tabs[tab_idx].webview.relayout();
    }

    // Extract page title.
    let title = st.tabs[tab_idx]
        .webview
        .get_title()
        .unwrap_or_else(String::new);

    st.tabs[tab_idx].record_history(&url_str);
    st.tabs[tab_idx].show_place(revisit);

    st.tabs[tab_idx].page_title = title;
    st.tabs[tab_idx].url_text = url_str;
    st.tabs[tab_idx].status_text = status("Done");
    st.tabs[tab_idx].is_loading = false;

    let generation = st.tabs[tab_idx].load_state.generation;
    let entries = st.tabs[tab_idx].webview.script_entries();
    crate::debugger::collect(&mut st.tabs[tab_idx], &entries);
    let mut pending = Vec::with_capacity(entries.len());
    let mut modes = Vec::with_capacity(entries.len());
    let mut labels = Vec::with_capacity(entries.len());
    let mut inline_count = 0usize;
    let mut external_count = 0usize;
    let mut async_count = 0usize;
    let mut module_seen = Vec::new();

    for (slot, entry) in entries.iter().enumerate() {
        match entry {
            libwebview::js::ScriptEntry::Inline { text, mode } => {
                let label = String::from("<inline>");
                if matches!(mode, libwebview::js::ScriptMode::Module) {
                    let specifier = anyos_std::format!("<inline-module-{}>", slot);
                    st.tabs[tab_idx]
                        .webview
                        .js_runtime()
                        .register_module_source(&specifier, text);
                    load_local_module_dependencies(tab_idx, path, text, &mut module_seen, 0);
                    pending.push(Some(crate::module_import_wrapper(&specifier)));
                } else {
                    pending.push(Some(text.clone()));
                }
                modes.push(mode.clone());
                labels.push(label);
                inline_count += 1;
                if matches!(mode, libwebview::js::ScriptMode::Async) {
                    async_count += 1;
                }
            }
            libwebview::js::ScriptEntry::External { src, mode } => {
                let label = src.clone();
                let Some(script_path) = crate::local_address::path_of(path, src) else {
                    crate::surf_log!("[surf] skipped non-local file script [{}]: {}", slot, src);
                    pending.push(Some(libwebview::js::FAILED_SCRIPT.into()));
                    modes.push(mode.clone());
                    labels.push(label);
                    continue;
                };
                let text = read_local_text(&script_path).unwrap_or_else(|| {
                    crate::surf_log!(
                        "[surf] local script load failed [{}]: {} ({})",
                        slot,
                        src,
                        script_path
                    );
                    String::new()
                });
                st.tabs[tab_idx].debugger.received(slot, &text);
                if matches!(mode, libwebview::js::ScriptMode::Module) {
                    if text.is_empty() {
                        pending.push(Some(libwebview::js::FAILED_SCRIPT.into()));
                    } else {
                        let script_url = local_file_url(&script_path);
                        let key = crate::ui::format_url(&script_url);
                        if !module_seen.iter().any(|existing| existing == &key) {
                            module_seen.push(key.clone());
                        }
                        crate::register_module_source_aliases(tab_idx, src, &script_url, &text);
                        load_local_module_dependencies(
                            tab_idx,
                            &script_path,
                            &text,
                            &mut module_seen,
                            0,
                        );
                        pending.push(Some(crate::module_import_wrapper(&key)));
                    }
                } else if !text.is_empty() {
                    pending.push(Some(text));
                } else {
                    pending.push(Some(libwebview::js::FAILED_SCRIPT.into()));
                }
                modes.push(mode.clone());
                labels.push(label);
                external_count += 1;
                if matches!(mode, libwebview::js::ScriptMode::Async) {
                    async_count += 1;
                }
            }
        }
    }

    st.tabs[tab_idx].pending_scripts = pending;
    st.tabs[tab_idx].pending_script_modes = modes;
    st.tabs[tab_idx].pending_script_labels = labels;
    crate::devtools::sources_updated(tab_idx);
    st.tabs[tab_idx].load_state.begin_subresource_load(0, 0);
    st.tabs[tab_idx].webview.js_runtime().begin_loading();
    crate::surf_log!(
        "[surf] local subresources ready: tab={} scripts_total={} inline_scripts={} external_scripts={} async_scripts={} gen={}",
        tab_idx,
        entries.len(),
        inline_count,
        external_count,
        async_count,
        generation
    );

    // Update chrome UI.
    let url_for_field = st.tabs[tab_idx].url_text.clone();
    crate::ui::follow_address(&url_for_field);
    crate::ui::update_title();
    crate::ui::update_status();
    crate::ui::update_tab_labels();

    if st.tabs[tab_idx].ready_for_script_execution() {
        crate::execute_pending_scripts(tab_idx);
    }
    crate::ensure_anim_timer();

    crate::surf_log!("[surf] loaded local file: {}", path);
}

pub(crate) fn go_back() {
    let st = crate::state();
    // The last page that opened is still there.
    if st.tabs[st.active_tab].not_opened.is_some() {
        return crate::not_opened::leave();
    }
    traverse(false);
}

pub(crate) fn go_forward() {
    traverse(true);
}

pub(crate) fn resume_traversal(index: usize) -> bool {
    let st = crate::state();
    let Some(tab) = st.tabs.get_mut(index) else { return false };
    if tab.js_worker_busy { return false; }
    let Some(forward) = tab.pending_traversal.take() else { return false };
    if index != st.active_tab { return false; }
    traverse(forward);
    true
}

fn traverse(forward: bool) {
    let st = crate::state();
    let tab = &mut st.tabs[st.active_tab];
    let offset = if forward { 1 } else { -1 };
    let Some((pos, url)) = tab.history.destination(offset) else { return };
    if tab.js_worker_busy {
        tab.pending_traversal = Some(forward);
        return;
    }
    // A failed Back leaves the original document at its committed index.
    // Forward to that index dismisses the error without advancing its JS state.
    if tab.not_opened.is_some() && tab.history.current() == Some(pos) {
        return crate::not_opened::leave();
    }
    let url = String::from(url);
    let index = st.active_tab;
    // A failed link or reload did not move the cursor. Resume the document
    // before asking it to take a real Forward step.
    if tab.not_opened.is_some() && tab.history.traversal().is_none() {
        crate::not_opened::leave();
    }
    if !move_within_document(index, offset) {
        crate::ui::accept_address();
        open(&url, Visit::Traverse(pos));
    }
}

/// A script may traverse only entries in its active document. Unlike a
/// toolbar action, a mismatch must never fall back to fetching a URL.
pub(crate) fn move_within_document(index: usize, offset: isize) -> bool {
    let st = crate::state();
    if index != st.active_tab { return false; }
    let Some(tab) = st.tabs.get_mut(index) else { return false };
    if tab.not_opened.is_some() || tab.js_worker_busy || tab.load_state.phase == PageLoadPhase::FetchingDocument {
        return false;
    }
    let Some((pos, url)) = tab.history.destination(offset) else { return false };
    let url = String::from(url);
    let Ok(parsed) = crate::http::parse_url(&url) else { return false };
    // Its handlers may scroll or say that they restore the place themselves.
    tab.leave_place();
    if !tab.webview.traverse_visible_document_history_by(&url, offset) {
        return false;
    }
    tab.history.select(pos);
    tab.show_place(true);
    tab.current_url = Some(parsed);
    tab.url_text = libwebview::url_privacy::display_url(&url);
    let text = tab.url_text.clone();
    crate::ui::show_address(&text);
    crate::ui::update_status();
    crate::schedule_js_runtime_timer();
    true
}

/// Repeat a failed GET with the same history and scroll restoration intent.
pub(crate) fn retry_get(url: &str, replace: bool) {
    let st = crate::state();
    let tab = &st.tabs[st.active_tab];
    let visit = match tab.history.traversal() {
        Some(pos) => Visit::Traverse(pos),
        None if tab.load_state.revisit => Visit::Reload,
        None => Visit::Navigate { replace },
    };
    open(url, visit);
}

pub(crate) fn can_stop(tab: &TabState) -> bool {
    tab.is_loading && tab.load_state.phase == PageLoadPhase::FetchingDocument
}

/// Retire the pending document before restoring the previous page. Any
/// queued completion belongs to the old generation, even for the same URL.
pub(crate) fn stop_navigation() -> bool {
    let st = crate::state();
    let index = st.active_tab;
    if !can_stop(&st.tabs[index]) { return false; }
    let generation = crate::net_worker::new_generation(st.tabs[index].load_state.generation);
    st.tabs[index].load_state.begin_navigation(generation, false);
    stay_with_status(index, status("Stopped"));
    true
}

/// Reload the current page in the active tab.
pub(crate) fn reload() {
    let st = crate::state();
    if st.tabs[st.active_tab].not_opened.is_some() {
        return crate::not_opened::open_again();
    }
    let tab = &st.tabs[st.active_tab];
    // Recover a masked GET address only while it matches the displayed
    // page. A failed navigation can leave the previous document in the tab.
    let url = tab.current_url.as_ref()
        .filter(|_| !tab.is_loading && !tab.posted)
        .map(crate::ui::format_url)
        .filter(|url| libwebview::url_privacy::display_url(url) == tab.url_text)
        .unwrap_or_else(|| tab.url_text.clone());
    if !url.is_empty() {
        crate::ui::accept_address();
        open(&url, Visit::Reload);
    }
}
