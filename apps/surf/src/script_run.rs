// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Runs the scripts of pages: which one is next, handing it to the worker for
//! scripts, timers, and what a finished script changed.

use super::*;

const JS_TIMER_CALLBACK_BUDGET: usize = 4;
const JS_WORKER_POLL_INTERVAL_MS: u32 = 50;

pub(crate) fn script_mode_name(mode: libwebview::js::ScriptMode) -> &'static str {
    match mode {
        libwebview::js::ScriptMode::Blocking => "blocking",
        libwebview::js::ScriptMode::Defer => "defer",
        libwebview::js::ScriptMode::Async => "async",
        libwebview::js::ScriptMode::Module => "module",
    }
}

// A ready job runs on the JS worker. Yield to UI input between jobs,
// but do not wait an entire frame for each script in a document.
pub(crate) fn script_pump_delay_ms() -> u32 {
    if scroll_interaction_hot() { 16 } else { 1 }
}

pub(crate) fn js_string_literal(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = core::fmt::Write::write_fmt(&mut out, format_args!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// Keep the caller active until its event, default action and any simultaneous
// location change have finished. Resolve outstanding requests on live tabs.
extern "C" fn update_auxiliary_tabs(_: u64) {
    while let Some(index) = state().tabs.iter().rposition(|tab| tab.context.close_requested()) {
        let last = state().tabs.len() == 1;
        ui::close_tab(index);
        if last { return; }
    }
    while let Some((opener, url, context)) = state().tabs.iter_mut().enumerate().find_map(|(index, tab)| {
        let (url, context) = tab.popup.take()?;
        Some((index, url, context))
    }) {
        if context.close_requested() { continue; }
        let notice = other_browser::for_popup(opener);
        ui::add_tab();
        let st = state();
        st.tabs[st.active_tab].context = context;
        st.tabs[st.active_tab].other_browser = notice;
        tab::navigate(&url);
    }
    schedule_js_runtime_timer();
}

pub(crate) fn drain_js_navigation_for_tab(tab_index: usize) -> bool {
    if let Some(tab) = state().tabs.get_mut(tab_index).filter(|tab| tab.popup.is_none()) {
        tab.popup = tab.context.take_popup(tab.webview.js_runtime());
    }
    if state().tabs.iter().any(|tab| tab.popup.is_some() || tab.context.close_requested()) {
        ui_lib::marshal_dispatch(update_auxiliary_tabs, 0);
    }
    printing::schedule(tab_index);
    media::drain_commands(tab_index);
    apply_title_changes(tab_index);
    apply_history_changes(tab_index);
    let offset = state().tabs.get_mut(tab_index)
        .and_then(|tab| tab.webview.take_history_offset());
    if tab::resume_traversal(tab_index) { return true; }
    let st = state();
    if tab_index >= st.tabs.len() {
        return false;
    }
    let mut requests = st.tabs[tab_index].webview.take_pending_navigation_requests();
    requests.retain(|nav| {
        !nav.download.as_ref().is_some_and(|wish| downloads::from_page(&st.tabs[tab_index], &nav.url, wish))
    });
    let Some(nav) = requests.pop() else {
        return offset.is_some_and(|delta| tab::move_within_document(tab_index, delta));
    };
    let url = nav.url;
    let replace = nav.replace;
    let target = if let Some(base) = st.tabs[tab_index].base_url() {
        let resolved = http::resolve_url(&base, &url);
        ui::format_url(&resolved)
    } else {
        url
    };
    if tab_index != st.active_tab {
        return false;
    }
    let tab = &st.tabs[tab_index];
    let now = anyos_std::sys::uptime_ms();
    let mut count = 1;
    if let Some((previous, dispatched, repeats)) = &tab.script_navigation {
        if *previous == target {
            if tab.load_state.phase == tab::PageLoadPhase::FetchingDocument {
                return true; // the requested document is already on its way
            }
            // Limit a tight chain of identical automatic navigations as in
            // surf-host. Keep the last document visible and allow manual
            // reload, a different destination, or a later refresh.
            if now.wrapping_sub(*dispatched) < 30_000 {
                if *repeats >= 3 {
                    crate::surf_log!("[surf-js] stopped repeated script navigation");
                    return false;
                }
                count = repeats + 1;
            }
        }
    }
    crate::surf_log!(
        "[surf-js] {} to {}",
        if replace { "replace" } else { "navigate" },
        target
    );
    tab::navigate_with_history(&target, replace);
    state().tabs[tab_index].script_navigation = Some((target, now, count));
    true
}

pub(crate) fn mirror_new_js_console_lines(tab_index: usize) {
    const MAX_MIRRORED_CONSOLE_LINES_PER_DRAIN: usize = 24;
    let st = state();
    if tab_index >= st.tabs.len() {
        return;
    }
    if !crate::log_privacy::wanted() {
        st.tabs[tab_index].js_console_logged_len = st.tabs[tab_index].webview.js_console().len();
        return;
    }
    let console_start = st.tabs[tab_index]
        .js_console_logged_len
        .min(st.tabs[tab_index].webview.js_console().len());
    let console = st.tabs[tab_index].webview.js_console();
    let new_lines = &console[console_start..];
    for line in new_lines.iter().take(MAX_MIRRORED_CONSOLE_LINES_PER_DRAIN) {
        crate::surf_log!("[surf-js] {}", line);
    }
    if new_lines.len() > MAX_MIRRORED_CONSOLE_LINES_PER_DRAIN {
        crate::surf_log!(
            "[surf-js] suppressed {} repeated console line(s)",
            new_lines.len() - MAX_MIRRORED_CONSOLE_LINES_PER_DRAIN
        );
    }
    st.tabs[tab_index].js_console_logged_len = console.len();
}

pub(crate) fn execute_script_slot(tab_index: usize, slot: usize, script: String, label: &str) {
    let script_label = {
        let st = state();
        if tab_index >= st.tabs.len() {
            return;
        }
        if !st.config.js_enabled {
            crate::surf_log!(
                "[surf] JS disabled in settings — skipping {} script [{}]",
                label,
                slot
            );
            return;
        }
        st.tabs[tab_index]
            .pending_script_labels
            .get(slot)
            .cloned()
            .unwrap_or_else(|| String::from("<unknown>"))
    };
    let generation;
    let js_state;
    {
        let st = state();
        if tab_index >= st.tabs.len() || st.tabs[tab_index].js_worker_busy {
            return;
        }
        generation = st.tabs[tab_index].load_state.generation;
        let Some(state) = st.tabs[tab_index].webview.take_js_execution_state() else {
            if slot < st.tabs[tab_index].pending_scripts.len()
                && st.tabs[tab_index].pending_scripts[slot].is_none()
            {
                st.tabs[tab_index].pending_scripts[slot] = Some(script);
            }
            schedule_script_pump_for_tab(tab_index);
            return;
        };
        st.tabs[tab_index].js_worker_busy = true;
        js_state = state;
    }
    crate::surf_log!(
        "[surf] scheduling {} script [{}] on JS worker: {} bytes={}",
        label,
        slot,
        script_label,
        script.len()
    );
    let debug = debugger::arm(tab_index, slot);
    let request = js_worker::JsWorkerRequest {
        cancelled: state().tabs[tab_index].load_state.cancelled.clone(),
        tab_index,
        job: js_worker::JsWorkerJob::Script {
            debug,
            slot,
            label: String::from(label),
            script_label,
            script,
        },
        state: js_state,
        generation,
    };
    match js_worker::submit(request) {
        Ok(()) => ensure_js_worker_poll_timer(),
        Err(request) => {
            crate::surf_log!(
                "[surf] JS worker unavailable for {} script [{}]; running inline",
                label,
                slot
            );
            run_js_worker_request_inline(request);
        }
    }
}

pub(crate) fn finish_script_slot(result: js_worker::JsWorkerResult) {
    let (slot, label, script_label) = match result.kind {
        js_worker::JsWorkerResultKind::Script {
            slot,
            label,
            script_label,
        } => (slot, label, script_label),
        js_worker::JsWorkerResultKind::Timer { fired } => {
            finish_js_timer_job(
                result.tab_index,
                result.state,
                result.exec_ms,
                result.generation,
                Some(fired),
            );
            return;
        }
        js_worker::JsWorkerResultKind::Stream => {
            finish_js_timer_job(
                result.tab_index,
                result.state,
                result.exec_ms,
                result.generation,
                None,
            );
            return;
        }
    };
    let changed;
    {
        let st = state();
        if result.tab_index >= st.tabs.len() {
            return;
        }
        if !st.tabs[result.tab_index]
            .load_state
            .generation_matches(result.generation)
        {
            // A newer page may already have handed off its own DOM.
            crate::surf_log!(
                "[surf] discarding stale {} script [{}]: {}",
                label,
                slot,
                script_label
            );
            schedule_script_pump_for_tab(result.tab_index);
            return;
        }
        changed = st.tabs[result.tab_index]
            .webview
            .finish_js_execution_state(result.state);
        st.tabs[result.tab_index].js_worker_busy = false;
        devtools::script_finished(result.tab_index);
    }
    crate::surf_log!(
        "[surf] finished {} script [{}] inline={} exec_ms={}",
        label,
        slot,
        script_label == "<inline>",
        result.exec_ms
    );
    mirror_new_js_console_lines(result.tab_index);
    apply_js_host_mutations(result.tab_index);
    connect_pending_ws(result.tab_index);
    if drain_js_navigation_for_tab(result.tab_index) {
        return;
    }
    resume_viewport_after_js(result.tab_index);
    if changed {
        let base_url = {
            let st = state();
            st.tabs
                .get(result.tab_index)
                .and_then(|tab| tab.current_url.clone())
        };
        if let Some(base_url) = base_url {
            let rasterized_svg = {
                let st = state();
                result.tab_index < st.tabs.len()
                    && resources::queue_inline_svgs(
                        &st.tabs[result.tab_index].webview,
                        &base_url,
                        result.tab_index,
                    )
            };
            if rasterized_svg {
                request_layout_refresh(result.tab_index);
            }
            {
                let st = state();
                if result.tab_index < st.tabs.len() {
                    let tab = &mut st.tabs[result.tab_index];
                    let added = resources::queue_stylesheets(tab, &base_url, result.tab_index);
                    tab.load_state.on_stylesheets_added(added);
                    resources::queue_images(&base_url, result.tab_index, false);
                }
            }
            queue_iframe_snapshots_for_tab(result.tab_index);
            pump_deferred_images_for_tab(result.tab_index);
        }
        ensure_anim_timer();
    }
    finish_blocking_scripts_for_tab(result.tab_index);
    if any_script_work_pending() {
        schedule_script_pump();
    }
    {
        let st = state();
        if result.tab_index < st.tabs.len()
            && st.tabs[result.tab_index].webview.has_pending_js_work()
        {
            schedule_js_runtime_timer();
        }
    }
}

pub(crate) fn finish_js_timer_job(
    tab_index: usize,
    state_value: libwebview::JsExecutionState,
    exec_ms: u32,
    generation: u32,
    fired: Option<usize>,
) {
    let visual_only = state_value.has_only_visual_style_updates();
    let changed;
    {
        let st = state();
        if tab_index >= st.tabs.len() {
            return;
        }
        if !st.tabs[tab_index].load_state.generation_matches(generation) {
            // A newer page may already have handed off its own DOM.
            return;
        }
        changed = st.tabs[tab_index]
            .webview
            .finish_js_execution_state(state_value);
        st.tabs[tab_index].js_worker_busy = false;
    }
    if option_env!("SURF_TRACE_WORKERS").is_some() && exec_ms >= 8 {
        crate::surf_log!(
            "[surf-perf] finished JS timer job: tab={} fired={} exec_ms={}",
            tab_index,
            fired.unwrap_or(0),
            exec_ms
        );
    }
    mirror_new_js_console_lines(tab_index);
    apply_js_host_mutations(tab_index);
    connect_pending_ws(tab_index);
    if drain_js_navigation_for_tab(tab_index) {
        return;
    }
    if let Some(fired) = fired {
        if let Some(tab) = state().tabs.get_mut(tab_index) {
            tab.timer_clock.complete(changed, fired);
        }
    }
    resume_viewport_after_js(tab_index);
    if changed {
        let base_url = if visual_only {
            None
        } else {
            let st = state();
            st.tabs
                .get(tab_index)
                .and_then(|tab| tab.current_url.clone())
        };
        if let Some(base_url) = base_url {
            let rasterized_svg = {
                let st = state();
                tab_index < st.tabs.len()
                    && resources::queue_inline_svgs(
                        &st.tabs[tab_index].webview,
                        &base_url,
                        tab_index,
                    )
            };
            if rasterized_svg {
                request_layout_refresh(tab_index);
            }
            {
                let st = state();
                if tab_index < st.tabs.len() {
                    let tab = &mut st.tabs[tab_index];
                    let added = resources::queue_stylesheets(tab, &base_url, tab_index);
                    tab.load_state.on_stylesheets_added(added);
                    resources::queue_images(&base_url, tab_index, false);
                }
            }
            queue_iframe_snapshots_for_tab(tab_index);
            pump_deferred_images_for_tab(tab_index);
        }
        ensure_anim_timer();
    }
    schedule_js_runtime_timer();
}

pub(crate) fn next_js_timer_tab(now: u32) -> Option<(usize, i64)> {
    let st = state();
    let mut best: Option<(usize, i64)> = None;
    let mut scripts_ready = false;
    let network_idle = !net_worker::has_pending_activity() && !net_worker::result_mailboxes_pending();
    for (index, tab) in st.tabs.iter_mut().enumerate() {
        // The old DOM remains visible until the response arrives. Do not
        // hand it to a timer job tagged with the incoming page's generation.
        if tab.js_worker_busy || tab.webview.printing() || matches!(tab.load_state.phase, PageLoadPhase::FetchingDocument) {
            continue;
        }
        // Timers of the page and busy frames in it must not hold up scripts
        // of the document that could run now.
        if script_ready(tab) {
            scripts_ready = true;
            continue;
        }
        // The script worker owns the document during execution. Deliver
        // stylesheet events only once the originating tab has its DOM back.
        tab.stylesheet_links.drain_ready(|id, href, loaded| {
            tab.webview.queue_stylesheet_event(id, href, loaded);
        });
        let Some(delay) = tab.webview.next_js_task_delay_ms() else {
            tab.timer_clock.reset();
            continue;
        };
        // A visible page can be busy without changing pixels on every
        // callback (task queues, promises, timers in embedded documents).
        // Throttle quiet background tabs only.
        let idle = index != st.active_tab && !tab.is_loading && network_idle
            && st.render_dirty.get(index) == Some(&RenderWork::None);
        let remaining = tab.timer_clock.remaining(now, delay, idle);
        if best.is_none_or(|(_, previous)| remaining < previous) {
            best = Some((index, remaining));
        }
    }
    if scripts_ready {
        schedule_script_pump();
    }
    best
}

/// Whether the next script of this document can run at once.
pub(crate) fn script_ready(tab: &tab::TabState) -> bool {
    (tab.ready_for_script_execution() && matches!(tab.next_script(), script_order::Next::Run(_)))
        || (matches!(tab.load_state.phase, PageLoadPhase::Interactive) && next_async_script(tab).is_some())
}

pub(crate) fn submit_js_timer_tick(tab_index: usize, now: u32) -> bool {
    let elapsed_ms;
    let generation;
    let js_state;
    {
        let st = state();
        if tab_index >= st.tabs.len() || st.tabs[tab_index].js_worker_busy {
            return false;
        }
        generation = st.tabs[tab_index].load_state.generation;
        let Some(state_value) = st.tabs[tab_index].webview.take_js_execution_state() else {
            return false;
        };
        elapsed_ms = st.tabs[tab_index].timer_clock.advance(now);
        st.tabs[tab_index].js_worker_busy = true;
        js_state = state_value;
    }
    let request = js_worker::JsWorkerRequest {
        cancelled: state().tabs[tab_index].load_state.cancelled.clone(),
        tab_index,
        job: js_worker::JsWorkerJob::Timer {
            delta_ms: elapsed_ms.max(1) as u64,
            callback_budget: JS_TIMER_CALLBACK_BUDGET,
        },
        state: js_state,
        generation,
    };
    match js_worker::submit(request) {
        Ok(()) => ensure_js_worker_poll_timer(),
        Err(request) => {
            crate::surf_log!("[surf] JS worker unavailable for timer job; running inline");
            run_js_worker_request_inline(request);
        }
    }
    true
}

pub(crate) fn schedule_js_runtime_timer() {
    let now = anyos_std::sys::uptime_ms();
    let Some((_, remaining)) = next_js_timer_tab(now) else {
        return;
    };
    let delay = remaining.max(1) as u32;
    let st = state();
    if st.js_runtime_timer != 0 {
        // A newly requested visible frame may preempt a background timer.
        let armed = st.js_runtime_due_ms.wrapping_sub(now) as i32;
        if armed <= delay as i32 {
            return;
        }
        defer_kill_timer(st.js_runtime_timer);
    }
    let due = now.wrapping_add(delay);
    st.js_runtime_due_ms = due;
    st.js_runtime_timer = ui_lib::set_timer(delay, move || {
        {
            let st = state();
            if st.js_runtime_due_ms != due || st.js_runtime_timer == 0 {
                return;
            }
            let timer_id = st.js_runtime_timer;
            st.js_runtime_timer = 0;
            defer_kill_timer(timer_id);
        }
        let now = anyos_std::sys::uptime_ms();
        let Some((index, remaining)) = next_js_timer_tab(now) else { return };
        if remaining > 0 || !submit_js_timer_tick(index, now) {
            schedule_js_runtime_timer();
        }
    });
}

pub(crate) fn handle_js_worker_results_ready() {
    let had_results = process_js_worker_results();
    if had_results {
        schedule_js_runtime_timer();
    }
    ensure_js_worker_poll_timer();
}

pub(crate) fn process_js_worker_results() -> bool {
    let results = js_worker::drain_results();
    if results.is_empty() {
        // Cancellation drops the detached document on the worker. A new
        // script pump may have yielded to it without a result to drain.
        if !js_worker::has_pending_activity() && any_script_work_pending() {
            schedule_script_pump();
        }
        return false;
    }
    if option_env!("SURF_TRACE_WORKERS").is_some() {
        crate::surf_log!("[surf] drained {} JS worker result(s)", results.len());
    }
    for mut result in results {
        // Closing a preceding tab shifts the surviving document's index.
        // Navigation generations are unique across tabs.
        let Some(index) = state()
            .tabs
            .iter()
            .position(|tab| tab.load_state.generation_matches(result.generation))
        else {
            continue;
        };
        result.tab_index = index;
        finish_script_slot(result);
    }
    // A one-shot script tick can coincide with a running timer job. At
    // that point no tab owning the detached JS state is eligible. Retry
    // after *every* handoff, including a timer or another tab finishing.
    schedule_script_pump();
    true
}

pub(crate) fn js_worker_work_pending() -> bool {
    let st = state();
    st.tabs.iter().any(|tab| tab.js_worker_busy) || js_worker::has_pending_activity()
}

pub(crate) fn start_js_worker_poll_timer() {
    let st = state();
    if st.js_worker_poll_timer != 0 {
        return;
    }
    st.js_worker_poll_timer = ui_lib::set_timer(JS_WORKER_POLL_INTERVAL_MS, || {
        devtools::poll_debugger();
        js_worker::watch();
        let had_results = process_js_worker_results();
        if had_results {
            schedule_js_runtime_timer();
        }
        if js_worker_work_pending() {
            return;
        }
        let st = state();
        if st.js_worker_poll_timer != 0 {
            defer_kill_timer(st.js_worker_poll_timer);
            st.js_worker_poll_timer = 0;
        }
    });
}

pub(crate) fn ensure_js_worker_poll_timer() {
    if js_worker_work_pending() {
        start_js_worker_poll_timer();
    }
}

pub(crate) fn run_js_worker_request_inline(mut req: js_worker::JsWorkerRequest) {
    let start_ms = anyos_std::sys::uptime_ms();
    let kind = match req.job {
        js_worker::JsWorkerJob::Script {
            debug: _,
            slot,
            label,
            script_label,
            script,
        } => {
            req.state.execute_script_at(Some(slot), script);
            js_worker::JsWorkerResultKind::Script {
                slot,
                label,
                script_label,
            }
        }
        js_worker::JsWorkerJob::EventSource { id, notices } => {
            js_worker::run_event_source_job(&mut req.state, id, notices, &req.cancelled);
            js_worker::JsWorkerResultKind::Stream
        }
        js_worker::JsWorkerJob::WebSocket { id, events } => {
            js_worker::run_web_socket_job(&mut req.state, id, events, &req.cancelled);
            js_worker::JsWorkerResultKind::Stream
        }
        js_worker::JsWorkerJob::Timer {
            delta_ms,
            callback_budget,
        } => {
            let fired = req.state.run_timers_with_budget(delta_ms, callback_budget);
            js_worker::JsWorkerResultKind::Timer { fired }
        }
    };
    let exec_ms = anyos_std::sys::uptime_ms().wrapping_sub(start_ms);
    finish_script_slot(js_worker::JsWorkerResult {
        tab_index: req.tab_index,
        kind,
        state: req.state,
        exec_ms,
        generation: req.generation,
    });
}

pub(crate) fn execute_buffered_async_scripts(tab_index: usize) {
    schedule_script_pump_for_tab(tab_index);
}

pub(crate) fn log_main_phase_elapsed(label: &str, start_ms: u32) {
    let elapsed_ms = anyos_std::sys::uptime_ms().wrapping_sub(start_ms);
    if elapsed_ms >= 8 {
        crate::surf_log!("[surf-perf] {} ui_ms={}", label, elapsed_ms);
    }
}

/// Whether scripts of this kind have not run yet. Those of the document count
/// from the start, async ones when they have arrived.
pub(crate) fn tab_has_pending_script_kind(tab_index: usize, async_scripts: bool) -> bool {
    let Some(tab) = state().tabs.get(tab_index) else { return false };
    if async_scripts {
        next_async_script(tab).is_some()
    } else {
        tab.next_script() != script_order::Next::Finished
    }
}

pub(crate) fn next_async_script(tab: &tab::TabState) -> Option<usize> {
    tab.pending_scripts.iter().zip(&tab.pending_script_modes)
        .position(|(text, mode)| text.is_some() && matches!(mode, libwebview::js::ScriptMode::Async))
}

pub(crate) fn take_next_pending_script(tab_index: usize, async_scripts: bool) -> Option<(usize, String)> {
    let tab = state().tabs.get_mut(tab_index)?;
    let slot = match async_scripts {
        true => next_async_script(tab)?,
        false => match tab.next_script() {
            script_order::Next::Run(slot) => slot,
            _ => return None,
        },
    };
    Some((slot, tab.pending_scripts[slot].take()?))
}

/// Nothing is left to wait for in a document without script elements, but its
/// `<body onload>` has not been told.
pub(crate) fn loads_without_scripts(tab_index: usize) -> bool {
    let st = state();
    let tab = &mut st.tabs[tab_index];
    st.config.js_enabled
        && tab.pending_scripts.is_empty()
        && tab.ready_for_script_execution()
        && tab.webview.js_runtime().is_loading()
}

pub(crate) fn script_work_pending_for_tab(tab_index: usize) -> bool {
    let st = state();
    if tab_index >= st.tabs.len() {
        return false;
    }
    if st.tabs[tab_index].js_worker_busy || st.tabs[tab_index].webview.printing() {
        return false;
    }
    if loads_without_scripts(tab_index) {
        return true;
    }
    if st.tabs[tab_index].ready_for_script_execution()
        && tab_has_pending_script_kind(tab_index, false)
    {
        return true;
    }
    matches!(
        st.tabs[tab_index].load_state.phase,
        PageLoadPhase::Interactive
    ) && tab_has_pending_script_kind(tab_index, true)
}

pub(crate) fn any_script_work_pending() -> bool {
    let st = state();
    for tab_index in 0..st.tabs.len() {
        if script_work_pending_for_tab(tab_index) {
            return true;
        }
    }
    false
}

pub(crate) fn schedule_script_pump_for_tab(tab_index: usize) {
    let st = state();
    if tab_index >= st.tabs.len() || st.script_pump_timer != 0 {
        return;
    }
    if !script_work_pending_for_tab(tab_index) {
        return;
    }
    st.script_pump_timer = ui_lib::set_timer(script_pump_delay_ms(), pump_script_tick);
}

pub(crate) fn schedule_script_pump() {
    let st = state();
    if st.script_pump_timer != 0 || !any_script_work_pending() {
        return;
    }
    st.script_pump_timer = ui_lib::set_timer(script_pump_delay_ms(), pump_script_tick);
}

pub(crate) fn next_script_tab() -> Option<usize> {
    let st = state();
    if st.active_tab < st.tabs.len() && script_work_pending_for_tab(st.active_tab) {
        return Some(st.active_tab);
    }
    for tab_index in 0..st.tabs.len() {
        if script_work_pending_for_tab(tab_index) {
            return Some(tab_index);
        }
    }
    None
}

pub(crate) fn finish_blocking_scripts_for_tab(tab_index: usize) {
    let st = state();
    if tab_index >= st.tabs.len()
        || st.tabs[tab_index].js_worker_busy
        || tab_has_pending_script_kind(tab_index, false)
    {
        return;
    }
    if !matches!(
        st.tabs[tab_index].load_state.phase,
        PageLoadPhase::Interactive
    ) {
        st.tabs[tab_index].load_state.mark_interactive();
        log_tab_load_state(tab_index, "mark_interactive_after_blocking_scripts");
        pump_deferred_images_for_tab(tab_index);
        flush_deferred_resize_if_ready();
    }
    if st.config.js_enabled
        && !st.tabs[tab_index].pending_scripts.is_empty()
        && st.tabs[tab_index].ready_for_script_execution()
    {
        let complete = !tab_has_pending_script_kind(tab_index, true)
            && st.tabs[tab_index].load_state.pending_async_count == 0;
        let runtime = st.tabs[tab_index].webview.js_runtime();
        runtime.queue_document_ready();
        if complete {
            runtime.queue_window_load();
            let tab = &mut st.tabs[tab_index];
            let address = tab.current_url.as_ref().map(ui::format_url).unwrap_or_default();
            if let Some((_, fragment)) = address.split_once('#').filter(|_| !tab.places.revisited()) {
                tab.webview.follow_fragment(fragment);
                ensure_anim_timer();
            }
        }
        schedule_js_runtime_timer();
    } else if loads_without_scripts(tab_index) {
        st.tabs[tab_index].webview.js_runtime().queue_window_load();
        schedule_js_runtime_timer();
    }
    schedule_script_pump_for_tab(tab_index);
}

pub(crate) fn pump_script_tick() {
    {
        let st = state();
        let timer_id = st.script_pump_timer;
        st.script_pump_timer = 0;
        defer_kill_timer(timer_id);
    }

    if scroll_interaction_hot() {
        state().scroll_render_pending = true;
        ensure_anim_timer();
        schedule_script_pump();
        return;
    }

    if net_worker::result_mailboxes_pending() {
        let results = drain_results_from_mailboxes();
        if !results.is_empty() {
            crate::surf_log!(
                "[surf] script-pump yielding to {} queued network result(s)",
                results.len()
            );
            process_fetched_results(results);
        }
        if any_script_work_pending() {
            schedule_script_pump();
        }
        return;
    }

    if js_worker::has_pending_activity() {
        // Its result starts the next script. Make sure someone fetches it.
        start_js_worker_poll_timer();
        return;
    }

    let Some(tab_index) = next_script_tab() else {
        return;
    };

    let ran = {
        let st = state();
        if tab_index >= st.tabs.len() {
            false
        } else if st.tabs[tab_index].ready_for_script_execution()
            && tab_has_pending_script_kind(tab_index, false)
        {
            flush_pending_render_before_scripts(tab_index);
            if let Some((slot, script)) = take_next_pending_script(tab_index, false) {
                execute_script_slot(tab_index, slot, script, "blocking/defer");
                true
            } else {
                false
            }
        } else if matches!(
            st.tabs[tab_index].load_state.phase,
            PageLoadPhase::Interactive
        ) && tab_has_pending_script_kind(tab_index, true)
        {
            if let Some((slot, script)) = take_next_pending_script(tab_index, true) {
                crate::surf_log!("[surf] async script [{}] released after script gate", slot);
                execute_script_slot(tab_index, slot, script, "async");
                true
            } else {
                false
            }
        } else {
            false
        }
    };

    finish_blocking_scripts_for_tab(tab_index);

    if ran && any_script_work_pending() {
        schedule_script_pump();
    }
}
