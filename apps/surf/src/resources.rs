// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Async resource loading for the Surf browser.
//!
//! Covers:
//! - HTTP response body decoding (charset detection, Latin-1 → UTF-8)
//! - External CSS stylesheet discovery and submission to the network worker
//! - External image discovery and submission to the network worker
//! - SVG rasterisation and raster image decoding helpers for worker threads

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use libwebview::inline_svg::{apply_svg_inherited_color, raster_target};

pub(crate) const FAVICON_SRC_PREFIX: &str = "surf-internal:favicon:";
const FAVICON_SIZE: u32 = 16;

fn fnv1a64(data: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for &b in data.as_bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash ^ ((data.len() as u64) << 32)
}

pub(crate) fn is_favicon_src(src: &str) -> bool {
    src.starts_with(FAVICON_SRC_PREFIX)
}

pub(crate) fn scale_icon_pixels(src: &[u32], sw: u32, sh: u32) -> Option<(Vec<u32>, u32, u32)> {
    if src.is_empty() || sw == 0 || sh == 0 {
        return None;
    }
    if sw == FAVICON_SIZE && sh == FAVICON_SIZE {
        return Some((Vec::from(src), sw, sh));
    }
    let mut dst = vec![0u32; (FAVICON_SIZE * FAVICON_SIZE) as usize];
    for y in 0..FAVICON_SIZE {
        let sy = (y * sh / FAVICON_SIZE).min(sh - 1);
        for x in 0..FAVICON_SIZE {
            let sx = (x * sw / FAVICON_SIZE).min(sw - 1);
            dst[(y * FAVICON_SIZE + x) as usize] = src[(sy * sw + sx) as usize];
        }
    }
    Some((dst, FAVICON_SIZE, FAVICON_SIZE))
}

pub(crate) fn image_request_key_for_url(url: &crate::http::Url) -> String {
    crate::ui::format_url(url)
}

fn remember_image_request_alias(tab: &mut crate::tab::TabState, request_key: &str, src: &str) {
    if tab
        .image_request_aliases
        .iter()
        .any(|alias| alias.request_key == request_key && alias.src == src)
    {
        return;
    }
    tab.image_request_aliases
        .push(crate::tab::ImageRequestAlias {
            request_key: String::from(request_key),
            src: String::from(src),
        });
}

fn materialize_decoded_image_alias(
    tab: &mut crate::tab::TabState,
    request_key: &str,
    src: &str,
) -> Option<bool> {
    if tab.webview.has_decoded_image(src) {
        return Some(false);
    }
    let source_src = tab
        .image_request_aliases
        .iter()
        .find(|alias| {
            alias.request_key == request_key
                && alias.src != src
                && tab.webview.has_decoded_image(&alias.src)
        })
        .map(|alias| alias.src.clone());
    let Some(source_src) = source_src else {
        return None;
    };
    let Some((pixels, width, height)) = tab
        .webview
        .images
        .get_ref(&source_src)
        .map(|entry| (entry.pixels.clone(), entry.width, entry.height))
    else {
        return None;
    };
    let needs_layout = tab
        .webview
        .add_image_and_get_layout_effect(src, pixels, width, height);
    Some(needs_layout)
}

fn mark_image_requested(tab_index: usize, request_key: &str, src: &str) -> bool {
    let mut refresh_alias: Option<bool> = None;
    let should_submit = {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            return false;
        }
        let tab = &mut st.tabs[tab_index];
        if tab.webview.has_decoded_image(src) {
            return false;
        }
        let already_requested = tab
            .requested_image_urls
            .iter()
            .any(|existing| existing == request_key);
        remember_image_request_alias(tab, request_key, src);
        if already_requested {
            refresh_alias = materialize_decoded_image_alias(tab, request_key, src);
            false
        } else {
            tab.requested_image_urls.push(String::from(request_key));
            true
        }
    };
    if let Some(needs_layout) = refresh_alias {
        if needs_layout {
            crate::request_layout_refresh(tab_index);
        } else {
            crate::request_image_refresh(tab_index);
        }
    }
    should_submit
}

pub(crate) fn resolve_css_resource_urls(css: &str, css_url: &crate::http::Url) -> String {
    libwebview::css::rewrite_urls(css, |raw| resolve_css_url(css_url, raw))
}

fn resolve_css_url(css_url: &crate::http::Url, raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('#')
        || starts_with_ignore_case(trimmed, "data:")
        || starts_with_ignore_case(trimmed, "blob:")
        || starts_with_ignore_case(trimmed, "http://")
        || starts_with_ignore_case(trimmed, "https://")
        || trimmed.starts_with("//")
    {
        return String::from(raw_url);
    }
    let resolved = crate::http::resolve_url(css_url, trimmed);
    crate::ui::format_url(&resolved)
}

fn starts_with_ignore_case(value: &str, prefix: &str) -> bool {
    value
        .as_bytes()
        .get(..prefix.len())
        .is_some_and(|slice| slice.eq_ignore_ascii_case(prefix.as_bytes()))
}

fn parse_dimension_attr(value: &str) -> Option<i32> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let digits = trimmed
        .trim_end_matches(|c: char| c.is_ascii_whitespace())
        .trim_end_matches("px")
        .trim();
    digits.parse::<i32>().ok().filter(|v| *v > 0)
}

fn parse_pxish_i32(value: &str) -> Option<i32> {
    let value = value.trim();
    if value.is_empty() || value.ends_with('%') || value.eq_ignore_ascii_case("auto") {
        return None;
    }
    let value = value.strip_suffix("px").unwrap_or(value).trim();
    let mut end = 0usize;
    let mut seen_digit = false;
    for (idx, ch) in value.char_indices() {
        if ch.is_ascii_digit() {
            seen_digit = true;
            end = idx + ch.len_utf8();
            continue;
        }
        if ch == '.' {
            end = idx;
            break;
        }
        if idx == 0 && (ch == '+' || ch == '-') {
            end = ch.len_utf8();
            continue;
        }
        break;
    }
    if !seen_digit {
        return None;
    }
    value[..end].parse::<i32>().ok().filter(|v| *v > 0)
}

fn iframe_style_dimensions(style: Option<&str>) -> (Option<i32>, Option<i32>) {
    let Some(style) = style else {
        return (None, None);
    };
    let mut width = None;
    let mut height = None;
    for decl in style.split(';') {
        let Some((name, value)) = decl.split_once(':') else {
            continue;
        };
        let parsed = parse_pxish_i32(value.trim());
        match name.trim().to_ascii_lowercase().as_str() {
            "width" => width = parsed.or(width),
            "height" => height = parsed.or(height),
            _ => {}
        }
    }
    (width, height)
}

fn explicit_image_decode_hints(
    webview: &libwebview::WebView,
    node_id: usize,
    bounds: Option<(i32, i32, i32, i32)>,
) -> (Option<i32>, Option<i32>) {
    let Some((_, _, box_w, box_h)) = bounds else {
        return (None, None);
    };
    let Some(style) = webview.resolved_style_ref(node_id) else {
        return (None, None);
    };
    let width = if style.width.is_some() && box_w > 0 {
        Some(box_w)
    } else {
        None
    };
    let height = if style.height.is_some() && box_h > 0 {
        Some(box_h)
    } else {
        None
    };
    (width, height)
}

fn image_decode_dimensions(
    dom: &libwebview::dom::Dom,
    webview: &libwebview::WebView,
    node_id: usize,
) -> (Option<i32>, Option<i32>) {
    let bounds = webview.node_bounds(node_id);
    let (css_w, css_h) = explicit_image_decode_hints(webview, node_id, bounds);
    let has_attr_w = dom
        .attr(node_id, "width")
        .and_then(parse_dimension_attr)
        .is_some();
    let has_attr_h = dom
        .attr(node_id, "height")
        .and_then(parse_dimension_attr)
        .is_some();
    let attr_bounds = bounds.and_then(|(_, _, w, h)| {
        if w > 0 && h > 0 && (has_attr_w || has_attr_h) {
            Some((w, h))
        } else {
            None
        }
    });
    (
        css_w.or_else(|| attr_bounds.map(|(w, _)| w)),
        css_h.or_else(|| attr_bounds.map(|(_, h)| h)),
    )
}

fn deferred_image_rank(
    dom_index: usize,
    width: Option<i32>,
    height: Option<i32>,
    lazy_requested: bool,
    high_priority: bool,
) -> i32 {
    let mut score = 0i32;
    if high_priority {
        score += 5000;
    }
    if lazy_requested {
        score -= 5000;
    }
    if let (Some(w), Some(h)) = (width, height) {
        let area = w.saturating_mul(h);
        score += (area / 1500).clamp(0, 1800);
        if w >= 600 || h >= 300 {
            score += 400;
        }
    } else if width.is_some() || height.is_some() {
        score += 120;
    }
    score += 512usize.saturating_sub(dom_index) as i32;
    score
}

fn should_defer_font_face(display: libwebview::css::FontDisplay) -> bool {
    matches!(
        display,
        libwebview::css::FontDisplay::Swap
            | libwebview::css::FontDisplay::Fallback
            | libwebview::css::FontDisplay::Optional
    )
}

// ═══════════════════════════════════════════════════════════
// HTTP body decoding
// ═══════════════════════════════════════════════════════════

/// Decode an HTTP response body to a UTF-8 `String`.
///
/// Prefers valid UTF-8 regardless of the declared charset (many servers
/// incorrectly claim `ISO-8859-1` while sending UTF-8).  Falls back to
/// Latin-1 → UTF-8 transcoding when the body is not valid UTF-8.
pub(crate) fn decode_http_body(body: &[u8], headers: &str) -> String {
    // Happy path: valid UTF-8 — use it directly.
    if let Ok(s) = core::str::from_utf8(body) {
        return String::from(s);
    }

    // Body is not valid UTF-8; inspect charset declarations.
    let charset =
        detect_charset_from_headers(headers).or_else(|| detect_charset_from_html_bytes(body));

    match charset.as_deref() {
        Some("iso-8859-1") | Some("latin1") | Some("latin-1") | Some("windows-1252") | None => {
            latin1_to_utf8(body)
        }
        _ => String::from_utf8_lossy(body).into_owned(),
    }
}

/// Extract the charset from the `Content-Type` response header, if present.
fn detect_charset_from_headers(headers: &str) -> Option<String> {
    let ct = crate::http::find_header_value(headers, "content-type")?;
    extract_charset(ct)
}

/// Scan the first 2 KiB of the body for a `charset=` declaration in HTML
/// `<meta>` tags.
fn detect_charset_from_html_bytes(body: &[u8]) -> Option<String> {
    let scan_len = body.len().min(2048);
    // Only inspect the ASCII-safe prefix (non-UTF-8 bytes outside this range
    // cannot appear in the `charset=` attribute name anyway).
    let text = core::str::from_utf8(&body[..scan_len]).unwrap_or("");
    let lower = text.to_ascii_lowercase();

    if let Some(pos) = lower.find("charset=") {
        let rest = &lower[pos + 8..];
        let rest = rest.trim_start_matches(['"', '\'', ' '].as_ref());
        let end = rest
            .find(|c: char| c == '"' || c == '\'' || c == ';' || c == ' ' || c == '>')
            .unwrap_or(rest.len());
        let charset = rest[..end].trim();
        if !charset.is_empty() {
            return Some(String::from(charset));
        }
    }
    None
}

