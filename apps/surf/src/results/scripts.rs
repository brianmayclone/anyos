// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Scripts have arrived: source aliases and dependencies of modules, and the
//! order in which waiting scripts start.

use super::*;

pub(crate) fn module_import_wrapper(specifier: &str) -> String {
    anyos_std::format!("__import__({});", js_string_literal(specifier))
}

pub(crate) fn module_url_key(url: &http::Url) -> String {
    ui::format_url(url)
}

pub(crate) fn register_module_source_aliases(
    tab_index: usize,
    specifier: &str,
    url: &http::Url,
    source: &str,
) {
    let st = state();
    if tab_index >= st.tabs.len() || source.is_empty() {
        return;
    }
    let absolute = module_url_key(url);
    st.tabs[tab_index]
        .webview
        .js_runtime()
        .register_module_source(specifier, source);
    st.tabs[tab_index]
        .webview
        .js_runtime()
        .register_module_source(&absolute, source);
    for alias in module_source_aliases(specifier, url) {
        st.tabs[tab_index]
            .webview
            .js_runtime()
            .register_module_source(&alias, source);
    }
}

pub(crate) fn module_source_aliases(specifier: &str, url: &http::Url) -> Vec<String> {
    let mut aliases = Vec::new();
    push_unique_module_alias(&mut aliases, specifier);
    push_unique_module_alias(&mut aliases, &module_url_key(url));
    push_unique_module_alias(&mut aliases, &url.path);
    push_unique_module_alias(&mut aliases, url.path.trim_start_matches('/'));

    if let Some(file_start) = url.path.rfind('/') {
        let file = &url.path[file_start + 1..];
        push_unique_module_alias(&mut aliases, &anyos_std::format!("./{}", file));
        if url.path.contains("/chunks/") {
            push_unique_module_alias(&mut aliases, &anyos_std::format!("../chunks/{}", file));
            push_unique_module_alias(&mut aliases, &anyos_std::format!("./chunks/{}", file));
        }
        if url.path.contains("/entries/") {
            push_unique_module_alias(&mut aliases, &anyos_std::format!("../entries/{}", file));
            push_unique_module_alias(&mut aliases, &anyos_std::format!("./entries/{}", file));
        }
    }

    aliases
}

pub(crate) fn push_unique_module_alias(aliases: &mut Vec<String>, alias: &str) {
    if alias.is_empty() || aliases.iter().any(|existing| existing == alias) {
        return;
    }
    aliases.push(String::from(alias));
}

pub(crate) fn queue_modulepreload_dependencies(
    tab_index: usize,
    page_url: &http::Url,
    generation: u32,
) -> usize {
    let links = state()
        .tabs
        .get(tab_index)
        .and_then(|tab| tab.webview.dom())
        .map(libwebview::js::extract_modulepreload_links_from_dom)
        .unwrap_or_default();
    if links.is_empty() {
        return 0;
    }

    let st = state();
    if tab_index >= st.tabs.len() {
        return 0;
    }

    let mut queued = 0usize;
    for specifier in links {
        let url = http::resolve_url(page_url, &specifier);
        let key = module_url_key(&url);
        if !st.tabs[tab_index].modules.request(&key) {
            continue;
        }
        crate::surf_log!(
            "[surf] queuing modulepreload fetch: tab={} specifier={}",
            tab_index,
            specifier
        );
        net_worker::submit(net_worker::FetchRequest::ModuleScript {
            tab_index,
            specifier,
            url,
            generation,
        });
        queued += 1;
    }

    if queued > 0 {
        ensure_net_poll_timer();
    }
    queued
}

/// The addresses a module cannot run without.
pub(crate) fn static_imports(tab_index: usize, referrer: &http::Url, source: &str) -> Vec<String> {
    let st = state();
    let tab = &mut st.tabs[tab_index];
    let page = tab.current_url.as_ref().map(module_url_key).unwrap_or_default();
    libwebview::js::extract_module_specifiers(source).iter().filter_map(|specifier| {
        let mapped = tab.webview.mapped_module(&page, &module_url_key(referrer), specifier)?;
        Some(module_url_key(&http::resolve_url(referrer, &mapped)))
    }).collect()
}

