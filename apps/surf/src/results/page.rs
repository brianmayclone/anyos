// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! A page has arrived, or could not be loaded.

use super::*;

/// Handle a completed navigation fetch: decode body, render HTML, update
/// history, queue external resources.
pub(crate) fn handle_nav_done(
    tab_index: usize,
    mut response: http::Response,
    original_url: http::Url,
    _worker_cookies: http::CookieJar,
    generation: u32,
) {
    let st = state();
    let tab_idx = tab_index;
    if tab_idx >= st.tabs.len() {
        return;
    }

    // Discard stale result from a previous navigation.
    if !st.tabs[tab_idx].load_state.generation_matches(generation) {
        return;
    }

    crate::surf_log!(
        "[surf] nav done: tab={} status={} bytes={} gen={}",
        tab_idx,
        response.status,
        response.body.len(),
        generation
    );

    if response.transfer.is_some() {
        downloads::from_response(response, st.tabs[tab_idx].posted);
        return tab::stay(tab_idx);
    }

    // A server error page is a document at the response URL. Dropping
    // it leaves the previous page visible with the wrong address.
    let mime = http::download::media_type(&response.headers);
    let mut status_text = tab::status("Done");
    if response.status < 200 || response.status >= 400 {
        status_text = tab::status("HTTP error ");
        ui::push_u32(&mut status_text, response.status as u32);
        if !http::download::error_document(response.status, &mime, &response.body) {
            // Only a GET can be retried here. A completed form submission
            // has no retained request body and must not turn into a GET.
            if (400..600).contains(&response.status) && !st.tabs[tab_idx].posted {
                let target = response.final_url.as_ref().unwrap_or(&original_url);
                let refusal = not_opened::Refusal {
                    host: target.host.clone(),
                    cause: not_opened::Cause::Http(response.status),
                    url: ui::format_url(target),
                    posted: None,
                    replace: false,
                    asked: true,
                    allowed: false,
                };
                show_failure(tab_idx, status_text, refusal);
                return log_tab_load_state(tab_idx, "http_error_view");
            }
            // The form is still live. Restore same-document navigation
            // and script timers without replaying the submitted request.
            tab::stay_with_status(tab_idx, status_text);
            log_tab_load_state(tab_idx, "retained_response");
            return;
        }
    }

    st.tabs[tab_idx].status_text = tab::status("Rendering...");
    if st.active_tab == tab_idx {
        ui::update_status();
    }

    if media::video_response(&response.headers) {
        let base = response.final_url.unwrap_or(original_url);
        media::open(tab_idx, base, media::Source::Response(response.body));
        return;
    }
    media::clear(tab_idx);
    // Decode response body (charset detection + Latin-1 transcoding).
    let body_text = resources::decode_http_body(&response.body, &response.headers);

    // Determine base URL (post-redirect URL takes precedence).
    let base_url = response.final_url.unwrap_or(original_url);
    let url_str = ui::format_url(&base_url);
    let body_text = plain_document::wrap(&mime, &body_text, &url_str).unwrap_or(body_text);
    crate::surf_log!(
        "[surf] nav render start: tab={} url={} html_chars={}",
        tab_idx,
        url_str,
        body_text.len()
    );

    // Clear all state from the previous page (DOM, layout, images, JS, CSS).
    st.tabs[tab_idx].start_at_top();
    st.tabs[tab_idx].webview.navigate_clear();
    st.tabs[tab_idx].clear_scripts();
    // The previous page logged on until its successor arrived.
    st.tabs[tab_idx].js_console_logged_len = 0;
    st.tabs[tab_idx].deferred_images.clear();
    st.tabs[tab_idx].requested_image_urls.clear();
    st.tabs[tab_idx].image_request_aliases.clear();
    st.tabs[tab_idx].requested_iframe_snapshots.clear();
    st.tabs[tab_idx].deferred_images_inflight.clear();
    st.tabs[tab_idx].favicon_pixels.clear();
    st.tabs[tab_idx].favicon_w = 0;
    st.tabs[tab_idx].favicon_h = 0;
    st.tabs[tab_idx].requested_favicon_url.clear();
    st.tabs[tab_idx].css_background_scan_pending = false;
    st.tabs[tab_idx].stylesheet_links.clear();
    st.tabs[tab_idx].inline_svg_cache.clear();
    st.tabs[tab_idx].svg_sprites.clear();

    // Set URL and cookies on the JS runtime before rendering.
    st.tabs[tab_idx].webview.set_url(&url_str);
    st.tabs[tab_idx].webview.js_runtime().set_cookies("");

    // Parse and store the HTML document (without JS). We intentionally defer
    // the first expensive full relayout until the stylesheet gate is ready so
    // large pages do not spend seconds rendering a mostly-unstyled version
    // only to immediately throw it away once CSS arrives.
    st.tabs[tab_idx].load_state.begin_parse();
    log_tab_load_state(tab_idx, "begin_parse");
    st.tabs[tab_idx].webview.set_base_background(0xFFFF_FFFF);
    st.tabs[tab_idx].webview.set_html_dom_only(&body_text);
    let tab = &mut st.tabs[tab_idx];
    tab.context.attach(tab.webview.js_runtime(), &url_str, &response.headers);
    if st.config.js_enabled && matches!(base_url.scheme.as_str(), "http" | "https") {
        st.tabs[tab_idx].webview.enable_html_clicks(&response.headers);
    }
    st.tabs[tab_idx].webview.js_runtime().own_document_realm();
    st.tabs[tab_idx].webview.js_runtime().set_same_origin_get(&url_str, http::script_get);
    st.tabs[tab_idx].webview.js_runtime().set_cacheable_same_origin_get(http::cached_script_get);
    st.tabs[tab_idx].webview.js_runtime().set_script_transport(&url_str, http::script_request);
    st.tabs[tab_idx].webview.js_runtime().set_stream_transport(http::stream_request);
    st.tabs[tab_idx].webview.js_runtime().set_first_party_cookies(st.cookies.for_document(&base_url));
    st.tabs[tab_idx].webview.set_referrer_policy(&response.headers);
    st.tabs[tab_idx].webview.js_runtime().set_xhr_worker(net_worker::submit_xhr);
    crate::surf_log!(
        "[surf] html parsed: tab={} title_present={} dom_present={}",
        tab_idx,
        st.tabs[tab_idx].webview.get_title().is_some(),
        st.tabs[tab_idx].webview.dom().is_some()
    );
    let document_base = st.tabs[tab_idx].webview.dom()
        .map_or_else(|| base_url.clone(), |dom| http::document_base(&base_url, dom));
    if let Some(refresh_url) = st.tabs[tab_idx].webview.immediate_meta_refresh_url() {
        let resolved = http::resolve_url(&document_base, &refresh_url);
        let target = ui::format_url(&resolved);
        crate::surf_log!("[surf] meta refresh: tab={} to {}", tab_idx, target);
        if tab_idx == st.active_tab {
            tab::navigate(&target);
        }
        return;
    }

    // Extract page title.
    let title = st.tabs[tab_idx]
        .webview
        .get_title()
        .unwrap_or_else(String::new);

    st.tabs[tab_idx].record_history(&url_str);
    let revisit = st.tabs[tab_idx].load_state.revisit;
    st.tabs[tab_idx].show_place(revisit);

    st.tabs[tab_idx].page_title = title;
    st.tabs[tab_idx].url_text = libwebview::url_privacy::display_url(&url_str);
    st.tabs[tab_idx].current_url = Some(base_url.clone());
    st.tabs[tab_idx].status_text = status_text;
    st.tabs[tab_idx].is_loading = false;

    // Update chrome UI.
    if st.active_tab == tab_idx {
        let url_for_field = st.tabs[tab_idx].url_text.clone();
        ui::follow_address(&url_for_field);
        ui::update_title();
        ui::update_status();
    }
    ui::update_tab_labels();
    if st.active_tab == tab_idx {
        ui::update_devtools();
    }

    // Connect any WebSockets that JS requested during set_html().
    connect_pending_ws(tab_idx);

    let generation = st.tabs[tab_idx].load_state.generation;

    // Match surf-host more closely: queue stylesheets first, but do not let
    // hundreds of images block external scripts in the single network worker.
    let pending_stylesheet_count = if let Some(dom) = st.tabs[tab_idx].webview.dom() {
        resources::queue_favicon(dom, &base_url, tab_idx);
        let css_count = resources::queue_stylesheets(&mut st.tabs[tab_idx], &base_url, tab_idx);
        css_count
    } else {
        0
    };
    if resources::queue_inline_svgs(&st.tabs[tab_idx].webview, &base_url, tab_idx)
        && pending_stylesheet_count == 0
    {
        request_layout_refresh(tab_idx);
    }
    // Collect script entries (inline + external) in document order.
    // External scripts are queued after stylesheets/fonts, but before images,
    // so app boot code is not delayed behind hundreds of media downloads.
    {
        let entries = st.tabs[tab_idx].webview.script_entries();
        debugger::collect(&mut st.tabs[tab_idx], &entries);
        let mut pending = Vec::with_capacity(entries.len());
        let mut modes = Vec::with_capacity(entries.len());
        let mut labels = Vec::with_capacity(entries.len());
        let mut awaited = Vec::with_capacity(entries.len());
        let mut modules = Vec::with_capacity(entries.len());
        let mut ext_count = 0usize;
        let mut inline_count = 0usize;
        let mut async_count = 0usize;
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
                        queue_module_dependencies(tab_idx, &document_base, text, generation);
                        let imports = static_imports(tab_idx, &document_base, text);
                        st.tabs[tab_idx].modules.arrived(&specifier, imports);
                        pending.push(Some(module_import_wrapper(&specifier)));
                        modules.push(specifier);
                    } else {
                        modules.push(String::new());
                        pending.push(Some(text.clone()));
                    }
                    modes.push(mode.clone());
                    labels.push(label);
                    awaited.push(false);
                    inline_count += 1;
                    if matches!(mode, libwebview::js::ScriptMode::Async) {
                        async_count += 1;
                    }
                }
                libwebview::js::ScriptEntry::External { src: src_url, mode } => {
                    let full_url = http::resolve_url(&document_base, src_url);
                    crate::surf_log!("[surf] queuing script fetch [{}]: {}", slot, src_url);
                    net_worker::submit(net_worker::FetchRequest::Script {
                        tab_index: tab_idx,
                        slot,
                        src: src_url.clone(),
                        url: full_url,
                        generation,
                    });
                    pending.push(None);
                    modes.push(mode.clone());
                    labels.push(src_url.clone());
                    awaited.push(true);
                    modules.push(String::new());
                    if matches!(mode, libwebview::js::ScriptMode::Async) {
                        async_count += 1;
                    }
                    if !matches!(mode, libwebview::js::ScriptMode::Async) {
                        ext_count += 1;
                    }
                }
            }
        }
        st.tabs[tab_idx].pending_scripts = pending;
        st.tabs[tab_idx].pending_script_modes = modes;
        st.tabs[tab_idx].pending_script_labels = labels;
        st.tabs[tab_idx].awaited_scripts = awaited;
        st.tabs[tab_idx].script_modules = modules;
        crate::devtools::sources_updated(tab_idx);
        st.tabs[tab_idx]
            .load_state
            .begin_subresource_load(pending_stylesheet_count, ext_count);
        st.tabs[tab_idx].load_state.pending_async_count = async_count;
        st.tabs[tab_idx].webview.js_runtime().begin_loading();
        crate::surf_log!(
            "[surf] subresources queued: tab={} stylesheets={} scripts_total={} inline_scripts={} external_blocking_or_defer={} async_scripts={}",
            tab_idx,
            pending_stylesheet_count,
            entries.len(),
            inline_count,
            ext_count,
            async_count
        );
        log_tab_load_state(tab_idx, "after_begin_subresource_load");
        if entries
            .iter()
            .any(|entry| matches!(entry, libwebview::js::ScriptEntry::External { .. }))
        {
            ensure_net_poll_timer();
        }
    }
    let modulepreload_count = queue_modulepreload_dependencies(tab_idx, &document_base, generation);
    if modulepreload_count > 0 {
        crate::surf_log!(
            "[surf] modulepreloads queued: tab={} count={}",
            tab_idx,
            modulepreload_count
        );
        log_tab_load_state(tab_idx, "after_modulepreload_queue");
    }

    if st.tabs[tab_idx].webview.dom().is_some() {
        let startup_critical_only =
            pending_stylesheet_count > 0 || st.tabs[tab_idx].load_state.pending_script_count > 0;
        resources::queue_images(&base_url, tab_idx, startup_critical_only);
        let _ = promote_viewport_deferred_images_for_tab(tab_idx);
    }
    log_tab_load_state(tab_idx, "after_queue_images");

    if pending_stylesheet_count == 0 {
        // With only inline CSS there is no stylesheet completion callback.
        // Discover CSS images after the first style resolution in this case.
        st.tabs[tab_idx].css_background_scan_pending = true;
        request_render(tab_idx, RenderWork::Layout, RenderSchedule::Immediate);
    }

    // Run scripts only after the stylesheet chain has finished loading, and
    // flush any pending CSS layout before JS gets a chance to mutate the DOM.
    if st.tabs[tab_idx].ready_for_script_execution() {
        execute_pending_scripts(tab_idx);
    } else {
        flush_deferred_resize_if_ready();
    }

    // Restart animation/scroll tick timer (may have been stopped while idle).
    ensure_anim_timer();

    // Refresh DevTools panels — DOM is now populated.
    devtools::refresh_inspector();
    devtools::refresh_console();
}