/// Parse the `charset` parameter out of a `Content-Type` header value.
fn extract_charset(content_type: &str) -> Option<String> {
    let lower = content_type.to_ascii_lowercase();
    if let Some(pos) = lower.find("charset=") {
        let rest = &lower[pos + 8..];
        let rest = rest.trim_start_matches(['"', '\''].as_ref());
        let end = rest
            .find(|c: char| c == '"' || c == '\'' || c == ';' || c == ' ')
            .unwrap_or(rest.len());
        let charset = rest[..end].trim();
        if !charset.is_empty() {
            return Some(String::from(charset));
        }
    }
    None
}

/// Transcode ISO-8859-1 / Latin-1 bytes to a UTF-8 `String`.
///
/// Every Latin-1 code point maps 1:1 to the same Unicode scalar value, so a
/// simple cast `b as char` is correct.
fn latin1_to_utf8(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(b as char);
    }
    out
}

// ═══════════════════════════════════════════════════════════
// CSS stylesheet discovery — submits to network worker
// ═══════════════════════════════════════════════════════════

/// Scan the DOM for `<link rel="stylesheet">` tags and submit them to the
/// background network worker for async fetching.
///
/// The page is rendered immediately with only the built-in user-agent CSS;
/// each external stylesheet is applied and the layout refreshed as it arrives,
/// giving a progressive-rendering effect without blocking the UI thread.
pub(crate) fn queue_stylesheets(
    tab: &mut crate::tab::TabState,
    base_url: &crate::http::Url,
    tab_index: usize,
) -> usize {
    let Some(dom) = tab.webview.dom() else { return 0 };
    let generation = tab.load_state.generation;
    let mut count = 0u32;

    for (i, node) in dom.nodes.iter().enumerate() {
        if let libwebview::dom::NodeType::Element {
            tag: libwebview::dom::Tag::Link,
            ..
        } = &node.node_type
        {
            let rel = dom.attr(i, "rel").unwrap_or("");
            if !rel
                .split_ascii_whitespace()
                .any(|tok| tok.eq_ignore_ascii_case("stylesheet"))
            {
                continue;
            }
            if let Some(href) = dom.attr(i, "href") {
                if !href.is_empty() && node.parent.is_some() {
                    let Some(link_serial) = tab.stylesheet_links.begin(i, href) else {
                        continue;
                    };
                    let css_url = crate::http::resolve_url(base_url, href);
                    crate::net_worker::submit(crate::net_worker::FetchRequest::Css {
                        link_serial,
                        source_order: vec![i, usize::MAX],
                        tab_index,
                        href: crate::ui::format_url(&css_url),
                        url: css_url,
                        generation,
                    });
                    count += 1;
                }
            }
        }
    }

    if count > 0 {
        crate::surf_log!("[surf] submitted {} stylesheet(s) to worker", count);
        crate::ensure_net_poll_timer();
    }

    count as usize
}

pub(crate) fn queue_favicon(
    dom: &libwebview::dom::Dom,
    base_url: &crate::http::Url,
    tab_index: usize,
) -> bool {
    if base_url.host.is_empty() || (base_url.scheme != "http" && base_url.scheme != "https") {
        return false;
    }

    let mut best_href: Option<&str> = None;
    let mut best_score = 0u8;
    for (i, node) in dom.nodes.iter().enumerate() {
        if let libwebview::dom::NodeType::Element {
            tag: libwebview::dom::Tag::Link,
            ..
        } = &node.node_type
        {
            let rel = dom.attr(i, "rel").unwrap_or("");
            let score = favicon_rel_score(rel);
            if score == 0 || score < best_score {
                continue;
            }
            let Some(href) = dom.attr(i, "href") else {
                continue;
            };
            if href.is_empty() || href.starts_with("data:") {
                continue;
            }
            best_href = Some(href);
            best_score = score;
            if score >= 3 {
                break;
            }
        }
    }

    let icon_url = if let Some(href) = best_href {
        crate::http::resolve_url(base_url, href)
    } else {
        favicon_fallback_url(base_url)
    };
    submit_favicon_url(tab_index, icon_url)
}

pub(crate) fn queue_favicon_fallback(tab_index: usize) -> bool {
    let base_url = {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            return false;
        }
        let Some(url) = &st.tabs[tab_index].current_url else {
            return false;
        };
        url.clone()
    };
    if base_url.host.is_empty() || (base_url.scheme != "http" && base_url.scheme != "https") {
        return false;
    }
    submit_favicon_url(tab_index, favicon_fallback_url(&base_url))
}

fn favicon_fallback_url(base_url: &crate::http::Url) -> crate::http::Url {
    let mut url = base_url.clone();
    url.path = String::from("/favicon.ico");
    url
}

fn favicon_rel_score(rel: &str) -> u8 {
    let mut score = 0u8;
    for token in rel.split_ascii_whitespace() {
        if token.eq_ignore_ascii_case("icon") {
            score = score.max(3);
        } else if token.eq_ignore_ascii_case("apple-touch-icon")
            || token.eq_ignore_ascii_case("apple-touch-icon-precomposed")
        {
            score = score.max(2);
        } else if token.eq_ignore_ascii_case("shortcut") {
            score = score.max(1);
        }
    }
    score
}

fn submit_favicon_url(tab_index: usize, icon_url: crate::http::Url) -> bool {
    let generation = {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            return false;
        }
        st.tabs[tab_index].load_state.generation
    };
    let url_text = crate::ui::format_url(&icon_url);
    {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            return false;
        }
        if st.tabs[tab_index].requested_favicon_url == url_text {
            return false;
        }
        st.tabs[tab_index].requested_favicon_url = url_text.clone();
    }

    let mut src = String::from(FAVICON_SRC_PREFIX);
    src.push_str(&url_text);
    crate::net_worker::submit(crate::net_worker::FetchRequest::Image {
        tab_index,
        src,
        url: icon_url,
        target_width: Some(FAVICON_SIZE),
        target_height: Some(FAVICON_SIZE),
        priority: crate::net_worker::ImagePriority::Viewport,
        from_deferred: false,
        generation,
    });
    crate::ensure_net_poll_timer();
    true
}

// ═══════════════════════════════════════════════════════════
// @font-face discovery — submits web font fetches to network worker
// ═══════════════════════════════════════════════════════════

/// Queue font downloads for all @font-face rules found in inline <style> blocks.
pub(crate) fn queue_font_faces(
    webview: &libwebview::WebView,
    base_url: &crate::http::Url,
    tab_index: usize,
) {
    let generation = crate::net_worker::current_generation();
    let font_faces: Vec<(String, String, u32, bool, libwebview::css::FontDisplay)> = webview
        .all_font_faces()
        .iter()
        .map(|ff| {
            (
                ff.family.clone(),
                ff.src_url.clone(),
                ff.weight,
                ff.italic,
                ff.display,
            )
        })
        .collect();
    queue_font_face_batch(tab_index, generation, base_url, &font_faces);
}

pub(crate) fn queue_font_face_batch(
    tab_index: usize,
    generation: u32,
    base_url: &crate::http::Url,
    font_faces: &[(String, String, u32, bool, libwebview::css::FontDisplay)],
) {
    let st = crate::state();
    if tab_index >= st.tabs.len() {
        return;
    }

    let mut immediate = 0u32;
    let mut deferred = 0u32;
    let mut queued_faces: Vec<(String, u32, bool)> = Vec::new();

    for (family, src_url, weight, italic, display) in font_faces {
        if src_url.is_empty() {
            continue;
        }
        if st.tabs[tab_index]
            .webview
            .has_web_font_style(family, *weight, *italic)
        {
            continue;
        }
        if queued_faces
            .iter()
            .any(|(f, w, i)| f == family && *w == *weight && *i == *italic)
        {
            continue;
        }
        queued_faces.push((family.clone(), *weight, *italic));
        if src_url.starts_with("data:") {
            if let Some(font_data) = decode_font_data_uri(src_url) {
                if let Some(font_id) = load_valid_web_font_data(family, &font_data) {
                    st.tabs[tab_index]
                        .webview
                        .register_web_font_with_style(family, *weight, *italic, font_id);
                    immediate += 1;
                    crate::surf_log!(
                        "[surf] loaded inline data font '{}' -> id {} ({} bytes)",
                        family,
                        font_id,
                        font_data.len()
                    );
                }
            }
            continue;
        }

        let resolved = crate::http::resolve_url(base_url, src_url);
        let resolved_key = crate::ui::format_url(&resolved);
        if st.tabs[tab_index]
            .requested_font_urls
            .iter()
            .any(|url| url == &resolved_key)
        {
            continue;
        }
        st.tabs[tab_index].requested_font_urls.push(resolved_key);

        if should_defer_font_face(*display) {
            st.tabs[tab_index]
                .deferred_fonts
                .push(crate::tab::DeferredFontRequest {
                    family: family.clone(),
                    weight: *weight,
                    italic: *italic,
                    url: resolved,
                    display: *display,
                    generation,
                });
            deferred += 1;
        } else {
            crate::net_worker::submit(crate::net_worker::FetchRequest::Font {
                tab_index,
                family: family.clone(),
                weight: *weight,
                italic: *italic,
                url: resolved,
                display: *display,
                generation,
            });
            immediate += 1;
        }
    }

    if immediate > 0 || deferred > 0 {
        crate::surf_log!(
            "[surf] queued web fonts: immediate={} deferred={}",
            immediate,
            deferred
        );
        crate::ensure_net_poll_timer();
    }
}

pub(crate) fn load_valid_web_font_data(family: &str, data: &[u8]) -> Option<u32> {
    if web_font_is_cff_only(data) {
        crate::surf_log!(
            "[surf] skipped web font '{}' ({}): CFF outlines are disabled until rasterization is correct",
            family,
            web_font_format_hint(data)
        );
        return None;
    }

    let Some(font_id) = libfont_client::load_data(data) else {
        crate::surf_log!(
            "[surf] rejected web font '{}' ({}): unsupported or invalid data",
            family,
            web_font_format_hint(data)
        );
        return None;
    };
    if web_font_is_renderable(font_id) {
        return Some(font_id);
    }
    libfont_client::unload(font_id);
    crate::surf_log!(
        "[surf] rejected web font '{}' -> id {}: render validation failed",
        family,
        font_id
    );
    None
}

fn web_font_is_cff_only(data: &[u8]) -> bool {
    (data.len() >= 8
        && ((&data[..4] == b"wOF2" && &data[4..8] == b"OTTO")
            || (&data[..4] == b"wOFF" && &data[4..8] == b"OTTO")))
        || (data.len() >= 4 && &data[..4] == b"OTTO")
}

