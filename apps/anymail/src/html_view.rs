// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! HTML message rendering through `libwebview`.
//!
//! Mail HTML is rendered without JavaScript and without any network access:
//! `libwebview` never fetches resources by itself, so remote images and
//! stylesheets (tracking pixels) are not loaded. Active content is stripped
//! before parsing as defence in depth. Links open in Surf on click.

use anyos_std::{format, String, Vec};
use libanyui_client as anyui;
use libanyui_client::Widget;
use crate::ui::style;
use libwebview::WebView;

use crate::link;
use crate::mail::message::Attachment;

/// Height of the "load remote images" banner.
const BANNER_HEIGHT: u32 = 26;
const TICK_MS: u32 = 33;

struct HtmlView {
    id: usize,
    /// Height of the header label above the body inside `panel`.
    header_h: u32,
    /// Height of the attachment strip below the body.
    footer_h: u32,
    webview: WebView,
    panel: anyui::View,
    banner: anyui::Button,
    /// "Always load from this sender" below the banner.
    banner_always: anyui::Button,
    always_shown: bool,
    /// Address of the sender of the shown mail (lower case).
    sender: String,
    /// Remote image URLs of the current mail that were not loaded yet.
    remote_urls: Vec<String>,
    loaded: bool,
    pending_tiles: bool,
    last_scroll: i32,
    last_size: (u32, u32),
    /// Sanitized HTML of the shown message (re-rendered on theme change).
    html: String,
    /// Link under the mouse pointer (shown in the status bar).
    hover_url: Option<String>,
    /// Status text to restore when the pointer leaves the link.
    saved_status: String,
    /// Whether the dark stylesheet is applied to the current message.
    dark: bool,
    /// Theme the current message was rendered for.
    light_theme: bool,
    /// User-selected message zoom in percent.
    zoom: u16,
}

/// All web views (main preview, tabs, message windows). Slots of closed
/// views stay `None` so ids remain stable.
static mut VIEWS: Vec<Option<alloc::boxed::Box<HtmlView>>> = Vec::new();
static mut TIMER_STARTED: bool = false;

fn views() -> &'static mut Vec<Option<alloc::boxed::Box<HtmlView>>> {
    unsafe { &mut *core::ptr::addr_of_mut!(VIEWS) }
}

fn view(id: usize) -> Option<&'static mut HtmlView> {
    views().get_mut(id).and_then(|v| v.as_deref_mut())
}

/// Create a web view inside `panel` (hidden until a message needs it) and
/// return its id. `header_h` is the height of the header above the body.
pub(crate) fn init(panel: &anyui::View, header_h: u32) -> usize {
    let id = views().len();
    let banner = anyui::Button::new("");
    banner.set_dock(anyui::DOCK_TOP);
    banner.set_size(800, BANNER_HEIGHT);
    banner.on_click(move |_| load_remote_images(id));
    panel.add(&banner);
    banner.set_visible(false);
    let banner_always = anyui::Button::new("");
    banner_always.set_dock(anyui::DOCK_TOP);
    banner_always.set_size(800, BANNER_HEIGHT);
    banner_always.on_click(move |_| always_load_from_sender(id));
    panel.add(&banner_always);
    banner_always.set_visible(false);

    let mut webview = WebView::new(800, 350);
    webview.set_link_callback(on_event, id as u64);
    webview.scroll_view().set_dock(anyui::DOCK_FILL);
    panel.add(webview.scroll_view());
    webview.scroll_view().set_visible(false);

    views().push(Some(alloc::boxed::Box::new(HtmlView {
            id,
            header_h,
            footer_h: 0,
            webview,
            panel: panel.clone(),
            banner,
            banner_always,
            always_shown: false,
            sender: String::new(),
            remote_urls: Vec::new(),
            loaded: false,
            pending_tiles: false,
            last_scroll: 0,
            last_size: (0, 0),
            html: String::new(),
            hover_url: None,
            saved_status: String::new(),
            dark: false,
            light_theme: anyui::theme::is_light(),
            zoom: 100,
    })));
    unsafe {
        if !TIMER_STARTED {
            TIMER_STARTED = true;
            anyui::set_timer(TICK_MS, tick);
        }
    }
    id
}