pub(crate) fn queue_module_dependencies(
    tab_index: usize,
    referrer_url: &http::Url,
    source: &str,
    generation: u32,
) -> usize {
    let page_url = state()
        .tabs
        .get(tab_index)
        .and_then(|tab| tab.current_url.as_ref())
        .map(module_url_key)
        .unwrap_or_default();
    let current_page_id = crate::tab::cached_vike_page_id(tab_index);
    let specs = libwebview::js::extract_module_specifiers_for_page_with_page_id(
        source,
        &page_url,
        current_page_id.as_deref(),
    );
    if specs.is_empty() {
        return 0;
    }

    let st = state();
    if tab_index >= st.tabs.len() {
        return 0;
    }

    let mut queued = 0usize;
    for specifier in specs {
        let Some(mapped) = st.tabs[tab_index].webview.mapped_module(&page_url, &module_url_key(referrer_url), &specifier) else {
            continue;
        };
        let url = http::resolve_url(referrer_url, &mapped);
        let key = module_url_key(&url);
        if !st.tabs[tab_index].modules.request(&key) {
            continue;
        }
        crate::surf_log!(
            "[surf] queuing module fetch: tab={} specifier={} referrer={}://{}{}",
            tab_index,
            specifier,
            referrer_url.scheme,
            referrer_url.host,
            referrer_url.path
        );
        net_worker::submit(net_worker::FetchRequest::ModuleScript {
            tab_index,
            specifier,
            url,
            generation,
        });
        queued += 1;
    }

    if queued > 0 {
        ensure_net_poll_timer();
    }
    queued
}

pub(crate) fn handle_module_script_done(
    tab_index: usize,
    specifier: String,
    url: http::Url,
    body: Vec<u8>,
    headers: String,
    generation: u32,
) {
    let st = state();
    if tab_index >= st.tabs.len() {
        return;
    }
    if !st.tabs[tab_index].load_state.generation_matches(generation) {
        return;
    }
    let text = resources::decode_http_body(&body, &headers);
    if !text.is_empty() {
        register_module_source_aliases(tab_index, &specifier, &url, &text);
        queue_module_dependencies(tab_index, &url, &text, generation);
    }
    let imports = static_imports(tab_index, &url, &text);
    st.tabs[tab_index].modules.arrived(&module_url_key(&url), imports);
    log_tab_load_state(tab_index, "after_module_script_done");
    if tab_has_pending_script_kind(tab_index, false) && st.tabs[tab_index].ready_for_script_execution() {
        execute_pending_scripts(tab_index);
    }
}