fn web_font_format_hint(data: &[u8]) -> &'static str {
    if data.len() >= 8 && &data[..4] == b"wOF2" {
        if &data[4..8] == b"OTTO" {
            "WOFF2/CFF"
        } else if &data[4..8] == b"\0\x01\0\0" || &data[4..8] == b"true" {
            "WOFF2/TrueType"
        } else {
            "WOFF2"
        }
    } else if data.len() >= 8 && &data[..4] == b"wOFF" {
        if &data[4..8] == b"OTTO" {
            "WOFF/CFF"
        } else {
            "WOFF"
        }
    } else if data.len() >= 4 && &data[..4] == b"OTTO" {
        "OpenType/CFF"
    } else if data.len() >= 4 && (&data[..4] == b"\0\x01\0\0" || &data[..4] == b"true") {
        "TrueType"
    } else {
        "unknown"
    }
}

fn web_font_is_renderable(font_id: u32) -> bool {
    if font_sample_is_renderable(font_id, "Ag", 8) {
        return true;
    }
    // Icon and unicode-range subsets often have no Latin outlines.
    libfont_client::probe_char(font_id).is_some_and(|ch| {
        font_sample_is_renderable(font_id, ch.encode_utf8(&mut [0; 4]), 1)
    })
}

fn font_sample_is_renderable(font_id: u32, sample: &str, min_width: u32) -> bool {
    let (w, h) = libfont_client::measure(font_id, 24, sample);
    if w < min_width || h < 8 || w > 200 || h > 100 {
        return false;
    }

    let mut pixels = vec![0u32; 96 * 48];
    libfont_client::draw_string_buf(
        pixels.as_mut_ptr(),
        96,
        48,
        4,
        4,
        0xFFFF_FFFF,
        font_id,
        24,
        sample,
    );
    pixels
        .iter()
        .any(|px| ((*px >> 24) & 0xFF) != 0 || (*px & 0x00FF_FFFF) != 0)
}

// ═══════════════════════════════════════════════════════════
// Base64 decode (for data: URI support)
// ═══════════════════════════════════════════════════════════