/// The header above the body changed height.
pub(crate) fn set_header_height(id: usize, h: u32) {
    if let Some(v) = view(id) {
        v.header_h = h;
        if v.loaded {
            sync_size(v, true);
        }
    }
}

/// The attachment strip below the body changed height.
pub(crate) fn set_footer_height(id: usize, h: u32) {
    if let Some(v) = view(id) {
        v.footer_h = h;
        if v.loaded {
            sync_size(v, true);
        }
    }
}

/// Drop the web view `id` (its tab or window is going away).
pub(crate) fn destroy(id: usize) {
    crate::image_loader::cancel(id as u32);
    if let Some(slot) = views().get_mut(id) {
        if let Some(v) = slot.as_deref_mut() {
            set_hover(v, None);
        }
        *slot = None;
    }
}

/// Render `html` in the web view and show it.
pub(crate) fn show(id: usize, html: &str, attachments: &[Attachment], sender: &str) {
    let Some(v) = view(id) else { return };
    crate::image_loader::cancel(id as u32);
    v.sender = ascii_lower(sender.trim());
    set_hover(v, None);
    // New document: drop images and state of the previous message.
    v.webview.navigate_clear();
    v.remote_urls.clear();
    v.html = sanitize(html);
    v.light_theme = anyui::theme::is_light();
    render_current(v, Some(attachments));
}

/// Parse and render `v.html` for the current theme.
fn render_current(v: &mut HtmlView, fresh_with: Option<&[Attachment]>) {
    let fresh = fresh_with.is_some();
    let attachments = fresh_with.unwrap_or(&[]);
    sync_size(v, true);
    // Dark mode only for mails that do not paint their own backgrounds;
    // mails with explicit colors stay as designed (light) so that text and
    // background keep their intended contrast.
    v.dark = !v.light_theme && !sets_own_colors(&v.html);
    v.webview.clear_stylesheets();
    if v.dark {
        v.webview.add_stylesheet(DARK_CSS);
    }
    if v.zoom != 100 {
        let css = format!("body {{ font-size: {}% !important; }}", v.zoom);
        v.webview.add_stylesheet(&css);
    }
    v.webview.set_url("");
    v.webview.set_html_no_js(&v.html);
    if fresh {
        collect_images(v, attachments);
    }
    v.webview.scroll_view().set_state(0);
    v.last_scroll = 0;
    v.loaded = true;
    v.pending_tiles = v.webview.render_viewport_at(0);
    v.webview.scroll_view().set_visible(true);
}

/// Hide the web view (plain-text messages use the text editor).
pub(crate) fn hide(id: usize) {
    let Some(v) = view(id) else { return };
    crate::image_loader::cancel(id as u32);
    set_hover(v, None);
    v.remote_urls.clear();
    v.banner.set_visible(false);
    { v.banner_always.set_visible(false); v.always_shown = false; }
    if v.loaded {
        v.loaded = false;
        v.pending_tiles = false;
        v.webview.scroll_view().set_visible(false);
    }
}

/// True if the mail sets background or text colors itself.
fn sets_own_colors(html: &str) -> bool {
    let lower = ascii_lower(html);
    ["background", "bgcolor", "color:", "color=", "<font"]
        .iter()
        .any(|k| lower.contains(k))
}

const DARK_CSS: &str = "html, body { background-color: #1e1e1e; color: #e0e0e0; } \
    a { color: #6cb6ff; } blockquote { color: #b0b0b0; }";

pub(crate) fn is_active(id: usize) -> bool {
    view(id).map_or(false, |v| v.loaded)
}

