// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Style sheets and web fonts have arrived.

use super::*;

pub(crate) fn font_display_name(display: libwebview::css::FontDisplay) -> &'static str {
    match display {
        libwebview::css::FontDisplay::Auto => "auto",
        libwebview::css::FontDisplay::Block => "block",
        libwebview::css::FontDisplay::Swap => "swap",
        libwebview::css::FontDisplay::Fallback => "fallback",
        libwebview::css::FontDisplay::Optional => "optional",
    }
}

/// Handle a completed CSS stylesheet fetch: apply the stylesheet.
pub(crate) fn handle_css_done(
    tab_index: usize,
    href: String,
    body: Vec<u8>,
    headers: String,
    parsed: Option<net_worker::DecodedCss>,
    generation: u32,
    source_order: Vec<usize>,
    link_serial: usize,
) {
    let st = state();
    if tab_index >= st.tabs.len() {
        return;
    }
    if !st.tabs[tab_index].load_state.generation_matches(generation) {
        return;
    }

    crate::surf_log!(
        "[surf] css done: tab={} href={} bytes={} gen={} pending_css_before={}",
        tab_index,
        href,
        body.len(),
        generation,
        st.tabs[tab_index].load_state.pending_stylesheet_count
    );

    st.tabs[tab_index].load_state.on_stylesheet_finished();
    // The next layout asks for the pictures of this style sheet. Another one
    // that is still on its way does not hold them up.
    st.tabs[tab_index].css_background_scan_pending = true;
    log_tab_load_state(tab_index, "after_css_finished");

    // Empty CSS is valid. Only successful worker responses have a parsed
    // sheet, including cache hits. Count imports before completing the link.
    let base_url = crate::http::parse_url(&href).ok();
    let parsed = parsed.filter(|_| {
        let strict = http::find_header_value(&headers, "x-content-type-options")
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("nosniff"));
        !strict || http::find_header_value(&headers, "content-type")
            .and_then(|value| value.split(';').next())
            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/css"))
    });
    let imports = parsed.as_ref().filter(|_| base_url.is_some())
        .map_or(0, |p| p.sheet.imports.len());
    let current = st.tabs[tab_index].stylesheet_links.finish(link_serial, parsed.is_some(), imports);
    if !current || parsed.is_none() {
        if st.tabs[tab_index].load_state.pending_stylesheet_count == 0 {
            st.tabs[tab_index].css_background_scan_pending = true;
            request_render(tab_index, RenderWork::Layout, RenderSchedule::Debounced);
        }
        if st.tabs[tab_index].ready_for_script_execution() {
            flush_pending_render_before_scripts(tab_index);
            execute_pending_scripts(tab_index);
        }
        return;
    }

    let css_text = resources::decode_http_body(&body, &headers);
    crate::surf_log!(
        "[surf] css fingerprint: href={} chars={} fnv1a={:016x} prefix={:?}",
        href,
        css_text.len(),
        debug_text_fingerprint(&css_text),
        debug_text_prefix(&css_text, 120)
    );

    let Some(net_worker::DecodedCss { mut sheet, text }) = parsed else { return };
    if let [link, usize::MAX] = source_order[..] {
        let left = http::find_header_value(&headers, net_worker::LEFT_ORIGIN).is_some();
        let allowed = http::find_header_value(&headers, "access-control-allow-origin");
        if !left && st.tabs[tab_index].webview.sheet_is_readable(link, &href, allowed) {
            sheet.text = Some(text.into());
        }
    }
    sheet.source_order = source_order.clone();
    st.tabs[tab_index].webview.add_parsed_stylesheet(sheet);
    crate::surf_log!("[surf] applied CSS: {}", href);

    // Process @import URLs from the newly added stylesheet.
    if let Some(base_url) = base_url {
        let imports: Vec<String> = st.tabs[tab_index]
            .webview
            .last_stylesheet_imports()
            .to_vec();
        let had_imports = !imports.is_empty();
        if had_imports {
            crate::surf_log!(
                "[surf] css imports discovered: tab={} href={} count={}",
                tab_index,
                href,
                imports.len()
            );
        }
        st.tabs[tab_index]
            .load_state
            .on_stylesheets_added(imports.len());
        for (index, import_url) in imports.into_iter().enumerate() {
            let mut path = source_order.clone();
            path.pop();
            path.extend_from_slice(&[index, usize::MAX]);
            let resolved = crate::http::resolve_url(&base_url, &import_url);
            crate::net_worker::submit(crate::net_worker::FetchRequest::Css {
                link_serial,
                source_order: path,
                tab_index,
                href: crate::ui::format_url(&resolved),
                url: resolved,
                generation,
            });
        }
        if had_imports {
            ensure_net_poll_timer();
            log_tab_load_state(tab_index, "after_css_imports_added");
        }
    }

    if st.tabs[tab_index].load_state.pending_stylesheet_count == 0 {
        st.tabs[tab_index].css_background_scan_pending = true;
        let schedule = {
            let active = tab_index == st.active_tab;
            if active {
                RenderSchedule::Immediate
            } else {
                RenderSchedule::Debounced
            }
        };
        request_render(tab_index, RenderWork::Layout, schedule);
    }

    if st.tabs[tab_index].ready_for_script_execution() {
        flush_pending_render_before_scripts(tab_index);
        execute_pending_scripts(tab_index);
    }
}

/// Handle a completed web font fetch: load TTF data into libfont.
///
/// Returns `true` if the font was loaded and a relayout is needed.
pub(crate) fn handle_font_done(
    tab_index: usize,
    family: String,
    weight: u32,
    italic: bool,
    body: Vec<u8>,
    display: libwebview::css::FontDisplay,
    generation: u32,
) -> bool {
    let st = state();
    if tab_index >= st.tabs.len() {
        return false;
    }
    if !st.tabs[tab_index].load_state.generation_matches(generation) {
        return false;
    }
    crate::surf_log!(
        "[surf] font done: tab={} family='{}' bytes={} display={} gen={}",
        tab_index,
        family,
        body.len(),
        font_display_name(display),
        generation
    );

    // Try loading the font data (supports TTF/sfnt and WOFF2 TrueType outlines).
    let webview = &mut st.tabs[tab_index].webview;
    if let Some(font_id) = resources::load_valid_web_font_data(&family, &body) {
        webview.register_web_font_with_style(&family, weight, italic, font_id);
        crate::surf_log!("[surf] loaded web font '{}' -> id {}", family, font_id);
        log_tab_load_state(tab_index, "after_font_loaded");
    } else {
        // The layout that follows names the next choice.
        webview.font_failed(&family, weight, italic);
        crate::surf_log!("[surf] failed to load web font '{}'", family);
        log_tab_load_state(tab_index, "after_font_failed");
    }
    true
}