/// Decode a base64-encoded byte slice to raw bytes.
///
/// Skips whitespace characters (newlines, spaces, tabs) which are legal inside
/// base64 data URIs. Returns an empty Vec on invalid input.
fn base64_decode(input: &[u8]) -> Vec<u8> {
    static TABLE: [i8; 256] = {
        let mut t = [-1i8; 256];
        let mut i = 0usize;
        while i < 26 {
            t[b'A' as usize + i] = i as i8;
            i += 1;
        }
        let mut i = 0usize;
        while i < 26 {
            t[b'a' as usize + i] = (26 + i) as i8;
            i += 1;
        }
        let mut i = 0usize;
        while i < 10 {
            t[b'0' as usize + i] = (52 + i) as i8;
            i += 1;
        }
        t[b'+' as usize] = 62;
        t[b'/' as usize] = 63;
        t
    };
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u32;
    for &b in input {
        if b == b'=' {
            break;
        }
        if b == b' ' || b == b'\n' || b == b'\r' || b == b'\t' {
            continue;
        }
        let v = TABLE[b as usize];
        if v < 0 {
            continue;
        }
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    out
}

fn percent_decode_data_uri_payload(payload: &str) -> Vec<u8> {
    let bytes = payload.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = hex_val(bytes[i + 1]);
            let lo = hex_val(bytes[i + 2]);
            if hi >= 0 && lo >= 0 {
                out.push(((hi as u8) << 4) | lo as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn hex_val(b: u8) -> i8 {
    match b {
        b'0'..=b'9' => (b - b'0') as i8,
        b'a'..=b'f' => (10 + b - b'a') as i8,
        b'A'..=b'F' => (10 + b - b'A') as i8,
        _ => -1,
    }
}

fn decode_data_uri_bytes(src: &str, allow_mime: fn(&str) -> bool) -> Option<(Vec<u8>, String)> {
    let rest = src.strip_prefix("data:")?;
    let comma = rest.find(',')?;
    let meta = &rest[..comma];
    let payload = &rest[comma + 1..];

    let mime = meta.split(';').next().unwrap_or("").trim();
    if !allow_mime(mime) {
        return None;
    }

    let is_base64 = meta.contains(";base64");
    let bytes = if is_base64 {
        base64_decode(payload.as_bytes())
    } else {
        percent_decode_data_uri_payload(payload)
    };

    if bytes.is_empty() {
        return None;
    }
    Some((bytes, String::from(mime)))
}

/// Parse an image `data:` URI into raw bytes and whether it is SVG.
pub(crate) fn inline_image(src: &str) -> bool {
    starts_with_ignore_case(src, "data:") || starts_with_ignore_case(src, "blob:")
}

pub(crate) fn inline_bytes(tab: usize, src: &str) -> Option<(Vec<u8>, bool)> {
    if starts_with_ignore_case(src, "blob:") {
        return crate::state().tabs.get_mut(tab)?.webview.js_runtime().image_blob(src);
    }
    decode_data_uri(src)
}

pub(crate) fn decode_data_uri(src: &str) -> Option<(Vec<u8>, bool)> {
    let (bytes, mime) = decode_data_uri_bytes(src, |mime| {
        mime.starts_with("image/") || mime.eq_ignore_ascii_case("image/svg+xml")
    })?;
    let is_svg =
        mime.eq_ignore_ascii_case("image/svg+xml") || mime.eq_ignore_ascii_case("image/svg");
    Some((bytes, is_svg))
}

fn decode_font_data_uri(src: &str) -> Option<Vec<u8>> {
    decode_data_uri_bytes(src, |mime| {
        mime.starts_with("font/")
            || mime.starts_with("application/font")
            || mime.starts_with("application/x-font")
            || mime.eq_ignore_ascii_case("application/octet-stream")
    })
    .map(|(bytes, _)| bytes)
}

// ═══════════════════════════════════════════════════════════
// Image discovery — submits to network worker
// ═══════════════════════════════════════════════════════════

/// Scan the DOM for `<img src="…">` tags and submit them to the background
/// network worker for async fetching. `data:` URIs are decoded inline without
/// a network round-trip and added directly to the image cache.
/// Re-fetch images whose decoded pixels were evicted from libwebview's image
/// cache under memory pressure but were needed again during rasterization.
/// Without this, an evicted image stays blank until the next navigation.
pub(crate) fn requeue_evicted_images(tab_index: usize) {
    let (misses, base_url) = {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            return;
        }
        let tab = &mut st.tabs[tab_index];
        let misses = tab.webview.take_evicted_image_misses();
        if misses.is_empty() {
            return;
        }
        let Some(base_url) = tab.current_url.clone() else {
            return;
        };
        (misses, base_url)
    };
    let generation = crate::net_worker::current_generation();
    for src in misses {
        if src.starts_with("__iframe_") {
            continue;
        }
        if inline_image(&src) {
            // Inline data URIs need no network round-trip — decode directly.
            if let Some((bytes, is_svg)) = inline_bytes(tab_index, &src) {
                if is_svg {
                    decode_svg_no_relayout(&bytes, &src, tab_index);
                } else {
                    decode_raster_no_relayout(&bytes, &src, tab_index);
                }
            }
            continue;
        }
        let img_url = crate::http::resolve_url(&base_url, &src);
        let request_key = image_request_key_for_url(&img_url);
        {
            // Drop the dedup entry so mark_image_requested accepts the
            // re-request for this previously fetched image.
            let st = crate::state();
            if tab_index >= st.tabs.len() {
                return;
            }
            st.tabs[tab_index]
                .requested_image_urls
                .retain(|existing| existing != &request_key);
        }
        if !mark_image_requested(tab_index, &request_key, &src) {
            continue;
        }
        crate::surf_log!("[surf] re-fetching evicted image {}", request_key);
        crate::net_worker::submit(crate::net_worker::FetchRequest::Image {
            tab_index,
            src,
            url: img_url,
            target_width: None,
            target_height: None,
            priority: crate::net_worker::ImagePriority::Viewport,
            from_deferred: false,
            generation,
        });
    }
}

pub(crate) fn queue_images(
    dom: &libwebview::dom::Dom,
    base_url: &crate::http::Url,
    tab_index: usize,
    startup_critical_only: bool,
) {
    let generation = crate::net_worker::current_generation();
    let mut count = 0u32;
    let mut immediate_count = 0u32;
    // Before geometry is available, admit only a small speculative set.
    // Once layout exists, rank the complete batch at the current scroll
    // position rather than immediately spending all slots in DOM order.
    let mut prelayout_budget = 2;
    let mut deferred: Vec<(i32, crate::tab::DeferredImageRequest)> = Vec::new();

    for (i, node) in dom.nodes.iter().enumerate() {
        let is_image_like = matches!(
            &node.node_type,
            libwebview::dom::NodeType::Element {
                tag: libwebview::dom::Tag::Img,
                ..
            }
        ) || dom.has_tag_name(i, "a-img");
        if is_image_like {
            if let Some(src) = dom.image_url(i) {
                if src.is_empty() {
                    continue;
                }

                if inline_image(&src) {
                    // Decode inline — no network fetch needed.
                    if !mark_image_requested(tab_index, &src, &src) {
                        continue;
                    }
                    if let Some((bytes, is_svg)) = inline_bytes(tab_index, &src) {
                        if is_svg {
                            decode_svg_no_relayout(&bytes, &src, tab_index);
                        } else {
                            decode_raster_no_relayout(&bytes, &src, tab_index);
                        }
                    }
                    let view = &mut crate::state().tabs[tab_index].webview;
                    view.image_finished(&src);
                    continue;
                }

                let img_url = crate::http::resolve_url(base_url, &src);
                let request_key = image_request_key_for_url(&img_url);
                let loading = dom.attr(i, "loading").unwrap_or("");
                let fetchpriority = dom.attr(i, "fetchpriority").unwrap_or("");
                let lazy_requested = loading.eq_ignore_ascii_case("lazy");
                let high_priority = loading.eq_ignore_ascii_case("eager")
                    || fetchpriority.eq_ignore_ascii_case("high");
                if !mark_image_requested(tab_index, &request_key, &src) {
                    continue;
                }
                let webview = &crate::state().tabs[tab_index].webview;
                let (width, height) = image_decode_dimensions(dom, webview, i);
                let should_start_immediately = webview.layout_root_ref().is_none()
                    && crate::image_priority::early_candidate(loading, fetchpriority, &mut prelayout_budget);
                if should_start_immediately {
                    crate::net_worker::submit(crate::net_worker::FetchRequest::Image {
                        tab_index,
                        src,
                        url: img_url,
                        target_width: width.map(|v| v.max(1) as u32),
                        target_height: height.map(|v| v.max(1) as u32),
                        priority: crate::net_worker::ImagePriority::Viewport,
                        from_deferred: false,
                        generation,
                    });
                    immediate_count += 1;
                } else {
                    let priority = if high_priority || (!lazy_requested && i < 24) {
                        crate::net_worker::ImagePriority::Viewport
                    } else {
                        crate::net_worker::ImagePriority::Deferred
                    };
                    let rank = deferred_image_rank(i, width, height, lazy_requested, high_priority);
                    deferred.push((
                        rank,
                        crate::tab::DeferredImageRequest {
                            node_id: i,
                            dom_index: i,
                            src,
                            url: img_url,
                            priority,
                            width,
                            height,
                            lazy_requested,
                            high_priority,
                            generation,
                        },
                    ));
                }
                count += 1;
            }
        }
    }

    let mut bg_inline_decodes: Vec<String> = Vec::new();
    {
        let st = crate::state();
        if tab_index < st.tabs.len() {
            let webview = &st.tabs[tab_index].webview;
            for (i, bg_src, size) in css_images(webview, dom.nodes.len()) {
                if inline_image(bg_src) {
                    if webview.has_decoded_image(bg_src)
                        || st.tabs[tab_index]
                            .requested_image_urls
                            .iter()
                            .any(|existing| existing == bg_src)
                        || bg_inline_decodes.iter().any(|k| k == bg_src)
                    {
                        continue;
                    }
                    bg_inline_decodes.push(String::from(bg_src));
                    continue;
                }
                if deferred.iter().any(|(_, req)| req.src == bg_src) {
                    continue;
                }
                let img_url = crate::http::resolve_url(base_url, bg_src);
                let request_key = image_request_key_for_url(&img_url);
                let priority = crate::net_worker::ImagePriority::Viewport;
                let (width, height) = size.map_or((None, None), |(w, h)| (Some(w), Some(h)));
                if !mark_image_requested(tab_index, &request_key, bg_src) {
                    continue;
                }
                let rank = deferred_image_rank(i, width, height, false, true);
                deferred.push((
                    rank,
                    crate::tab::DeferredImageRequest {
                        node_id: i,
                        dom_index: i,
                        src: String::from(bg_src),
                        url: img_url,
                        priority,
                        width,
                        height,
                        lazy_requested: false,
                        high_priority: true,
                        generation,
                    },
                ));
                count += 1;
            }
        }
    }

    for key in bg_inline_decodes {
        if let Some((bytes, is_svg)) = inline_bytes(tab_index, &key) {
            if !mark_image_requested(tab_index, &key, &key) {
                continue;
            }
            if is_svg {
                decode_svg_no_relayout(&bytes, &key, tab_index);
            } else {
                decode_raster_no_relayout(&bytes, &key, tab_index);
            }
            crate::request_image_refresh(tab_index);
        }
    }

    deferred.sort_by(|a, b| b.0.cmp(&a.0));

    let st = crate::state();
    if tab_index < st.tabs.len() {
        st.tabs[tab_index].webview.notify_cached_images();
        st.tabs[tab_index]
            .deferred_images
            .extend(deferred.into_iter().map(|(_, req)| req));
    }

    if count > 0 {
        let deferred_count = count.saturating_sub(immediate_count);
        crate::surf_log!(
            "[surf] image queue summary: total={} immediate={} deferred={} startup_critical_only={} tab={}",
            count,
            immediate_count,
            deferred_count,
            startup_critical_only,
            tab_index
        );
        crate::ensure_net_poll_timer();
    }
}

/// A pseudo-element can use one small part of a larger image sheet. Request
/// its intrinsic pixels first so a background sharing the URL cannot shrink it.
fn css_images(
    view: &libwebview::WebView,
    node_count: usize,
) -> impl Iterator<Item = (usize, &str, Option<(i32, i32)>)> {
    let generated = view.generated_image_urls()
        .filter(|(_, src)| !src.is_empty())
        .map(|(id, src)| (id, src, None));
    let backgrounds = (0..node_count).filter_map(move |id| {
        let style = view.resolved_style_ref(id)?;
        match &style.background_image {
            libwebview::style::BackgroundImageVal::Url(src) if !src.is_empty() => {
                let clip = view.node_bounds(id).map(|(_, _, w, h)| (w, h));
                let size = style.background_size.decode_target(clip);
                Some((id, src.as_str(), size))
            }
            _ => None,
        }
    });
    generated.chain(backgrounds)
}

pub(crate) fn queue_background_images(
    base_url: &crate::http::Url,
    tab_index: usize,
) -> usize {
    let generation = crate::net_worker::current_generation();
    let mut candidates: Vec<crate::tab::DeferredImageRequest> = Vec::new();
    let mut inline_decodes: Vec<String> = Vec::new();

    {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            return 0;
        }
        let Some(dom) = st.tabs[tab_index].webview.dom() else {
            return 0;
        };
        let webview = &st.tabs[tab_index].webview;
        for (i, bg_src, size) in css_images(webview, dom.nodes.len()) {
            if inline_image(bg_src) {
                if webview.has_decoded_image(bg_src)
                    || st.tabs[tab_index]
                        .requested_image_urls
                        .iter()
                        .any(|existing| existing == bg_src)
                    || inline_decodes.iter().any(|k| k == bg_src)
                {
                    continue;
                }
                inline_decodes.push(String::from(bg_src));
                continue;
            }
            if webview.has_decoded_image(bg_src)
                || candidates.iter().any(|req| req.src == bg_src)
            {
                continue;
            }
            let img_url = crate::http::resolve_url(base_url, bg_src);
            let (width, height) = size.map_or((None, None), |(w, h)| (Some(w), Some(h)));
            candidates.push(crate::tab::DeferredImageRequest {
                node_id: i,
                dom_index: i,
                src: String::from(bg_src),
                url: img_url,
                priority: crate::net_worker::ImagePriority::Viewport,
                width,
                height,
                lazy_requested: false,
                high_priority: true,
                generation,
            });
        }
    }

    for key in inline_decodes {
        if let Some((bytes, is_svg)) = inline_bytes(tab_index, &key) {
            if !mark_image_requested(tab_index, &key, &key) {
                continue;
            }
            if is_svg {
                decode_svg_no_relayout(&bytes, &key, tab_index);
            } else {
                decode_raster_no_relayout(&bytes, &key, tab_index);
            }
            crate::request_image_refresh(tab_index);
        }
    }

    // After relayout these compete with <img> boxes for the same viewport
    // budget. A separate CSS burst would bypass the scroll reserve.
    candidates.retain(|req| {
        let request_key = image_request_key_for_url(&req.url);
        mark_image_requested(tab_index, &request_key, &req.src)
    });
    let count = candidates.len();
    if count > 0 {
        crate::state().tabs[tab_index].deferred_images.extend(candidates);
        crate::ensure_net_poll_timer();
    }
    count
}

enum IframeSnapshotSource {
    Url(crate::http::Url),
    SrcDoc(String),
}

struct IframeSnapshotCandidate {
    node_id: usize,
    src: String,
    request_key: String,
    source: IframeSnapshotSource,
    width: u32,
    height: u32,
}

pub(crate) fn queue_iframe_snapshots(base_url: &crate::http::Url, tab_index: usize) -> usize {
    let generation = crate::net_worker::current_generation();
    let mut candidates: Vec<IframeSnapshotCandidate> = Vec::new();

    {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            return 0;
        }
        let tab = &st.tabs[tab_index];
        let Some(dom) = tab.webview.dom() else {
            return 0;
        };
        for node_id in 0..dom.nodes.len() {
            if !matches!(dom.tag(node_id), Some(libwebview::dom::Tag::Iframe)) {
                continue;
            }

            // Detached nodes are still in the arena. Wait for insertion before
            // claiming the request key, otherwise completion can be discarded
            // before a script appends the iframe's parent.
            let mut ancestor = node_id;
            for _ in 0..dom.nodes.len() {
                let Some(parent) = dom.nodes.get(ancestor).and_then(|n| n.parent) else { break };
                ancestor = parent;
                if ancestor == 0 { break; }
            }
            if ancestor != 0 {
                continue;
            }

            let srcdoc = dom.attr(node_id, "srcdoc").unwrap_or("").trim();
            let src_attr = dom.attr(node_id, "src").unwrap_or("").trim();
            let (source, src_label, request_key_suffix) = if !srcdoc.is_empty() {
                (
                    IframeSnapshotSource::SrcDoc(String::from(srcdoc)),
                    String::from("about:srcdoc"),
                    alloc::format!("srcdoc:{:016x}", fnv1a64(srcdoc)),
                )
            } else {
                if src_attr.is_empty()
                    || starts_with_ignore_case(src_attr, "about:")
                    || starts_with_ignore_case(src_attr, "javascript:")
                {
                    continue;
                }
                let url = crate::http::resolve_url(base_url, src_attr);
                let formatted = crate::ui::format_url(&url);
                (
                    IframeSnapshotSource::Url(url),
                    String::from(src_attr),
                    formatted,
                )
            };
            let request_key = alloc::format!("{}:{}", node_id, request_key_suffix);
            if tab
                .requested_iframe_snapshots
                .iter()
                .any(|existing| existing == &request_key)
                || candidates
                    .iter()
                    .any(|candidate| candidate.request_key == request_key)
            {
                continue;
            }

            let (mut w, mut h) = tab
                .webview
                .node_bounds(node_id)
                .map(|(_, _, w, h)| (w, h))
                .unwrap_or((300, 150));
            let (style_w, style_h) = iframe_style_dimensions(dom.attr(node_id, "style"));
            if w <= 300 {
                if let Some(style_w) = style_w {
                    w = style_w;
                }
            }
            if h <= 150 {
                if let Some(style_h) = style_h {
                    h = style_h;
                }
            }
            if w <= 0 {
                w = dom
                    .attr(node_id, "width")
                    .and_then(parse_pxish_i32)
                    .unwrap_or(300);
            }
            if h <= 0 {
                h = dom
                    .attr(node_id, "height")
                    .and_then(parse_pxish_i32)
                    .unwrap_or(150);
            }

            candidates.push(IframeSnapshotCandidate {
                node_id,
                src: src_label,
                request_key,
                source,
                width: w.max(1).min(1920) as u32,
                height: h.max(1).min(1200) as u32,
            });
        }
    }

    if candidates.is_empty() {
        return 0;
    }

    {
        let st = crate::state();
        if tab_index >= st.tabs.len() {
            return 0;
        }
        for candidate in &candidates {
            st.tabs[tab_index]
                .requested_iframe_snapshots
                .push(candidate.request_key.clone());
        }
    }

    let mut submitted = 0usize;
    let mut rendered_inline = 0usize;
    for candidate in candidates {
        match candidate.source {
            IframeSnapshotSource::Url(url) => {
                crate::net_worker::submit(crate::net_worker::FetchRequest::IframeSnapshot {
                    tab_index,
                    node_id: candidate.node_id,
                    src: candidate.src,
                    url,
                    width: candidate.width,
                    height: candidate.height,
                    generation,
                });
                submitted += 1;
            }
            IframeSnapshotSource::SrcDoc(html) => {
                if add_iframe_snapshot_from_html(
                    tab_index,
                    candidate.node_id,
                    base_url,
                    html.as_bytes(),
                    "content-type: text/html; charset=utf-8",
                    Vec::new(),
                    Vec::new(),
                    candidate.width,
                    candidate.height,
                    generation,
                ) {
                    rendered_inline += 1;
                }
            }
        }
    }

    if submitted > 0 {
        crate::surf_log!(
            "[surf] queued {} iframe snapshot request(s) for tab {}",
            submitted,
            tab_index
        );
        crate::ensure_net_poll_timer();
    }
    if rendered_inline > 0 {
        crate::surf_log!(
            "[surf] rendered {} inline iframe snapshot(s) for tab {}",
            rendered_inline,
            tab_index
        );
        crate::request_image_refresh(tab_index);
    }
    submitted + rendered_inline
}

pub(crate) fn add_iframe_snapshot_from_html(
    tab_index: usize,
    node_id: usize,
    url: &crate::http::Url,
    body: &[u8],
    headers: &str,
    stylesheets: Vec<libwebview::css::Stylesheet>,
    scripts: Vec<String>,
    width: u32,
    height: u32,
    generation: u32,
) -> bool {
    {
        let st = crate::state();
        if tab_index >= st.tabs.len()
            || !st.tabs[tab_index].load_state.generation_matches(generation)
        {
            return false;
        }
    }
    let Some((pixels, w, h, _frame)) =
        render_iframe_snapshot_pixels(url, body, headers, stylesheets,
            crate::net_worker::FrameScripts {entries:scripts,modules:Vec::new()}, width, height)
    else {
        return false;
    };
    let image_key = libwebview::iframe_snapshot_key(node_id);
    let st = crate::state();
    if tab_index >= st.tabs.len() || !st.tabs[tab_index].load_state.generation_matches(generation) {
        return false;
    }
    st.tabs[tab_index]
        .webview
        .add_image(&image_key, pixels, w, h);
    true
}

pub(crate) fn add_iframe_snapshot_pixels(
    tab_index: usize,
    node_id: usize,
    pixels: Vec<u32>,
    width: u32,
    height: u32,
    generation: u32,
) -> bool {
    if pixels.is_empty() || width == 0 || height == 0 {
        return false;
    }
    let st = crate::state();
    if tab_index >= st.tabs.len() || !st.tabs[tab_index].load_state.generation_matches(generation) {
        return false;
    }
    let image_key = libwebview::iframe_snapshot_key(node_id);
    st.tabs[tab_index]
        .webview
        .add_image(&image_key, pixels, width, height);
    true
}

pub(crate) fn render_iframe_snapshot_pixels(
    url: &crate::http::Url,
    body: &[u8],
    headers: &str,
    stylesheets: Vec<libwebview::css::Stylesheet>,
    scripts: crate::net_worker::FrameScripts,
    width: u32,
    height: u32,
) -> Option<(Vec<u32>, u32, u32, alloc::boxed::Box<libwebview::WebView>)> {
    let width = width.max(1);
    let height = height.max(1);
    let pixel_count = (width as usize).checked_mul(height as usize)?;
    let html = decode_http_body(body, headers);
    if html.trim().is_empty() {
        return None;
    }

    // Headless: this runs on the network worker thread. A regular WebView
    // would create compositor controls (ScrollView/View/Canvas) from off the
    // UI thread, racing the UI thread's libanyui IPC — the iframe freeze.
    let mut frame = libwebview::WebView::new_child_frame(width, height);
    let document_url = crate::ui::format_url(url);
    frame.set_url(&document_url);
    frame.set_html_dom_only(&html);
    frame.enable_frame_messaging();
    frame.js_runtime().set_same_origin_get(&document_url, crate::http::script_get);
    frame.js_runtime().set_cacheable_same_origin_get(crate::http::cached_script_get);
    frame.js_runtime().set_script_transport(&document_url, crate::http::script_request);
    for stylesheet in stylesheets {
        frame.add_parsed_stylesheet(stylesheet);
    }
    for (aliases, source) in scripts.modules {
        for alias in aliases {
            frame.js_runtime().register_module_source(&alias, &source);
        }
    }
    let scripts = scripts.entries;
    if !scripts.is_empty() {
        let limits = libwebview::js::ScriptExecutionLimits::for_child_document(scripts.len());
        frame.execute_js_with_limits(&scripts, limits);
    }
    frame.relayout();
    frame.set_frame_image_renderers(frame_svg_markup, |data| {
        let image = decode_svg_to_image(data).ok()?;
        Some((image.pixels, image.width, image.height))
    }, Some(|source| {
        let (bytes, is_svg) = decode_data_uri(source)?;
        let image = if is_svg {
            decode_svg_to_image(&bytes).ok()?
        } else {
            decode_raster_to_image(&bytes, None, None).ok()?
        };
        Some((image.pixels, image.width, image.height))
    }));
    frame.refresh_frame_svgs();

    let mut pending = true;
    let mut passes = 0usize;
    while pending && passes < 8 {
        pending = frame.render_viewport_at(0);
        passes += 1;
    }
    let mut pixels = vec![0xFFFFFFFFu32; pixel_count];
    frame.snapshot_viewport_pixels(&mut pixels, width as usize, height as usize, 0);
    Some((pixels, width, height, alloc::boxed::Box::new(frame)))
}

pub(crate) fn submit_deferred_images(tab_index: usize, max_batch: usize) -> usize {
    submit_image_batch(tab_index, max_batch, false)
}

pub(crate) fn submit_viewport_deferred_images(tab_index: usize, max_batch: usize) -> usize {
    submit_image_batch(tab_index, max_batch, true)
}

fn submit_image_batch(tab_index: usize, max_batch: usize, visible_only: bool) -> usize {
    let Some(tab) = crate::state().tabs.get_mut(tab_index) else {
        return 0;
    };
    if max_batch == 0 || tab.deferred_images.is_empty() {
        return 0;
    }
    let webview = &tab.webview;
    let viewport = crate::image_priority::Viewport {
        y: webview.scroll_view().get_state() as i32,
        width: webview.viewport_width() as i32,
        height: webview.viewport_height() as i32,
    };
    let reserved = tab.deferred_images_inflight >= crate::MAX_DEFERRED_IMAGE_INFLIGHT;
    let requests = crate::image_priority::take_best(&mut tab.deferred_images, max_batch, |req| {
        let bounds = webview.node_bounds(req.node_id);
        if visible_only && !viewport.contains(bounds?, reserved) {
            return None;
        }
        let hint = deferred_image_rank(
            req.dom_index, req.width, req.height, req.lazy_requested, req.high_priority,
        );
        Some(viewport.rank(hint, bounds))
    });
    let count = requests.len();
    if count == 0 {
        return 0;
    }
    // Keep the first wave and scroll promotions on the visible workers.
    // A long strip of visible icons must not queue several more waves ahead
    // of newly visible photos while all background workers are idle.
    let mut foreground = if visible_only {
        crate::VISIBLE_IMAGE_RESERVE
    } else {
        crate::VISIBLE_IMAGE_RESERVE.saturating_sub(tab.deferred_images_inflight)
    };
    tab.deferred_images_inflight += count;
    for req in requests {
        let priority = match webview.node_bounds(req.node_id) {
            Some(bounds) if foreground > 0 && viewport.contains(bounds, true) => {
                foreground -= 1;
                crate::net_worker::ImagePriority::Viewport
            }
            Some(_) => crate::net_worker::ImagePriority::Deferred,
            None => req.priority,
        };
        crate::net_worker::submit(crate::net_worker::FetchRequest::Image {
            tab_index,
            src: req.src,
            url: req.url,
            target_width: req.width.map(|v| v.max(1) as u32),
            target_height: req.height.map(|v| v.max(1) as u32),
            priority,
            from_deferred: true,
            generation: req.generation,
        });
    }
    crate::surf_log!(
        "[surf] submitted {} deferred image(s) for tab {} (remaining={} inflight={} viewport={})",
        count,
        tab_index,
        tab.deferred_images.len(),
        tab.deferred_images_inflight,
        visible_only
    );
    crate::ensure_net_poll_timer();
    count
}

pub(crate) fn submit_deferred_fonts(tab_index: usize, max_batch: usize) -> usize {
    if max_batch == 0 {
        return 0;
    }
    let st = crate::state();
    if tab_index >= st.tabs.len() {
        return 0;
    }
    let tab = &mut st.tabs[tab_index];
    let count = core::cmp::min(max_batch, tab.deferred_fonts.len());
    if count == 0 {
        return 0;
    }
    let requests: Vec<crate::tab::DeferredFontRequest> =
        tab.deferred_fonts.drain(0..count).collect();
    tab.deferred_fonts_inflight += requests.len();
    for req in requests {
        crate::net_worker::submit(crate::net_worker::FetchRequest::Font {
            tab_index,
            family: req.family,
            weight: req.weight,
            italic: req.italic,
            url: req.url,
            display: req.display,
            generation: req.generation,
        });
    }
    crate::surf_log!(
        "[surf] submitted {} deferred font(s) for tab {} (remaining={} inflight={})",
        count,
        tab_index,
        tab.deferred_fonts.len(),
        tab.deferred_fonts_inflight
    );
    crate::ensure_net_poll_timer();
    count
}

// ═══════════════════════════════════════════════════════════
// Inline SVG discovery — rasterises <svg>…</svg> blocks
// ═══════════════════════════════════════════════════════════

/// Generate the synthetic image-cache key used for an inline `<svg>` node.
pub(crate) fn inline_svg_key(node_id: usize) -> String {
    let mut s = String::from("__svg_");
    // Append node_id as decimal without format! macro
    let mut n = node_id;
    if n == 0 {
        s.push('0');
    } else {
        let mut buf = [0u8; 20];
        let mut pos = 20;
        while n > 0 {
            pos -= 1;
            buf[pos] = b'0' + (n % 10) as u8;
            n /= 10;
        }
        for &b in &buf[pos..] {
            s.push(b as char);
        }
    }
    s.push_str("__");
    s
}

/// Scan the DOM for `<svg>` nodes, reconstruct their inner markup, rasterise
/// each one with `libsvg_client`, and store the result in the image cache under
/// the synthetic key `__svg_<node_id>__`.
///
/// Revisited after layout changes, script updates and sprite fetches.
pub(crate) fn queue_inline_svgs(
    webview: &libwebview::WebView,
    base_url: &crate::http::Url,
    tab_index: usize,
) -> bool {
    let Some(dom) = webview.dom() else {
        return false;
    };
    let mut count = 0u32;
    let mut total = 0u32;
    let mut skipped_no_markup = 0u32;
    let mut skipped_cached = 0u32;
    let mut sprite_urls = Vec::new();

    let mut batch = libwebview::inline_svg::RasterBatch::default();
    let mut reused = 0u32;
    let mut local = libwebview::inline_svg::LocalSvgRoots::new(dom);
    for (node_id, node) in dom.nodes.iter().enumerate() {
        if let libwebview::dom::NodeType::Element {
            tag: libwebview::dom::Tag::Svg,
            attrs,
            ..
        } = &node.node_type
        {
            total += 1;
            let inner = match inline_svg_inner_markup(dom, node_id) {
                Some(s) => s,
                None => {
                    skipped_no_markup += 1;
                    continue;
                }
            };

            let inner = local.prepare(node_id, inner);
            let raw = reconstruct_inline_svg(attrs, &inner);
            let color = webview.resolved_style_ref(node_id).map(|style| style.color);
            let target = raster_target(webview, node_id);
            let revision = if raw.contains("<use") {
                crate::state().tabs[tab_index].svg_sprites.revision()
            } else {
                0
            };
            let input = libwebview::inline_svg::PaintKey::prepared(
                webview, node_id, &raw, color, target, revision,
            );
            let previous = crate::state().tabs[tab_index].inline_svg_cache.get(&node_id);
            if input.is_some() && previous.is_some_and(|entry| entry.input == input) {
                skipped_cached += 1;
                continue;
            }
            let previous_hash = previous.map(|entry| entry.content_hash);
            let svg = libwebview::inline_svg::apply_svg_paints(webview, node_id, raw);
            collect_external_svg_use_urls(&svg, base_url, &mut sprite_urls);
            let key = inline_svg_key(node_id);
            let size_key = target.map_or(0, |(w,h)| (w as u64) << 32 | h as u64);
            let content_hash = fnv1a64(&svg) ^ size_key ^ revision.rotate_left(21) ^ color.unwrap_or(0) as u64;
            crate::state().tabs[tab_index].inline_svg_cache.insert(
                node_id, crate::tab::InlineSvgCacheEntry { input, content_hash },
            );
            if previous_hash == Some(content_hash) {
                skipped_cached += 1;
                continue;
            }
            let mut svg = svg;
            if revision != 0 {
                for (url, text) in crate::state().tabs[tab_index].svg_sprites.loaded() {
                    if let Some(expanded) = expand_svg_uses_from_sprite(&svg, base_url, url, text) {
                        svg = expanded;
                    }
                }
            }
            let svg = apply_svg_inherited_color(svg, color);
            let mut decoded = false;
            if let Some((pixels, w, h)) = batch.render(svg, target, |data, target| {
                decoded = true;
                decode_svg_at_size(data, &key, tab_index, target)
            }) {
                crate::state().tabs[tab_index].webview.add_image(&key, pixels, w, h);
                reused += u32::from(!decoded);
                count += 1;
            }
        }
    }

    let sprite_count = sprite_urls.len();
    queue_svg_sprite_fetches(tab_index, sprite_urls);

    if count > 0 || sprite_count > 0 || option_env!("SURF_TRACE_WORKERS").is_some() {
        crate::surf_log!(
            "[surf] inline SVG scan: total={} rasterised={} reused={} skipped_cached={} skipped_no_markup={} sprites_queued={} tab={}",
            total,
            count - reused,
            reused,
            skipped_cached,
            skipped_no_markup,
            sprite_count,
            tab_index
        );
    }
    count > 0
}

fn frame_svg_markup(dom: &libwebview::dom::Dom, id: usize, color: Option<u32>) -> Option<String> {
    let libwebview::dom::NodeType::Element { attrs, .. } = &dom.get(id).node_type else {
        return None;
    };
    let inner = inline_svg_inner_markup(dom, id)?;
    Some(apply_svg_inherited_color(reconstruct_inline_svg(attrs, &inner), color))
}

fn reconstruct_inline_svg(attrs: &[libwebview::dom::Attr], inner: &str) -> String {
    let mut svg = String::from("<svg");
    for attr in attrs {
        let n = attr.name.as_str();
        if matches!(
            n,
            "width"
                | "height"
                | "viewBox"
                | "viewbox"
                | "xmlns"
                | "version"
                | "fill"
                | "stroke"
                | "class"
                | "id"
                | "style"
                | "preserveAspectRatio"
        ) {
            svg.push(' ');
            svg.push_str(canonical_svg_attr_name(n));
            svg.push_str("=\"");
            svg.push_str(&escape_xml_attr(&attr.value));
            svg.push('"');
        }
    }
    if !attrs.iter().any(|a| a.name == "xmlns") {
        svg.push_str(" xmlns=\"http://www.w3.org/2000/svg\"");
    }
    svg.push('>');
    svg.push_str(inner);
    svg.push_str("</svg>");
    svg
}

fn inline_svg_inner_markup(dom: &libwebview::dom::Dom, node_id: usize) -> Option<String> {
    let node = dom.nodes.get(node_id)?;

    for &child_id in &node.children {
        if let libwebview::dom::NodeType::Text(ref text) = dom.nodes[child_id].node_type {
            if !text.trim().is_empty() {
                return Some(text.clone());
            }
        }
    }

    let mut out = String::new();
    for &child_id in &node.children {
        serialize_svg_dom_node(dom, child_id, &mut out, 0);
    }
    (!out.trim().is_empty()).then_some(out)
}

fn serialize_svg_dom_node(dom: &libwebview::dom::Dom, node_id: usize, out: &mut String, depth: usize) {
    if depth >= 128 { return; }
    let Some(node) = dom.nodes.get(node_id) else {
        return;
    };
    match &node.node_type {
        libwebview::dom::NodeType::Comment(_) => {}
        libwebview::dom::NodeType::Text(text) => escape_xml_text_into(text, out),
        libwebview::dom::NodeType::Element { tag, attrs } => {
            let name = dom
                .raw_tag_name(node_id)
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| tag.tag_name());
            out.push('<');
            out.push_str(name);
            for attr in attrs {
                if attr.name == "\0" {
                    continue;
                }
                out.push(' ');
                out.push_str(canonical_svg_attr_name(&attr.name));
                out.push_str("=\"");
                out.push_str(&escape_xml_attr(&attr.value));
                out.push('"');
            }
            out.push('>');
            for &child_id in &node.children {
                serialize_svg_dom_node(dom, child_id, out, depth + 1);
            }
            out.push_str("</");
            out.push_str(name);
            out.push('>');
        }
    }
}