/// Change the text zoom of one HTML message and re-render it.
pub(crate) fn set_zoom(id: usize, percent: u16) {
    let Some(v) = view(id) else { return };
    let percent = percent.clamp(50, 200);
    if v.zoom == percent { return; }
    v.zoom = percent;
    if v.loaded { render_current(v, None); }
}

pub(crate) fn zoom(id: usize) -> u16 {
    view(id).map_or(100, |v| v.zoom)
}

fn sync_size(v: &mut HtmlView, force: bool) {
    let (w, h) = v.panel.get_size();
    let rows = if v.remote_urls.is_empty() {
        0
    } else if v.always_shown {
        2
    } else {
        1
    };
    let banner = rows * BANNER_HEIGHT;
    let h = h.saturating_sub(v.header_h + v.footer_h + banner);
    if w == 0 || h == 0 || (!force && (w, h) == v.last_size) {
        return;
    }
    v.last_size = (w, h);
    v.webview.resize(w, h);
}

fn tick() {
    for id in 0..views().len() {
        if let Some(v) = view(id) {
            tick_view(v);
        }
    }
}

fn tick_view(v: &mut HtmlView) {
    if !v.loaded {
        return;
    }
    if anyui::theme::is_light() != v.light_theme {
        // Theme switched while a mail is open: render it again.
        v.light_theme = !v.light_theme;
        render_current(v, None);
    }
    apply_fetched(v);
    sync_size(v, false);
    let scroll = v.webview.scroll_view().get_state() as i32;
    if v.pending_tiles || scroll != v.last_scroll {
        v.last_scroll = scroll;
        v.pending_tiles = v.webview.render_viewport_at(scroll);
    }
}

extern "C" fn on_event(ctrl_id: u32, event_type: u32, userdata: u64) {
    let Some(v) = view(userdata as usize) else { return };
    match event_type {
        anyui::EVENT_MOUSE_MOVE => {
            if let Some((x, y, s)) = v.webview.canvas_viewport_point(ctrl_id) {
                // Extends a running selection drag.
                v.webview.handle_mouse_move_at_viewport(x, y, s);
                if v.webview.has_selection() {
                    v.pending_tiles = true;
                }
                let url = v.webview.hit_test_link_viewport(x, y, s).map(String::from);
                set_hover(v, url);
            } else {
                set_hover(v, None);
            }
            return;
        }
        anyui::EVENT_MOUSE_LEAVE => {
            set_hover(v, None);
            return;
        }
        anyui::EVENT_MOUSE_DOWN => {
            if let Some((x, y, s)) = v.webview.canvas_viewport_point(ctrl_id) {
                // Focus the canvas so that Ctrl+C / Ctrl+A reach us.
                anyui::Control::from_id(ctrl_id).focus();
                v.webview.handle_mouse_button_at_viewport(x, y, s, true);
                v.pending_tiles = true;
            }
            return;
        }
        anyui::EVENT_KEY => {
            let ev = anyui::get_key_info();
            let code = if ev.char_code != 0 { ev.char_code } else { ev.keycode };
            let key = char::from_u32(code).unwrap_or_default().to_ascii_uppercase();
            if ev.ctrl() && !ev.shift() {
                if key == 'C' {
                    copy_selection_of(v);
                } else if key == 'A' {
                    v.webview.select_all();
                    v.pending_tiles = true;
                }
            }
            return;
        }
        _ => {}
    }
    let link = match event_type {
        // Tile canvases report the click position through down/up events.
        // A release that ends a selection drag is not a click.
        anyui::EVENT_MOUSE_UP => v.webview.canvas_viewport_point(ctrl_id).and_then(|(x, y, s)| {
            let clicked = v.webview.handle_mouse_button_at_viewport(x, y, s, false);
            v.pending_tiles = true;
            if !clicked {
                return None;
            }
            let url = String::from(v.webview.hit_test_link_viewport(x, y, s)?);
            let text = anchor_text(v, x, y, s);
            Some((url, text))
        }),
        // Legacy per-control links (no tile canvas).
        anyui::EVENT_CLICK if v.webview.canvas_viewport_point(ctrl_id).is_none() => v
            .webview
            .link_url_for(ctrl_id)
            .map(|u| (String::from(u), String::new())),
        _ => None,
    };
    if let Some((url, text)) = link {
        open_link(&url, &text);
    }
}

