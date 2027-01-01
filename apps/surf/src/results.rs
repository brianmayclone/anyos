// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! What the network workers deliver, in the order that shows a page soonest.

mod images;
mod page;
mod scripts;
mod styles;

use super::*;
use images::handle_image_done;
use page::{handle_nav_done, handle_nav_error};
use scripts::{handle_module_script_done, handle_script_done};
use scripts::{queue_module_dependencies, queue_modulepreload_dependencies, static_imports};
pub(crate) use scripts::{
    execute_pending_scripts, module_import_wrapper, module_source_aliases, module_url_key,
    register_module_source_aliases,
};
use styles::{handle_css_done, handle_font_done};

const IMAGE_RESULTS_PER_TAB_BATCH: usize = 16;
const MIN_IMAGE_RESULTS_PER_UI_POLL: usize = 4;
const IMAGE_BURST_MIN_GRACE_MS: u32 = 48;
const MAX_RESULTS_PER_UI_POLL: usize = 24;
const RESULT_PROCESS_BUDGET_MS: u32 = 10;

pub(crate) fn drain_results_from_mailboxes() -> Vec<net_worker::FetchResult> {
    let st = state();
    let mut all_results = Vec::new();
    for tab_index in 0..st.tabs.len() {
        let mut tab_results = net_worker::drain_results_for_tab(tab_index);
        if !tab_results.is_empty() {
            crate::surf_log!(
                "[surf] drained {} result(s) from tab mailbox {}",
                tab_results.len(),
                tab_index
            );
            all_results.append(&mut tab_results);
        }
    }
    if !all_results.is_empty() {
        memory::relieve();
    }
    all_results
}

pub(crate) fn handle_net_worker_results_ready() {
    if scroll_interaction_hot() {
        // The poll timer delivers them once the page rests.
        ensure_net_poll_timer();
        return;
    }
    let results = drain_results_from_mailboxes();
    if !results.is_empty() {
        process_fetched_results(results);
    }
}

fn is_frame(result: &net_worker::FetchResult) -> bool {
    matches!(result, net_worker::FetchResult::FrameFile { .. }
        | net_worker::FetchResult::IframeSnapshotDone { .. })
}