fn escape_xml_text_into(value: &str, out: &mut String) {
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

fn collect_external_svg_use_urls(svg: &str, base_url: &crate::http::Url, out: &mut Vec<String>) {
    let mut cursor = 0usize;
    while let Some(rel_start) = svg[cursor..].find("<use") {
        let start = cursor + rel_start;
        let Some(tag_end_rel) = svg[start..].find('>') else {
            break;
        };
        let tag_end = start + tag_end_rel + 1;
        let use_tag = &svg[start..tag_end];
        if let Some(sprite_url) = svg_use_sprite_url(use_tag, base_url) {
            if !out.iter().any(|url| url == &sprite_url) {
                out.push(sprite_url);
            }
        }
        cursor = tag_end;
    }
}

fn queue_svg_sprite_fetches(tab_index: usize, sprite_urls: Vec<String>) {
    if sprite_urls.is_empty() {
        return;
    }
    let st = crate::state();
    if tab_index >= st.tabs.len() {
        return;
    }
    let generation = st.tabs[tab_index].load_state.generation;
    let mut queued = 0u32;
    for src in sprite_urls {
        if !st.tabs[tab_index].svg_sprites.request(&src) {
            continue;
        }
        let url = match crate::http::parse_url(&src) {
            Ok(url) => url,
            Err(_) => continue,
        };
        crate::net_worker::submit(crate::net_worker::FetchRequest::Image {
            tab_index,
            src: alloc::format!("{}{}", crate::svg_sprites::PREFIX, src),
            url,
            target_width: None,
            target_height: None,
            priority: crate::net_worker::ImagePriority::Viewport,
            from_deferred: false,
            generation,
        });
        queued += 1;
    }
    if queued > 0 {
        crate::surf_log!("[surf] queued {} external SVG sprite(s)", queued);
        crate::ensure_net_poll_timer();
    }
}

fn svg_use_sprite_url(use_tag: &str, base_url: &crate::http::Url) -> Option<String> {
    let href = extract_attr_value(use_tag, "href")
        .or_else(|| extract_attr_value(use_tag, "xlink:href"))?
        .trim();
    if href.is_empty() || href.starts_with('#') || href.starts_with("data:") {
        return None;
    }
    let hash = href.rfind('#')?;
    if hash == 0 || href[hash + 1..].is_empty() {
        return None;
    }
    let url = crate::http::resolve_url(base_url, &href[..hash]);
    // External use references are same-origin, unlike ordinary images.
    if url.scheme != base_url.scheme || !url.host.eq_ignore_ascii_case(&base_url.host)
        || url.port != base_url.port
    {
        return None;
    }
    Some(crate::ui::format_url(&url))
}

fn expand_svg_uses_from_sprite(
    svg: &str,
    base_url: &crate::http::Url,
    sprite_url: &str,
    sprite_text: &str,
) -> Option<String> {
    let mut out = String::with_capacity(svg.len());
    let mut cursor = 0usize;
    let mut changed = false;

    while let Some(rel_start) = svg[cursor..].find("<use") {
        let start = cursor + rel_start;
        out.push_str(&svg[cursor..start]);
        let Some(tag_end_rel) = svg[start..].find('>') else {
            out.push_str(&svg[start..]);
            return changed.then_some(out);
        };
        let tag_end = start + tag_end_rel + 1;
        let use_tag = &svg[start..tag_end];

        let replacement = extract_attr_value(use_tag, "href")
            .or_else(|| extract_attr_value(use_tag, "xlink:href"))
            .and_then(|href| expand_sprite_use(href, base_url, sprite_url, sprite_text));

        if let Some(replacement) = replacement {
            out.push_str(&replacement);
            changed = true;
        } else {
            out.push_str(use_tag);
        }

        cursor = tag_end;
        if !use_tag.trim_end().ends_with("/>") {
            if let Some(close_rel) = svg[cursor..].find("</use>") {
                cursor += close_rel + "</use>".len();
            }
        }
    }

    out.push_str(&svg[cursor..]);
    changed.then_some(out)
}

fn expand_sprite_use(
    href: &str,
    base_url: &crate::http::Url,
    sprite_url: &str,
    sprite_text: &str,
) -> Option<String> {
    let href = href.trim();
    if href.is_empty() || href.starts_with('#') || href.starts_with("data:") {
        return None;
    }
    let hash = href.rfind('#')?;
    let url = crate::http::resolve_url(base_url, &href[..hash]);
    if crate::ui::format_url(&url) != sprite_url {
        return None;
    }
    let symbol_id = &href[hash + 1..];
    if symbol_id.is_empty() {
        return None;
    }
    extract_svg_fragment_by_id(sprite_text, symbol_id)
}

fn extract_svg_fragment_by_id(sprite: &str, id: &str) -> Option<String> {
    let mut id_dq = String::from("id=\"");
    id_dq.push_str(id);
    id_dq.push('"');
    let mut id_sq = String::from("id='");
    id_sq.push_str(id);
    id_sq.push('\'');
    let mut id_bare = String::from("id=");
    id_bare.push_str(id);

    let id_pos = [id_dq.as_str(), id_sq.as_str(), id_bare.as_str()]
        .iter()
        .filter_map(|needle| sprite.find(needle))
        .min()?;
    let tag_start = sprite[..id_pos].rfind('<')?;
    if sprite[tag_start..].starts_with("</") {
        return None;
    }
    let tag_end = tag_start + sprite[tag_start..].find('>')?;
    let open_tag = &sprite[tag_start..=tag_end];
    let tag_name = svg_tag_name(open_tag)?;
    let view_box =
        extract_attr_value(open_tag, "viewBox").or_else(|| extract_attr_value(open_tag, "viewbox"));

    if open_tag.trim_end().ends_with("/>") {
        return Some(String::from(open_tag));
    }

    let mut close = String::from("</");
    close.push_str(tag_name);
    close.push('>');
    let inner_start = tag_end + 1;
    let inner_rel_end = sprite[inner_start..].find(&close)?;
    let inner = &sprite[inner_start..inner_start + inner_rel_end];

    if tag_name.eq_ignore_ascii_case("symbol") {
        let mut nested = String::from("<svg");
        if let Some(vb) = view_box {
            nested.push_str(" viewBox=\"");
            nested.push_str(&escape_xml_attr(vb));
            nested.push('"');
        }
        nested.push_str(" width=\"100%\" height=\"100%\" preserveAspectRatio=\"xMidYMid meet\">");
        nested.push_str(inner);
        nested.push_str("</svg>");
        Some(nested)
    } else {
        let mut group = String::from("<g>");
        group.push_str(inner);
        group.push_str("</g>");
        Some(group)
    }
}

fn svg_tag_name(open_tag: &str) -> Option<&str> {
    let body = open_tag.strip_prefix('<')?.trim_start();
    let end = body
        .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
        .unwrap_or(body.len());
    (end > 0).then_some(&body[..end])
}

fn canonical_svg_attr_name(name: &str) -> &str {
    match name {
        "attributename" => "attributeName",
        "attributetype" => "attributeType",
        "basefrequency" => "baseFrequency",
        "calcmode" => "calcMode",
        "clippathunits" => "clipPathUnits",
        "diffuseconstant" => "diffuseConstant",
        "edgemode" => "edgeMode",
        "filterunits" => "filterUnits",
        "gradienttransform" => "gradientTransform",
        "gradientunits" => "gradientUnits",
        "kernelmatrix" => "kernelMatrix",
        "kernelunitlength" => "kernelUnitLength",
        "keypoints" => "keyPoints",
        "keysplines" => "keySplines",
        "keytimes" => "keyTimes",
        "lengthadjust" => "lengthAdjust",
        "limitingconeangle" => "limitingConeAngle",
        "markerheight" => "markerHeight",
        "markerunits" => "markerUnits",
        "markerwidth" => "markerWidth",
        "maskcontentunits" => "maskContentUnits",
        "maskunits" => "maskUnits",
        "numoctaves" => "numOctaves",
        "pathlength" => "pathLength",
        "patterncontentunits" => "patternContentUnits",
        "patterntransform" => "patternTransform",
        "patternunits" => "patternUnits",
        "pointsatx" => "pointsAtX",
        "pointsaty" => "pointsAtY",
        "pointsatz" => "pointsAtZ",
        "preservealpha" => "preserveAlpha",
        "preserveaspectratio" => "preserveAspectRatio",
        "primitiveunits" => "primitiveUnits",
        "refx" => "refX",
        "refy" => "refY",
        "repeatcount" => "repeatCount",
        "repeatdur" => "repeatDur",
        "requiredextensions" => "requiredExtensions",
        "requiredfeatures" => "requiredFeatures",
        "specularconstant" => "specularConstant",
        "specularexponent" => "specularExponent",
        "spreadmethod" => "spreadMethod",
        "startoffset" => "startOffset",
        "stddeviation" => "stdDeviation",
        "surfacescale" => "surfaceScale",
        "systemlanguage" => "systemLanguage",
        "tablevalues" => "tableValues",
        "targetx" => "targetX",
        "targety" => "targetY",
        "textlength" => "textLength",
        "viewbox" => "viewBox",
        "viewtarget" => "viewTarget",
        "xchannelselector" => "xChannelSelector",
        "ychannelselector" => "yChannelSelector",
        _ => name,
    }
}

fn escape_xml_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("&quot;"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

// ═══════════════════════════════════════════════════════════
// Image decode helpers (called from main.rs result handlers)
// ═══════════════════════════════════════════════════════════

/// Returns `true` when the fetched resource is an SVG document, detected
/// either by the URL extension or the `Content-Type` response header.
pub(crate) fn is_svg(src: &str, headers: &str) -> bool {
    // URL extension check (fast path, strips query string first).
    let path = src.split('?').next().unwrap_or(src);
    let path_lower = path.to_ascii_lowercase();
    if path_lower.ends_with(".svg") {
        return true;
    }
    // Content-Type header (authoritative for mismatched extensions).
    if let Some(ct) = crate::http::find_header_value(headers, "content-type") {
        let ct_lower = ct.to_ascii_lowercase();
        if ct_lower.starts_with("image/svg") {
            return true;
        }
    }
    false
}

/// Decode a raster image (PNG, JPEG, BMP, GIF) and add the result to the
/// image cache of `tab_idx`, then relayout.
pub(crate) fn decode_raster(data: &[u8], src: &str, tab_idx: usize) {
    decode_raster_no_relayout(data, src, tab_idx);
    crate::request_image_refresh(tab_idx);
}

/// Decode a raster image without triggering a relayout.
///
/// Used by the batch result processor which does a single relayout at the end.
pub(crate) fn decode_raster_no_relayout(data: &[u8], src: &str, tab_idx: usize) {
    let info = match libimage_client::probe(data) {
        Some(i) => i,
        None => {
            crate::surf_log!(
                "[surf] image probe failed: src={} bytes={} tab={}",
                src,
                data.len(),
                tab_idx
            );
            return;
        }
    };
    let w = info.width;
    let h = info.height;
    if w == 0 || h == 0 || w > 16384 || h > 16384 || (w as u64 * h as u64) > 67_108_864 {
        crate::surf_log!(
            "[surf] image rejected by dimensions: src={} format={} {}x{} tab={}",
            src,
            libimage_client::format_name(info.format),
            w,
            h,
            tab_idx
        );
        return;
    }
    let mut pixels = vec![0u32; (w * h) as usize];
    let mut scratch = vec![0u8; info.scratch_needed as usize];
    match libimage_client::decode(data, &mut pixels, &mut scratch) {
        Ok(()) => {
            let suspicious_black = decoded_image_looks_suspiciously_black(&pixels);
            if let Some(black_ratio_ppm) = suspicious_black {
                crate::surf_log!(
                    "[surf] WARN suspicious image decode: src={} format={} {}x{} black_ratio_ppm={} tab={}",
                    src,
                    libimage_client::format_name(info.format),
                    w,
                    h,
                    black_ratio_ppm,
                    tab_idx
                );
            }
            let st = crate::state();
            if tab_idx < st.tabs.len() {
                st.tabs[tab_idx].webview.add_image(src, pixels, w, h);
            }
        }
        Err(err) => {
            crate::surf_log!(
                "[surf] image decode failed: src={} format={} {}x{} scratch={} err={:?} tab={}",
                src,
                libimage_client::format_name(info.format),
                w,
                h,
                info.scratch_needed,
                err,
                tab_idx
            );
        }
    }
}

/// Rasterise an SVG document and add the result to the image cache of
/// `tab_idx`, then relayout.
pub(crate) fn decode_svg(data: &[u8], src: &str, tab_idx: usize) {
    decode_svg_no_relayout(data, src, tab_idx);
    crate::request_image_refresh(tab_idx);
}

/// Rasterise an SVG document without triggering a relayout.
///
/// Used by the batch result processor which does a single relayout at the end.
pub(crate) fn decode_svg_no_relayout(data: &[u8], src: &str, tab_idx: usize) {
    if let Some((pixels, w, h)) = decode_svg_at_size(data, src, tab_idx, None) {
        if let Some(tab) = crate::state().tabs.get_mut(tab_idx) {
            // A viewBox sets an aspect ratio. Its coordinate system need
            // not be the same size as the CSS box the SVG is painted in.
            let ratio_only = core::str::from_utf8(data).ok()
                .and_then(|s| s.split_once("<svg")?.1.split_once('>'))
                .is_some_and(|(tag, _)| {
                    extract_attr_value(tag, "viewBox").and_then(parse_viewbox_size).is_some()
                        && extract_attr_value(tag, "width").is_none()
                        && extract_attr_value(tag, "height").is_none()
                        && extract_attr_value(tag, "preserveAspectRatio") != Some("none")
                });
            if ratio_only {
                tab.webview.add_ratio_only_svg(src, pixels, w, h);
            } else {
                tab.webview.add_image(src, pixels, w, h);
            }
        }
    }
}

fn decode_svg_at_size(data: &[u8], src: &str, tab_idx: usize, target: Option<(u32, u32)>) -> Option<(Vec<u32>, u32, u32)> {
    let intrinsic = target.or_else(|| svg_intrinsic_raster_size(data));
    let probed = if intrinsic.is_none() {
        libsvg_client::probe(data)
    } else {
        None
    };
    let (rw, rh) = intrinsic.unwrap_or_else(|| match probed {
        Some((w, h)) => {
            let w = (w as u32).max(1);
            let h = (h as u32).max(1);
            cap_svg_raster_size(w, h)
        }
        None => (256, 256),
    });
    let (rw, rh) = cap_svg_raster_size(rw, rh);

    let Some(pixel_count) = (rw as usize).checked_mul(rh as usize) else {
        crate::surf_log!(
            "[surf] svg pixel-count overflow: src={} {}x{} tab={}",
            src,
            rw,
            rh,
            tab_idx
        );
        return None;
    };
    let background = parse_svg_root_background(data).unwrap_or(0x00000000);
    let supersample = svg_supersample_factor(rw, rh);
    let (ok, pixels) = if supersample > 1 {
        let hi_w = rw.saturating_mul(supersample);
        let hi_h = rh.saturating_mul(supersample);
        let Some(hi_count) = (hi_w as usize).checked_mul(hi_h as usize) else {
            crate::surf_log!(
                "[surf] svg supersample overflow: src={} {}x{} factor={} tab={}",
                src,
                rw,
                rh,
                supersample,
                tab_idx
            );
            return None;
        };
        let mut hi_pixels = vec![0u32; hi_count];
        let ok = libsvg_client::render_to_size(data, &mut hi_pixels, hi_w, hi_h, background);
        let mut lo_pixels = vec![0u32; pixel_count];
        if ok {
            let scaled = libimage_client::scale_image(
                &hi_pixels,
                hi_w,
                hi_h,
                &mut lo_pixels,
                rw,
                rh,
                libimage_client::MODE_SCALE,
            );
            (scaled, lo_pixels)
        } else {
            (false, lo_pixels)
        }
    } else {
        let mut pixels = vec![0u32; pixel_count];
        let ok = libsvg_client::render_to_size(data, &mut pixels, rw, rh, background);
        (ok, pixels)
    };
    crate::surf_log!(
        "[surf] svg decode: src={} bytes={} {}x{} aa={} intrinsic={} probed={} ok={} tab={}",
        src,
        data.len(),
        rw,
        rh,
        supersample,
        intrinsic.is_some(),
        probed.is_some(),
        ok,
        tab_idx
    );
    ok.then_some((pixels, rw, rh))
}

fn svg_supersample_factor(w: u32, h: u32) -> u32 {
    let max_dim = w.max(h);
    if max_dim <= 256 {
        3
    } else if max_dim <= 768 {
        2
    } else {
        1
    }
}

fn cap_svg_raster_size(w: u32, h: u32) -> (u32, u32) {
    const MAX_SVG_DIM: u32 = 1024;
    if w == 0 || h == 0 {
        return (1, 1);
    }
    if w <= MAX_SVG_DIM && h <= MAX_SVG_DIM {
        return (w, h);
    }
    let max_dim = w.max(h) as u64;
    (
        ((w as u64 * MAX_SVG_DIM as u64) / max_dim).max(1) as u32,
        ((h as u64 * MAX_SVG_DIM as u64) / max_dim).max(1) as u32,
    )
}

fn parse_svg_root_background(data: &[u8]) -> Option<u32> {
    let text = core::str::from_utf8(data).ok()?;
    let svg_start = text.find("<svg")?;
    let after = &text[svg_start..];
    let tag_end = after.find('>')?;
    let svg_tag = &after[..tag_end];
    let style_attr = extract_attr_value(svg_tag, "style")?;
    parse_background_style(style_attr)
}

fn svg_intrinsic_raster_size(data: &[u8]) -> Option<(u32, u32)> {
    let text = core::str::from_utf8(data).ok()?;
    let svg_start = text.find("<svg")?;
    let after = &text[svg_start..];
    let tag_end = after.find('>')?;
    let svg_tag = &after[..tag_end];

    let width = extract_attr_value(svg_tag, "width").and_then(parse_svg_length_px);
    let height = extract_attr_value(svg_tag, "height").and_then(parse_svg_length_px);
    let viewbox = extract_attr_value(svg_tag, "viewBox")
        .or_else(|| extract_attr_value(svg_tag, "viewbox"))
        .and_then(parse_viewbox_size);
    let ratio = viewbox.map(|(w, h)| w as f32 / h as f32);

    let (w, h) = match (width, height, viewbox, ratio) {
        (Some(w), Some(h), _, _) => (w, h),
        (Some(w), None, _, Some(r)) if r > 0.0 => (w, (((w as f32) / r) + 0.5) as u32),
        (None, Some(h), _, Some(r)) if r > 0.0 => ((((h as f32) * r) + 0.5) as u32, h),
        (Some(w), None, _, None) => (w, 150),
        (None, Some(h), _, None) => (300, h),
        (None, None, Some((vw, vh)), _) => (vw, vh),
        _ => return None,
    };

    Some((w.clamp(1, 4096), h.clamp(1, 4096)))
}

fn parse_svg_length_px(value: &str) -> Option<u32> {
    let value = value.trim();
    if value.is_empty() || value.ends_with('%') {
        return None;
    }
    let value = value.strip_suffix("px").unwrap_or(value).trim();
    let int_part = value.split('.').next()?.trim();
    let parsed = int_part.parse::<u32>().ok()?;
    (parsed > 0).then_some(parsed)
}

fn parse_viewbox_size(value: &str) -> Option<(u32, u32)> {
    let mut nums = [0f32; 4];
    let mut count = 0usize;
    for part in value
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
    {
        if count >= 4 {
            break;
        }
        nums[count] = part.parse::<f32>().ok()?;
        count += 1;
    }
    if count == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
        Some(((nums[2] + 0.5) as u32, (nums[3] + 0.5) as u32))
    } else {
        None
    }
}

fn extract_attr_value<'a>(tag_text: &'a str, name: &str) -> Option<&'a str> {
    let mut needle = String::with_capacity(name.len() + 1);
    needle.push_str(name);
    needle.push('=');
    let start = tag_text.find(&needle)? + needle.len();
    let rest = &tag_text[start..];
    let quote = rest.as_bytes().first().copied()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let rest = &rest[1..];
    let end = rest.find(quote as char)?;
    Some(&rest[..end])
}