/// Copy the selected text of a view to the clipboard. Returns false if
/// nothing is selected.
fn copy_selection_of(v: &mut HtmlView) -> bool {
    let Some(text) = v.webview.selected_text().filter(|t| !t.is_empty()) else { return false };
    anyui::clipboard_set(&text);
    // The hover text would otherwise restore an outdated status later.
    v.saved_status = String::from(anyos_std::i18n::t("Selected text copied"));
    crate::app().status_label.set_text(&v.saved_status);
    true
}

/// Copy the selection of whichever message view has one (Ctrl+C on the
/// window when the focus is not on the message body).
pub(crate) fn copy_any_selection() -> bool {
    for id in 0..views().len() {
        if let Some(v) = view(id) {
            if v.loaded && v.webview.has_selection() && copy_selection_of(v) {
                return true;
            }
        }
    }
    false
}

/// Show the real target of the link under the pointer in the status bar, so
/// that redirect links ("Zum Angebot" -> tracker.example/r?u=...) are visible
/// before the click.
fn set_hover(v: &mut HtmlView, url: Option<String>) {
    if v.hover_url == url {
        return;
    }
    let status = &crate::app().status_label;
    match &url {
        Some(u) => {
            if v.hover_url.is_none() {
                let mut buf = [0u8; 256];
                let n = (status.get_text(&mut buf) as usize).min(buf.len());
                v.saved_status = String::from(core::str::from_utf8(&buf[..n]).unwrap_or(""));
            }
            status.set_text(&format!("{} {}", anyos_std::i18n::t("Link target:"), clip(u.trim(), 160)));
        }
        None => status.set_text(&v.saved_status),
    }
    v.hover_url = url;
}

/// Visible text of the `<a>` element under the viewport point.
fn anchor_text(v: &HtmlView, x: i32, y: i32, scroll: i32) -> String {
    let Some(dom) = v.webview.dom() else { return String::new() };
    let mut node = v.webview.hit_test_node_viewport(x, y, scroll);
    while let Some(id) = node {
        if dom.tag(id) == Some(libwebview::dom::Tag::A) {
            return dom.text_content(id);
        }
        node = dom.nodes[id].parent;
    }
    String::new()
}

/// Open a clicked link: `mailto:` starts a new message, `http(s)` goes to
/// Surf, everything else is ignored. Suspicious links ask first.
fn open_link(url: &str, text: &str) {
    let url = url.trim();
    let lower = link::ascii_lower(url);
    if link::is_mailto(url) {
        let Some(m) = link::parse_mailto(url) else { return };
        match link::check_mailto(&m, text) {
            None => crate::open_compose_with(crate::ComposeMode::New, Some(m)),
            Some(why) => {
                let mut draft = Some(m);
                confirm(&why, url, anyos_std::i18n::t("Write message"), move || {
                    if let Some(m) = draft.take() {
                        crate::open_compose_with(crate::ComposeMode::New, Some(m));
                    }
                });
            }
        }
    } else if lower.starts_with("http://") || lower.starts_with("https://") {
        match link::check_web_link(url, text) {
            None => launch_browser(url),
            Some(why) => {
                let target = String::from(url);
                confirm(&why, url, anyos_std::i18n::t("Open link"), move || launch_browser(&target));
            }
        }
    }
}

fn launch_browser(url: &str) {
    anyos_std::process::launch_app("/Applications/Surf.app", &anyos_std::format!("Surf {}", url));
}