/// Dispatch completed fetch results to their handlers.
///
/// Image and font results usually set per-tab dirty flags instead of triggering
/// immediate relayouts. CSS is applied more strictly: Surf now waits for the
/// stylesheet chain to finish and flushes layout before running blocking scripts.
pub(crate) fn process_fetched_results(results: Vec<net_worker::FetchResult>) {
    let mut batches: Vec<(usize, Vec<net_worker::FetchResult>)> = Vec::new();
    let mut nav_count = 0usize;
    let mut css_count = 0usize;
    let mut image_count = 0usize;
    let mut iframe_count = 0usize;
    let mut font_count = 0usize;
    let mut script_count = 0usize;
    let mut module_count = 0usize;
    for result in results {
        match result {
            net_worker::FetchResult::NavDone { .. } | net_worker::FetchResult::NavError { .. } => {
                nav_count += 1;
            }
            net_worker::FetchResult::CssDone { .. } => css_count += 1,
            net_worker::FetchResult::FrameFile { .. }
            | net_worker::FetchResult::VideoDone { .. }
            | net_worker::FetchResult::ImageDone { .. } => image_count += 1,
            net_worker::FetchResult::IframeSnapshotDone { .. } => iframe_count += 1,
            net_worker::FetchResult::FontDone { .. } => font_count += 1,
            net_worker::FetchResult::ScriptDone { .. } => script_count += 1,
            net_worker::FetchResult::ModuleScriptDone { .. } => module_count += 1,
        }
        let tab_index = result.tab_index();
        if let Some((_, batch)) = batches.iter_mut().find(|(idx, _)| *idx == tab_index) {
            batch.push(result);
        } else {
            batches.push((tab_index, vec![result]));
        }
    }
    crate::surf_log!(
        "[surf] drain_results: total={} nav={} css={} image={} iframe={} font={} script={} module={}",
        nav_count + css_count + image_count + iframe_count + font_count + script_count + module_count,
        nav_count,
        css_count,
        image_count,
        iframe_count,
        font_count,
        script_count,
        module_count
    );

    for (tab_index, batch) in batches {
        let mut nav_results = Vec::new();
        let mut css_results = Vec::new();
        let mut script_results = Vec::new();
        let mut font_results = Vec::new();
        let mut images = Vec::new();
        // Set frames aside before the image budget can wake us again for
        // the same overflow while a script still owns the document.
        let mut frames = Vec::new();
        let Some(tab) = state().tabs.get(tab_index) else { continue };
        let busy = tab.js_worker_busy;
        for result in batch {
            if busy && is_frame(&result) {
                frames.push(result);
                continue;
            }
            match result {
                net_worker::FetchResult::NavDone { .. }
                | net_worker::FetchResult::NavError { .. } => nav_results.push(result),
                net_worker::FetchResult::CssDone { .. } => css_results.push(result),
                net_worker::FetchResult::ScriptDone { .. }
                | net_worker::FetchResult::ModuleScriptDone { .. } => script_results.push(result),
                net_worker::FetchResult::FontDone { .. } => font_results.push(result),
                net_worker::FetchResult::FrameFile { .. }
                | net_worker::FetchResult::VideoDone { .. }
                | net_worker::FetchResult::ImageDone { .. }
                | net_worker::FetchResult::IframeSnapshotDone { .. } => images.push(result),
            }
        }
        crate::surf_log!(
            "[surf] tab {} result batch: nav={} css={} script={} font={} image_or_iframe={}",
            tab_index,
            nav_results.len(),
            css_results.len(),
            script_results.len(),
            font_results.len(),
            images.len()
        );
        images.sort_by_key(|result| match result {
            net_worker::FetchResult::ImageDone { priority, .. } => match priority {
                net_worker::ImagePriority::Viewport => 0usize,
                net_worker::ImagePriority::Deferred => 1usize,
            },
            net_worker::FetchResult::IframeSnapshotDone { .. } => 0usize,
            _ => 0usize,
        });

        let deferred_images = if images.len() > IMAGE_RESULTS_PER_TAB_BATCH {
            images.split_off(IMAGE_RESULTS_PER_TAB_BATCH)
        } else {
            Vec::new()
        };

        if !deferred_images.is_empty() {
            crate::surf_log!(
                "[surf] deferring {} image result(s) for tab {} to keep UI responsive",
                deferred_images.len(),
                tab_index
            );
            net_worker::put_results_back(deferred_images);
        }

        let mut urgent = nav_results;
        urgent.extend(css_results);
        urgent.extend(font_results);
        urgent.extend(images);
        // Script execution can block the UI thread for a long time on heavy
        // pages. Apply visual resources first so their DevTools timing and
        // rendering are not stuck behind synchronous JS work.
        urgent.extend(script_results);

        let batch_start_ms = anyos_std::sys::uptime_ms();
        let mut processed = 0usize;
        let image_only_batch = urgent.iter().all(|result| {
            matches!(
                result,
                net_worker::FetchResult::ImageDone { .. }
                    | net_worker::FetchResult::IframeSnapshotDone { .. }
            )
        });
        while !urgent.is_empty() {
            let result = urgent.remove(0);
            if is_frame(&result) {
                let Some(tab) = state().tabs.get(tab_index) else { continue };
                if !tab.load_state.generation_matches(result.page()) {
                    continue;
                }
                // A preceding result in this batch may have started a script.
                if tab.js_worker_busy {
                    frames.push(result);
                    continue;
                }
            }
            process_single_fetch_result(result);
            processed += 1;
            let elapsed = anyos_std::sys::uptime_ms().wrapping_sub(batch_start_ms);
            let budget_exhausted =
                processed >= MAX_RESULTS_PER_UI_POLL || elapsed >= RESULT_PROCESS_BUDGET_MS;
            let keep_image_burst_moving = image_only_batch
                && processed < MIN_IMAGE_RESULTS_PER_UI_POLL
                && elapsed < IMAGE_BURST_MIN_GRACE_MS;
            if budget_exhausted && !keep_image_burst_moving {
                if !urgent.is_empty() {
                    crate::surf_log!(
                        "[surf] requeue {} result(s) for tab {} after ui budget processed={} elapsed={}ms",
                        urgent.len(),
                        tab_index,
                        processed,
                        elapsed
                    );
                    net_worker::put_results_back(urgent);
                    ensure_net_poll_timer();
                }
                break;
            }
        }
        if !frames.is_empty() {
            net_worker::defer_results(frames);
            ensure_net_poll_timer();
        }
    }
}