fn parse_background_style(style_attr: &str) -> Option<u32> {
    for decl in style_attr.split(';') {
        let mut parts = decl.splitn(2, ':');
        let name = parts.next()?.trim().to_ascii_lowercase();
        let value = parts.next()?.trim();
        if name == "background" || name == "background-color" {
            if let Some(color) = libwebview::css::try_parse_color_pub(value) {
                return Some(color);
            }
            if let Some(color) = libwebview::css::named_color_pub(&value.to_ascii_lowercase()) {
                return Some(color);
            }
        }
    }
    None
}

fn decoded_image_looks_suspiciously_black(pixels: &[u32]) -> Option<u32> {
    if pixels.len() < 4096 {
        return None;
    }
    let mut opaque_black = 0u32;
    let mut opaque_non_black = 0u32;
    for &px in pixels {
        let alpha = (px >> 24) & 0xFF;
        if alpha < 240 {
            continue;
        }
        if px & 0x00FF_FFFF == 0 {
            opaque_black = opaque_black.saturating_add(1);
        } else {
            opaque_non_black = opaque_non_black.saturating_add(1);
        }
    }
    let opaque_total = opaque_black.saturating_add(opaque_non_black);
    if opaque_total < 2048 {
        return None;
    }
    let black_ratio_ppm = opaque_black.saturating_mul(1_000_000) / opaque_total.max(1);
    if black_ratio_ppm >= 985_000 {
        Some(black_ratio_ppm)
    } else {
        None
    }
}