/// Handle a completed external script fetch.
///
/// Places the fetched text into the tab's `pending_scripts` slot.
/// When all slots are filled, executes all scripts in document order.
pub(crate) fn handle_script_done(
    tab_index: usize,
    slot: usize,
    url: http::Url,
    body: Vec<u8>,
    headers: String,
    generation: u32,
) {
    let st = state();
    if tab_index >= st.tabs.len() {
        crate::surf_log!(
            "[surf] dropping ScriptDone: tab {} out of range (tabs={})",
            tab_index,
            st.tabs.len()
        );
        return;
    }
    if !st.tabs[tab_index].load_state.generation_matches(generation) {
        crate::surf_log!(
            "[surf] dropping ScriptDone: stale generation tab={} slot={} got={} expected={}",
            tab_index,
            slot,
            generation,
            st.tabs[tab_index].load_state.generation
        );
        return;
    }
    if slot >= st.tabs[tab_index].pending_scripts.len() {
        crate::surf_log!(
            "[surf] dropping ScriptDone: slot {} out of range (pending_len={})",
            slot,
            st.tabs[tab_index].pending_scripts.len()
        );
        return;
    }

    let failed = body == libwebview::js::FAILED_SCRIPT.as_bytes();
    let text = if failed { String::new() } else { resources::decode_http_body(&body, &headers) };
    st.tabs[tab_index].debugger.received(slot, &text);
    devtools::sources_updated(tab_index);
    let label = st.tabs[tab_index]
        .pending_script_labels
        .get(slot)
        .cloned()
        .unwrap_or_else(|| String::from("<unknown>"));
    if !text.is_empty() {
        register_module_source_aliases(tab_index, &label, &url, &text);
        queue_module_dependencies(tab_index, &url, &text, generation);
    }
    crate::surf_log!(
        "[surf] script [{}] fetched: {} bytes label={} pending_before={}",
        slot,
        text.len(),
        label,
        st.tabs[tab_index].load_state.pending_script_count
    );
    let mode = st.tabs[tab_index]
        .pending_script_modes
        .get(slot)
        .cloned()
        .unwrap_or(libwebview::js::ScriptMode::Blocking);
    if failed {
        st.tabs[tab_index].pending_scripts[slot] = Some(libwebview::js::FAILED_SCRIPT.into());
    } else if matches!(mode, libwebview::js::ScriptMode::Module) {
        let address = module_url_key(&url);
        let imports = static_imports(tab_index, &url, &text);
        let tab = &mut st.tabs[tab_index];
        tab.modules.arrived(&address, imports);
        tab.pending_scripts[slot] = Some(module_import_wrapper(&address));
        if let Some(name) = tab.script_modules.get_mut(slot) {
            *name = address;
        }
    } else {
        st.tabs[tab_index].pending_scripts[slot] = Some(text);
    }
    if let Some(awaited) = st.tabs[tab_index].awaited_scripts.get_mut(slot) {
        *awaited = false;
    }

    let mode = st.tabs[tab_index]
        .pending_script_modes
        .get(slot)
        .cloned()
        .unwrap_or(libwebview::js::ScriptMode::Blocking);
    if !matches!(mode, libwebview::js::ScriptMode::Async) {
        st.tabs[tab_index].load_state.on_script_finished();
    } else {
        let count = &mut st.tabs[tab_index].load_state.pending_async_count;
        *count = count.saturating_sub(1);
    }

    crate::surf_log!(
        "[surf] script [{}] stored: pending_after={} stylesheets_pending={} mode={}",
        slot,
        st.tabs[tab_index].load_state.pending_script_count,
        st.tabs[tab_index].load_state.pending_stylesheet_count,
        script_mode_name(mode.clone())
    );
    log_tab_load_state(tab_index, "after_script_done");

    if matches!(mode, libwebview::js::ScriptMode::Async) {
        crate::surf_log!(
            "[surf] async script [{}] buffered until blocking/defer gate opens",
            slot
        );
    }

    // Execute when the blocking stylesheet/script gate is open.
    if st.tabs[tab_index].ready_for_script_execution() {
        execute_pending_scripts(tab_index);
    }
}

/// Schedule pending scripts for a tab in document order.
///
/// Called when all external script fetches have completed (or immediately
/// if the page has only inline scripts). The actual execution is pumped in
/// small UI-timer slices so heavy pages do not block image/font completion
/// accounting and painting for many seconds.
pub(crate) fn execute_pending_scripts(tab_index: usize) {
    let st = state();
    if tab_index >= st.tabs.len() {
        return;
    }
    if !st.tabs[tab_index].ready_for_script_execution() {
        log_tab_load_state(tab_index, "execute_pending_scripts_blocked");
        return;
    }

    if !tab_has_pending_script_kind(tab_index, false) {
        st.tabs[tab_index].load_state.mark_interactive();
        log_tab_load_state(tab_index, "mark_interactive_no_blocking_scripts");
        execute_buffered_async_scripts(tab_index);
        pump_deferred_images_for_tab(tab_index);
        flush_deferred_resize_if_ready();
        return;
    }

    crate::surf_log!(
        "[surf] execute_pending_scripts: tab={} pending_slots={} scheduled",
        tab_index,
        st.tabs[tab_index].pending_scripts.len()
    );
    schedule_script_pump_for_tab(tab_index);
}