pub(crate) fn record_resource_completion(
    tab_index: usize,
    url: &http::Url,
    size: u64,
    timing: Option<http::RequestTiming>,
    from_cache: bool,
) {
    if let Some(timing) = timing {
        if from_cache {
            devtools::record_request_cached_with_timing(tab_index, &url.host, &url.path, size, timing);
        } else {
            devtools::record_request_done_with_timing(tab_index, &url.host, &url.path, timing.response_status as u32, size, timing);
        }
    } else {
        devtools::record_request_done(tab_index, &url.host, &url.path, 0, size);
    }
}

pub(crate) fn process_single_fetch_result(result: net_worker::FetchResult) {
    match result {
        net_worker::FetchResult::NavDone {
            tab_index,
            response,
            url,
            cookies,
            generation,
        } => {
            devtools::record_request_done_with_timing(
                tab_index,
                &url.host,
                &url.path,
                response.status as u32,
                response.body.len() as u64,
                response.timing,
            );
            let start_ms = anyos_std::sys::uptime_ms();
            handle_nav_done(tab_index, response, url, cookies, generation);
            log_main_phase_elapsed("handle_nav_done", start_ms);
        }
        net_worker::FetchResult::NavError {
            tab_index,
            error_msg,
            unknown_host,
            not_opened,
            generation,
        } => {
            devtools::record_request_done_by_kind(tab_index, "html", 0, 0);
            let start_ms = anyos_std::sys::uptime_ms();
            handle_nav_error(tab_index, error_msg, unknown_host, not_opened, generation);
            log_main_phase_elapsed("handle_nav_error", start_ms);
        }
        net_worker::FetchResult::CssDone {
            link_serial,
            source_order,
            tab_index,
            href,
            url,
            body,
            headers,
            parsed,
            timing,
            from_cache,
            generation,
        } => {
            record_resource_completion(tab_index, &url, body.len() as u64, timing, from_cache);
            let start_ms = anyos_std::sys::uptime_ms();
            handle_css_done(tab_index, href, body, headers, parsed, generation, source_order, link_serial);
            schedule_js_runtime_timer();
            log_main_phase_elapsed("handle_css_done", start_ms);
        }
        net_worker::FetchResult::ImageDone {
            tab_index,
            src,
            url,
            body,
            encoded_len,
            headers,
            decoded_raster,
            priority,
            from_deferred,
            timing,
            from_cache,
            generation,
        } => {
            record_resource_completion(tab_index, &url, encoded_len as u64, timing, from_cache);
            let start_ms = anyos_std::sys::uptime_ms();
            let needs_layout = handle_image_done(
                tab_index,
                src,
                url,
                encoded_len,
                body,
                headers,
                decoded_raster,
                priority,
                from_deferred,
                generation,
            );
            log_main_phase_elapsed("handle_image_done", start_ms);
            if needs_layout {
                request_layout_refresh(tab_index);
            } else {
                request_image_refresh(tab_index);
            }
        }
        net_worker::FetchResult::FrameFile { tab_index, node_id, revision, src, response, post, .. } => {
            crate::surf_log!("[surf] received FrameFile: tab={} node={} revision={}", tab_index, node_id, revision);
            let tab = &state().tabs[tab_index];
            if tab.accepts_frame_response(node_id, revision, &src)
                && tab.webview.dom().is_some_and(|dom| libwebview::sandbox::saves_files(dom, node_id))
            {
                downloads::from_response(response, post);
            }
        }
        net_worker::FetchResult::VideoDone { tab_index, node_id, src, url, response, generation } => {
            let (status, size) = response.as_ref().map_or((0, 0), |r| (r.status as u32, r.body.len() as u64));
            devtools::record_request_done(tab_index, &url.host, &url.path, status, size);
            media::received(tab_index, generation, node_id, &src, response);
        }
        net_worker::FetchResult::IframeSnapshotDone {
            revision,
            tab_index,
            within,
            node_id,
            src,
            url,
            body_len,
            child_frame,
            pixels,
            render_width,
            render_height,
            stylesheet_count,
            script_count,
            render_ms,
            width: _requested_width,
            height: _requested_height,
            timing,
            from_cache,
            generation,
        } => {
            record_resource_completion(tab_index, &url, body_len as u64, timing, from_cache);
            crate::surf_log!(
                "[surf] received IframeSnapshotDone: tab={} node={} src={} bytes={} css={} scripts={} pixels={} render_ms={} gen={}",
                tab_index,
                node_id,
                src,
                body_len,
                stylesheet_count,
                script_count,
                pixels.len(),
                render_ms,
                generation
            );
            if !within.is_empty() {
                let requested = ui::format_url(&url);
                if !pixels.is_empty() && state().tabs[tab_index].webview.complete_embedded_frame(
                    &within, node_id, &src, &requested, pixels, (render_width, render_height), child_frame,
                ) {
                    crate::surf_log!("[surf] completed embedded frame tab={} within={:?} node={}", tab_index, within, node_id);
                    schedule_js_runtime_timer();
                    request_image_refresh(tab_index);
                }
                return;
            }
            let start_ms = anyos_std::sys::uptime_ms();
            if !state().tabs[tab_index].accepts_frame_response(node_id, revision, &src) {
                return;
            }
            let changed = resources::add_iframe_snapshot_pixels(
                tab_index,
                node_id,
                pixels,
                render_width,
                render_height,
                generation,
            );
            log_main_phase_elapsed("handle_iframe_snapshot_done", start_ms);
            if changed {
                if let Some(frame) = child_frame {
                    let requested = ui::format_url(&url);
                    if state().tabs[tab_index].webview.complete_frame_navigation(node_id, &src, &requested, frame) {
                        crate::surf_log!("[surf] completed frame navigation tab={} node={}", tab_index, node_id);
                        schedule_js_runtime_timer();
                    }
                }
                request_image_refresh(tab_index);
            }
        }
        net_worker::FetchResult::FontDone {
            tab_index,
            family,
            weight,
            italic,
            url,
            body,
            display,
            timing,
            from_cache,
            generation,
        } => {
            record_resource_completion(tab_index, &url, body.len() as u64, timing, from_cache);
            let start_ms = anyos_std::sys::uptime_ms();
            let needs_layout =
                handle_font_done(tab_index, family, weight, italic, body, display, generation);
            log_main_phase_elapsed("handle_font_done", start_ms);
            if needs_layout {
                request_render(tab_index, RenderWork::Layout, RenderSchedule::Debounced);
            }
        }
        net_worker::FetchResult::ScriptDone {
            tab_index,
            slot,
            url,
            body,
            headers,
            timing,
            from_cache,
            generation,
        } => {
            record_resource_completion(tab_index, &url, body.len() as u64, timing, from_cache);
            crate::surf_log!(
                "[surf] received ScriptDone: tab={} slot={} bytes={} gen={}",
                tab_index,
                slot,
                body.len(),
                generation
            );
            let start_ms = anyos_std::sys::uptime_ms();
            handle_script_done(tab_index, slot, url, body, headers, generation);
            log_main_phase_elapsed("handle_script_done", start_ms);
        }
        net_worker::FetchResult::ModuleScriptDone {
            tab_index,
            specifier,
            url,
            body,
            headers,
            timing,
            from_cache,
            generation,
        } => {
            record_resource_completion(tab_index, &url, body.len() as u64, timing, from_cache);
            crate::surf_log!(
                "[surf] received ModuleScriptDone: tab={} specifier={} bytes={} gen={}",
                tab_index,
                specifier,
                body.len(),
                generation
            );
            let start_ms = anyos_std::sys::uptime_ms();
            handle_module_script_done(tab_index, specifier, url, body, headers, generation);
            log_main_phase_elapsed("handle_module_script_done", start_ms);
        }
    }
}