pub(crate) struct DecodedRasterImage {
    pub pixels: Vec<u32>,
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub suspicious_black_ppm: Option<u32>,
}

const MAX_DECODE_DIM: u32 = 2048;

fn compute_decode_size(
    orig_w: u32,
    orig_h: u32,
    target_w: Option<u32>,
    target_h: Option<u32>,
) -> (u32, u32) {
    let (mut tw, mut th) = match (target_w, target_h) {
        (Some(w), Some(h)) if w > 0 && h > 0 && orig_w > 0 && orig_h > 0 => {
            let by_width = (w, (orig_h as u64 * w as u64 / orig_w as u64).max(1) as u32);
            let by_height = ((orig_w as u64 * h as u64 / orig_h as u64).max(1) as u32, h);
            if by_width.1 <= h {
                by_width
            } else {
                by_height
            }
        }
        (Some(w), None) if w > 0 && orig_w > 0 => {
            (w, (orig_h as u64 * w as u64 / orig_w as u64).max(1) as u32)
        }
        (None, Some(h)) if h > 0 && orig_h > 0 => {
            ((orig_w as u64 * h as u64 / orig_h as u64).max(1) as u32, h)
        }
        _ => {
            if orig_w > MAX_DECODE_DIM || orig_h > MAX_DECODE_DIM {
                let max_dim = orig_w.max(orig_h) as u64;
                return (
                    ((orig_w as u64 * MAX_DECODE_DIM as u64) / max_dim).max(1) as u32,
                    ((orig_h as u64 * MAX_DECODE_DIM as u64) / max_dim).max(1) as u32,
                );
            }
            return (orig_w, orig_h);
        }
    };
    let max_target = tw.max(th);
    if max_target > MAX_DECODE_DIM {
        tw = ((tw as u64 * MAX_DECODE_DIM as u64) / max_target as u64).max(1) as u32;
        th = ((th as u64 * MAX_DECODE_DIM as u64) / max_target as u64).max(1) as u32;
    }

    if orig_w <= tw.saturating_mul(2) && orig_h <= th.saturating_mul(2) {
        return (orig_w, orig_h);
    }

    (tw.max(1), th.max(1))
}