/// Small confirmation window naming the reason and the real target.
fn confirm(why: &link::Suspicion, url: &str, action: &str, run: impl FnMut() + 'static) {
    let t = anyos_std::i18n::t;
    let reason = match why {
        link::Suspicion::Mismatch { shown, real } => format!(
            "{} \"{}\", {} \"{}\".",
            t("The link text shows"),
            clip(shown, 60),
            t("but the link leads to"),
            clip(real, 60)
        ),
        link::Suspicion::UserInfo => String::from(t(
            "This link contains a user name in front of the host name, a common phishing trick.",
        )),
        link::Suspicion::Punycode => String::from(t(
            "The host name uses special characters that can imitate another website.",
        )),
        link::Suspicion::IpHost => String::from(t(
            "This link points to a numeric address instead of a website name.",
        )),
    };

    let win = anyui::Window::new(t("Check this link"), -1, -1, 520, 230);
    // Modal: the main window ignores input until this dialog is closed.
    win.set_modal(&crate::app().win);
    let head = anyui::Label::new(&reason);
    head.set_position(16, 14);
    head.set_size(488, 56);
    win.add(&head);

    let target = anyui::Label::new(&clip(url, 200));
    target.set_position(16, 78);
    target.set_size(488, 56);
    win.add(&target);

    let hint = anyui::Label::new(t("Only continue if you trust the sender."));
    hint.set_position(16, 140);
    hint.set_size(488, 20);
    win.add(&hint);

    let cancel = style::Pill::new(&win, 300, 180, 96, 28, t("Cancel"), style::Kind::Secondary);
    let go = style::Pill::new(&win, 404, 180, 100, 28, action, style::Kind::Secondary);

    let w1 = win.clone();
    cancel.on_click(move |_| w1.destroy());
    let w2 = win.clone();
    let mut run = run;
    go.on_click(move |_| {
        w2.destroy();
        run();
    });
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return String::from(s);
    }
    let mut r: String = s.chars().take(max).collect();
    r.push_str("...");
    r
}

// ── Sanitizing ─────────────────────────────────────────────────────────────

/// Elements removed together with their content.
const DROP_WITH_CONTENT: [&str; 6] = ["script", "iframe", "object", "embed", "applet", "noscript"];
/// Void/other elements removed (tag only).
const DROP_TAG: [&str; 3] = ["link", "base", "meta"];

fn ascii_lower(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        r.push(c.to_ascii_lowercase());
    }
    r
}

/// Remove active content from untrusted mail HTML.
pub(crate) fn sanitize(html: &str) -> String {
    // ASCII lowercasing keeps byte offsets identical to `html`.
    let lower = ascii_lower(html);
    let bytes = lower.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            // Copy the run up to the next '<' in one step.
            let next = lower[i..].find('<').map_or(bytes.len(), |p| i + p);
            out.push_str(&html[i..next]);
            i = next;
            continue;
        }
        let (name, is_close) = tag_name(&lower, i);
        if !is_close && DROP_WITH_CONTENT.iter().any(|t| *t == name) {
            // Skip through the matching close tag (or to the end).
            let close = anyos_std::format!("</{}", name);
            i = match lower[i..].find(close.as_str()) {
                Some(p) => skip_tag(bytes, i + p),
                None => bytes.len(),
            };
            continue;
        }
        if DROP_WITH_CONTENT.iter().any(|t| *t == name) || DROP_TAG.iter().any(|t| *t == name) {
            i = skip_tag(bytes, i);
            continue;
        }
        let end = skip_tag(bytes, i);
        out.push_str(&strip_event_attrs(&html[i..end]));
        i = end;
    }
    out
}

/// Lowercase element name of the tag starting at `start` and whether it is a
/// closing tag.
fn tag_name(lower: &str, start: usize) -> (&str, bool) {
    let rest = &lower[start + 1..];
    let (rest, close) = match rest.strip_prefix('/') {
        Some(r) => (r, true),
        None => (rest, false),
    };
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric()))
        .unwrap_or(rest.len());
    (&rest[..end], close)
}