/// Handle a navigation error: show the error message in the status bar.
pub(crate) fn handle_nav_error(
    tab_index: usize,
    error_msg: &'static str,
    unknown_host: bool,
    refusal: Box<not_opened::Refusal>,
    generation: u32,
) {
    let st = state();
    let tab_idx = tab_index;
    if tab_idx >= st.tabs.len() || !st.tabs[tab_idx].load_state.generation_matches(generation) {
        return;
    }
    // What looked like an address was none. Search for it.
    let search = st.tabs[tab_idx].search_instead.take();
    if let Some(url) = search.filter(|_| unknown_host && tab_idx == st.active_tab) {
        crate::surf_log!("[surf] unknown host, searching instead");
        return tab::navigate(&url);
    }
    show_failure(tab_idx, String::from(i18n::t(error_msg)), *refusal);
}

fn show_failure(tab_idx: usize, message: String, mut refusal: not_opened::Refusal) {
    let st = state();
    st.tabs[tab_idx].load_state.mark_failed();
    st.tabs[tab_idx].is_loading = false;
    st.tabs[tab_idx].status_text = message;
    refusal.replace = st.tabs[tab_idx].load_state.replace_history;
    st.tabs[tab_idx].url_text = libwebview::url_privacy::display_url(&refusal.url);
    st.tabs[tab_idx].not_opened = Some(refusal);
    if st.active_tab == tab_idx {
        let address = st.tabs[tab_idx].url_text.clone();
        ui::follow_address(&address);
    }
    if st.active_tab == tab_idx {
        ui::update_status();
    }
    ui::update_tab_labels();
    flush_deferred_resize_if_ready();
}