pub(crate) fn decode_raster_to_image(
    data: &[u8],
    target_w: Option<u32>,
    target_h: Option<u32>,
) -> Result<DecodedRasterImage, libimage_client::ImageError> {
    let preferred_icon_size = target_w.or(target_h).unwrap_or(FAVICON_SIZE).max(1);
    let is_ico = data.len() >= 4 && data[0] == 0 && data[1] == 0 && data[2] == 1 && data[3] == 0;
    let info = if is_ico {
        libimage_client::probe_ico_size(data, preferred_icon_size)
            .or_else(|| libimage_client::probe(data))
    } else {
        libimage_client::probe(data)
            .or_else(|| libimage_client::probe_ico_size(data, preferred_icon_size))
    }
    .ok_or(libimage_client::ImageError::InvalidData)?;
    let w = info.width;
    let h = info.height;
    if w == 0 || h == 0 || w > 16384 || h > 16384 || (w as u64 * h as u64) > 67_108_864 {
        return Err(libimage_client::ImageError::InvalidData);
    }
    let mut pixels = vec![0u32; (w * h) as usize];
    let mut scratch = vec![0u8; info.scratch_needed as usize];
    if info.format == libimage_client::FMT_ICO {
        libimage_client::decode_ico_size(data, preferred_icon_size, &mut pixels, &mut scratch)?;
    } else {
        libimage_client::decode(data, &mut pixels, &mut scratch)?;
    }
    let (final_w, final_h) = compute_decode_size(w, h, target_w, target_h);
    let pixels = if final_w != w || final_h != h {
        let mut scaled = vec![0u32; (final_w * final_h) as usize];
        if !libimage_client::scale_image(
            &pixels,
            w,
            h,
            &mut scaled,
            final_w,
            final_h,
            libimage_client::MODE_SCALE,
        ) {
            return Err(libimage_client::ImageError::InvalidData);
        }
        scaled
    } else {
        pixels
    };
    let suspicious_black_ppm = decoded_image_looks_suspiciously_black(&pixels);
    Ok(DecodedRasterImage {
        pixels,
        width: final_w,
        height: final_h,
        format: info.format,
        suspicious_black_ppm,
    })
}

pub(crate) fn decode_svg_to_image(data: &[u8]) -> Result<DecodedRasterImage, ()> {
    let intrinsic = svg_intrinsic_raster_size(data);
    let probed = if intrinsic.is_none() {
        libsvg_client::probe(data)
    } else {
        None
    };
    let (rw, rh) = intrinsic.unwrap_or_else(|| match probed {
        Some((w, h)) => {
            let w = (w as u32).max(1);
            let h = (h as u32).max(1);
            cap_svg_raster_size(w, h)
        }
        None => (256, 256),
    });
    let (rw, rh) = cap_svg_raster_size(rw, rh);

    let pixel_count = (rw as usize).checked_mul(rh as usize).ok_or(())?;
    let background = parse_svg_root_background(data).unwrap_or(0x00000000);
    let supersample = svg_supersample_factor(rw, rh);
    let (ok, pixels) = if supersample > 1 {
        let hi_w = rw.saturating_mul(supersample);
        let hi_h = rh.saturating_mul(supersample);
        let hi_count = (hi_w as usize).checked_mul(hi_h as usize).ok_or(())?;
        let mut hi_pixels = vec![0u32; hi_count];
        let ok = libsvg_client::render_to_size(data, &mut hi_pixels, hi_w, hi_h, background);
        let mut lo_pixels = vec![0u32; pixel_count];
        if ok {
            let scaled = libimage_client::scale_image(
                &hi_pixels,
                hi_w,
                hi_h,
                &mut lo_pixels,
                rw,
                rh,
                libimage_client::MODE_SCALE,
            );
            (scaled, lo_pixels)
        } else {
            (false, lo_pixels)
        }
    } else {
        let mut pixels = vec![0u32; pixel_count];
        let ok = libsvg_client::render_to_size(data, &mut pixels, rw, rh, background);
        (ok, pixels)
    };
    if !ok {
        return Err(());
    }
    let suspicious_black_ppm = decoded_image_looks_suspiciously_black(&pixels);
    Ok(DecodedRasterImage {
        pixels,
        width: rw,
        height: rh,
        format: libimage_client::FMT_UNKNOWN,
        suspicious_black_ppm,
    })
}