/// Index just past the '>' that ends the tag at `start`.
fn skip_tag(bytes: &[u8], start: usize) -> usize {
    let mut quote = 0u8;
    let mut i = start;
    while i < bytes.len() {
        let c = bytes[i];
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
        } else if c == b'"' || c == b'\'' {
            quote = c;
        } else if c == b'>' {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

/// Drop `on*=` event handler attributes and `javascript:` URLs from one tag.
fn strip_event_attrs(tag: &str) -> String {
    let lower = ascii_lower(tag);
    if !lower.contains(" on") && !lower.contains("javascript:") {
        return String::from(tag);
    }
    let b = tag.as_bytes();
    let lb = lower.as_bytes();
    let mut out = String::with_capacity(tag.len());
    let mut run = 0; // start of the not-yet-copied run
    let mut i = 0;
    let mut quote = 0u8;
    while i < b.len() {
        let c = b[i];
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
            i += 1;
            continue;
        }
        if c == b'"' || c == b'\'' {
            quote = c;
            i += 1;
            continue;
        }
        let at_attr_start = i > 0 && matches!(b[i - 1], b' ' | b'\t' | b'\n' | b'\r');
        if at_attr_start && lb[i] == b'o' && i + 1 < lb.len() && lb[i + 1] == b'n' {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b'=' | b'>' | b' ') {
                j += 1;
            }
            if j < b.len() && b[j] == b'=' {
                j += 1;
                if j < b.len() && (b[j] == b'"' || b[j] == b'\'') {
                    let q = b[j];
                    j += 1;
                    while j < b.len() && b[j] != q {
                        j += 1;
                    }
                    j += 1;
                } else {
                    while j < b.len() && !matches!(b[j], b' ' | b'>') {
                        j += 1;
                    }
                }
                let j = j.min(b.len());
                out.push_str(&tag[run..i]);
                run = j;
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&tag[run..]);

    // Neutralise remaining javascript: URLs (case-insensitive).
    let lower = ascii_lower(&out);
    let mut res = String::with_capacity(out.len());
    let mut last = 0;
    while let Some(p) = lower[last..].find("javascript:") {
        res.push_str(&out[last..last + p]);
        res.push_str("blocked:");
        last += p + "javascript:".len();
    }
    res.push_str(&out[last..]);
    res
}

// ── Images ─────────────────────────────────────────────────────────────────

/// Decode an encoded raster image into ARGB pixels.
fn decode_raster(data: &[u8]) -> Option<(Vec<u32>, u32, u32)> {
    let info = libimage_client::probe(data)?;
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || w > 8192 || h > 8192 || (w as u64 * h as u64) > 16_000_000 {
        return None;
    }
    let mut pixels = anyos_std::vec![0u32; (w * h) as usize];
    let mut scratch = anyos_std::vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(data, &mut pixels, &mut scratch).ok()?;
    Some((pixels, w, h))
}

/// Add encoded image bytes under the DOM key `src`. Returns true if the
/// image can change the layout.
fn add_encoded(v: &mut HtmlView, src: &str, data: &[u8]) -> Option<bool> {
    let (pixels, w, h) = decode_raster(data)?;
    Some(v.webview.add_image_and_get_layout_effect(src, pixels, w, h))
}

/// Find all images of the freshly parsed mail. Inline (`cid:`, `data:`)
/// images are shown right away; remote ones wait for the user's consent.
fn collect_images(v: &mut HtmlView, attachments: &[Attachment]) {
    let mut sources: Vec<String> = Vec::new();
    if let Some(dom) = v.webview.dom() {
        for id in 0..dom.nodes.len() {
            if dom.tag(id) == Some(libwebview::dom::Tag::Img) || dom.has_tag_name(id, "a-img") {
                if let Some(src) = dom.image_url(id) {
                    if !sources.contains(&src) {
                        sources.push(src);
                    }
                }
            }
        }
    }

    let mut relayout = false;
    for src in sources {
        let lower = ascii_lower(&src);
        if let Some(cid) = lower.strip_prefix("cid:") {
            let found = attachments.iter().find(|a| {
                !a.content_id.is_empty() && ascii_lower(&a.content_id) == cid.trim()
            });
            if let Some(att) = found {
                relayout |= add_encoded(v, &src, &att.data).unwrap_or(false);
            }
        } else if lower.starts_with("data:image/") {
            if let Some(comma) = src.find(',') {
                if lower[..comma].ends_with(";base64") && !lower.starts_with("data:image/svg") {
                    let bytes = crate::mail::base64::decode_str(&src[comma + 1..]);
                    relayout |= add_encoded(v, &src, &bytes).unwrap_or(false);
                }
            }
        } else if (lower.starts_with("http://") || lower.starts_with("https://"))
            && v.remote_urls.len() < crate::image_loader::MAX_IMAGES
        {
            v.remote_urls.push(src);
        }
    }
    if relayout {
        v.webview.relayout();
    }

    let cfg = &crate::app().config;
    let known = sender_allowed(&cfg.image_senders, &v.sender);
    if v.remote_urls.is_empty() {
        v.banner.set_visible(false);
        { v.banner_always.set_visible(false); v.always_shown = false; }
    } else if known || cfg.remote_images == 1 {
        // The user allowed these images in advance.
        let urls = core::mem::take(&mut v.remote_urls);
        v.banner.set_visible(false);
        { v.banner_always.set_visible(false); v.always_shown = false; }
        crate::image_loader::start(v.id as u32, urls);
    } else if cfg.remote_images == 2 {
        // Blocked without asking.
        v.remote_urls.clear();
        v.banner.set_visible(false);
        { v.banner_always.set_visible(false); v.always_shown = false; }
    } else {
        let label = format!(
            "{} ({})",
            anyos_std::i18n::t("Load remote images"),
            v.remote_urls.len()
        );
        v.banner.set_text(&label);
        v.banner.set_visible(true);
        if v.sender.contains('@') {
            v.banner_always.set_text(&format!(
                "{} {}",
                anyos_std::i18n::t("Always load images from"),
                v.sender
            ));
            { v.banner_always.set_visible(true); v.always_shown = true; }
        } else {
            { v.banner_always.set_visible(false); v.always_shown = false; }
        }
    }
    sync_size(v, true);
}

/// Whether `sender` is on the list of senders whose images are loaded.
fn sender_allowed(list: &str, sender: &str) -> bool {
    !sender.is_empty() && list.lines().any(|l| l.trim().eq_ignore_ascii_case(sender))
}

/// Second banner button: remember the sender and load the images.
fn always_load_from_sender(id: usize) {
    let Some(v) = view(id) else { return };
    if v.sender.contains('@') {
        let cfg = &mut crate::app().config;
        if !sender_allowed(&cfg.image_senders, &v.sender) {
            if !cfg.image_senders.is_empty() && !cfg.image_senders.ends_with('\n') {
                cfg.image_senders.push('\n');
            }
            cfg.image_senders.push_str(&v.sender);
            cfg.save();
        }
    }
    load_remote_images(id);
}

/// Banner click: the user agreed to load this message's remote images.
fn load_remote_images(id: usize) {
    let Some(v) = view(id) else { return };
    if v.remote_urls.is_empty() {
        return;
    }
    let urls = core::mem::take(&mut v.remote_urls);
    v.banner.set_visible(false);
    { v.banner_always.set_visible(false); v.always_shown = false; }
    sync_size(v, true);
    crate::image_loader::start(v.id as u32, urls);
}

/// Decode downloaded images (one per tick keeps the UI responsive).
fn apply_fetched(v: &mut HtmlView) {
    let mut fetched = crate::image_loader::drain(v.id as u32);
    if fetched.is_empty() {
        return;
    }
    let mut relayout = false;
    for item in fetched.drain(..) {
        relayout |= add_encoded(v, &item.url, &item.data).unwrap_or(false);
    }
    if relayout {
        v.webview.relayout();
    }
    v.pending_tiles = true;
}
