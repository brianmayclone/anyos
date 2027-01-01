// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! libanyui C-ABI callbacks and form-encoding utilities for the Surf browser.
//!
//! These callbacks are registered with `WebView::set_link_callback` and
//! `WebView::set_submit_callback` and are invoked by the UI toolkit when the
//! user interacts with rendered page controls.

use alloc::string::String;
use alloc::vec::Vec;

use crate::pointer::{Action, CanvasInput};

pub(crate) fn leave_page(index: usize) {
    if let Some(tab) = crate::state().tabs.get_mut(index) {
        // Drop any deferred field Tab even if we switch back before JS returns.
        tab.pending_keys.retain(|event| matches!(event,
            crate::keyboard::PageInput::Control(_, _, libwebview::ControlInput::Text | libwebview::ControlInput::Blur, _)));
        tab.webview.cancel_space_press();
        tab.pending_pointer.leave_page();
        drain_pointer(index);
    }
}

pub(crate) fn drain_pointer(index: usize) {
    // Keep the queue allocated across pointer moves. Re-check the tab on
    // every iteration because a click can navigate, start JS, or switch tabs.
    // Navigation clears pending events before publishing the new document.
    loop {
        let st = crate::state();
        let Some(tab) = st.tabs.get_mut(index) else { return };
        if st.active_tab != index {
            tab.pending_pointer.leave_page();
        }
        if tab.js_worker_busy {
            return;
        }
        let prefix = tab.pending_pointer.take_key_prefix();
        if prefix > 0 {
            crate::keyboard::drain_prefix(index, prefix);
            continue;
        }
        let Some(input) = tab.pending_pointer.pop_front() else { return };
        let (x, y, scroll) = input.point;
        let scroll = tab.webview.scroll_since(scroll, input.mark);
        if input.action == Action::Cancel {
            tab.webview.cancel_primary_pointer(x, y, scroll);
            crate::ensure_anim_timer();
        } else if let Action::Button(buttons) = input.action {
            if buttons != 0 { tab.webview.cancel_space_press(); }
            let activate = tab.webview.primary_pointer_target(x, y, scroll, buttons, input.time);
            crate::ensure_anim_timer();
            if let Some(target) = activate {
                handle_page_click(input.ctrl_id, Some(((x, y, scroll), target)));
            }
        } else if tab.webview.handle_mouse_move_at_viewport(x, y, scroll) {
            crate::ensure_anim_timer();
        }
    }
}

/// A canvas reports EVENT_CLICK on both mouse-down and release. Synthesize
/// one DOM activation from its down/up pair. Native controls use EVENT_CLICK.
pub(crate) extern "C" fn on_link_click(ctrl_id: u32, _event_type: u32, _userdata: u64) {
    use libanyui_client as ui;
    if _event_type == ui::EVENT_SCROLL {
        let st = crate::state();
        let tab = &mut st.tabs[st.active_tab];
        if let Some((x, y, scroll)) = tab.webview.canvas_viewport_point(ctrl_id) {
            let pixels = ui::Canvas::wheel_delta(ctrl_id).saturating_mul(-60);
            if tab.webview.scroll_overflow_at(x, y + scroll, pixels) {
                crate::ensure_anim_timer();
            }
        }
        return;
    }
    if matches!(_event_type, ui::EVENT_BLUR | ui::EVENT_MOUSE_MOVE | ui::EVENT_MOUSE_DOWN | ui::EVENT_MOUSE_UP | ui::EVENT_CLICK) {
        let st = crate::state();
        let index = st.active_tab;
        let tab = &mut st.tabs[index];
        if _event_type == ui::EVENT_BLUR {
            tab.webview.cancel_space_press();
            if tab.js_worker_busy && tab.pending_keys.len() < 256 {
                tab.pending_keys.push(crate::keyboard::PageInput::CancelSpace);
            }
        }
        let sample = tab.webview.canvas_viewport_pointer(ctrl_id);
        if _event_type == ui::EVENT_BLUR || (_event_type == ui::EVENT_MOUSE_UP && sample.is_none()) {
            if tab.pending_pointer.cancel_for(ctrl_id) {
                drain_pointer(index);
                return;
            }
        } else if let Some((point, mask)) = sample {
            let action = match _event_type {
                ui::EVENT_CLICK => return,
                ui::EVENT_MOUSE_DOWN if mask != 0 => Action::Button(mask),
                ui::EVENT_MOUSE_DOWN => Action::Cancel,
                ui::EVENT_MOUSE_UP => Action::Button(0),
                _ => Action::Move,
            };
            let input = CanvasInput {
                ctrl_id, point, action,
                keys_before: if _event_type == ui::EVENT_MOUSE_DOWN { tab.pending_keys.len() } else { 0 },
                time: anyos_std::sys::uptime_ms(),
                mark: tab.webview.scroll_mark(),
            };
            tab.pending_pointer.enqueue(input);
            drain_pointer(index);
            return;
        }
    }
    match _event_type {
        libanyui_client::EVENT_KEY | libanyui_client::EVENT_KEY_UP => {
            crate::keyboard::receive(ctrl_id, _event_type == libanyui_client::EVENT_KEY);
            return;
        }
        libanyui_client::EVENT_MOUSE_MOVE => {
            let st = crate::state();
            let tab = &mut st.tabs[st.active_tab];
            if tab.webview.handle_mouse_move_for_control(ctrl_id) {
                crate::ensure_anim_timer();
            }
            return;
        }
        libanyui_client::EVENT_MOUSE_DOWN => {
            let st = crate::state();
            let tab = &mut st.tabs[st.active_tab];
            let active = tab.webview.node_id_for_control(ctrl_id);
            if tab.webview.set_active_node(active) | tab.webview.set_hovered_node(active) {
                crate::ensure_anim_timer();
            }
            return;
        }
        libanyui_client::EVENT_MOUSE_ENTER => {
            let st = crate::state();
            let tab = &mut st.tabs[st.active_tab];
            if tab.webview.handle_mouse_move_for_control(ctrl_id) {
                crate::ensure_anim_timer();
            }
            return;
        }
        libanyui_client::EVENT_MOUSE_UP => {
            let st = crate::state();
            let tab = &mut st.tabs[st.active_tab];
            let hovered = tab.webview.node_id_for_control(ctrl_id);
            if tab.webview.set_active_node(None) | tab.webview.set_hovered_node(hovered) {
                crate::ensure_anim_timer();
            }
            return;
        }
        libanyui_client::EVENT_FOCUS => {
            let st = crate::state();
            let tab = &mut st.tabs[st.active_tab];
            let control_node = tab.webview.node_id_for_control(ctrl_id);
            let focused = control_node;
            if tab.webview.set_focused_node(focused, true) {
                crate::ensure_anim_timer();
            }
            return;
        }
        libanyui_client::EVENT_BLUR => {
            let st = crate::state();
            let tab = &mut st.tabs[st.active_tab];
            if tab.webview.set_focused_node(None, false) {
                crate::ensure_anim_timer();
            }
            return;
        }
        libanyui_client::EVENT_MOUSE_LEAVE => {
            let st = crate::state();
            let tab = &mut st.tabs[st.active_tab];
            tab.webview.mouse_left();
            crate::ensure_anim_timer();
            return;
        }
        _ => {}
    }

    if _event_type != libanyui_client::EVENT_CLICK {
        return;
    }
    handle_page_click(ctrl_id, None);
}

fn handle_page_click(ctrl_id: u32, canvas: Option<((i32, i32, i32), usize)>) {
    let point = canvas.map(|(point, _)| point);
    let st = crate::state();
    let tab = &mut st.tabs[st.active_tab];
    // DevTools element-picker mode: route the click to the inspector instead
    // of the page's normal link/submit handling.
    if st.devtools.picker_active {
        let picked = match point {
            Some((x, y, scroll)) => tab.webview.hit_test_node_viewport(x, y, scroll),
            None => tab.webview.hit_test_node_canvas(ctrl_id),
        };
        if let Some(node_id) = picked {
            crate::devtools::select_dom_node(node_id);
        }
        return;
    }

    let tab_index = st.active_tab;
    st.tabs[tab_index].video_activation = Some(anyos_std::sys::uptime_ms());
    let view = &mut st.tabs[tab_index].webview;
    let (clicked_submit_node, allowed) = match canvas {
        Some(((x, y, scroll), target)) => (
            view.hit_test_submit_viewport(x, y, scroll),
            view.dispatch_click(Some(target), x, y, scroll),
        ),
        None => (
            view.submit_node_for_control(ctrl_id),
            view.dispatch_click_for_control(ctrl_id),
        ),
    };
    let navigated = process_dom_event_side_effects(tab_index);
    crate::queue_iframe_snapshots_for_tab(tab_index);
    crate::ensure_anim_timer();
    if !allowed || navigated {
        return;
    }
    let tab = &mut st.tabs[tab_index];

    let hit = match point {
        Some((x, y, scroll)) => tab.webview.hit_test_node_viewport(x, y, scroll),
        None => tab.webview.hit_test_node_canvas(ctrl_id),
    };
    if let Some(id) = hit {
        if let Some(src) = tab.webview.video_controls_source(id).map(String::from) {
            crate::media::play_embedded(tab_index, id, src);
            return;
        }
    }

    // A link can ask for a file instead of a page.
    let wish = canvas.map(|(_, target)| target).or(hit).and_then(|id| tab.webview.link_download_for_node(id));

    // Try link hit first.
    let link = match canvas {
        Some((_, target)) => tab.webview.link_url_for_node(target),
        None => tab.webview.link_url_for(ctrl_id),
    };
    if let Some(link_url) = link {
        if wish.is_some_and(|wish| crate::downloads::from_page(tab, link_url, &wish)) {
            return;
        }
        let page = tab.base_url().filter(|base| base.scheme == "file");
        let file = page.and_then(|page| crate::local_address::path_of(&page.path, link_url));
        let resolved = if let Some(path) = file {
            alloc::format!("file://{path}")
        } else if link_url.starts_with("file://") {
            String::from(link_url)
        } else if let Some(base) = tab.base_url() {
            let resolved_url = crate::http::resolve_url(&base, link_url);
            crate::ui::format_url(&resolved_url)
        } else {
            String::from(link_url)
        };
        crate::tab::navigate(&resolved);
        return;
    }

    // Try submit button hit (canvas-based submit regions).
    if let Some(node_id) = clicked_submit_node {
        if !tab.webview.dispatch_submit_for_node(node_id) {
            process_dom_event_side_effects(tab_index);
            return;
        }
        if process_dom_event_side_effects(tab_index) {
            return;
        }
        submit_form(tab_index, node_id);
        return;
    }

    // Try reset button hit — resets all controls in the parent <form>.
    if tab.webview.is_reset_button(ctrl_id) {
        tab.webview.reset_form(ctrl_id);
        return;
    }

    if tab.webview.set_range_for_canvas(ctrl_id) {
        return;
    }

    if tab.webview.set_color_for_canvas(ctrl_id) {
        return;
    }

    // Try color input hit — open a simple color entry.
    // anyOS doesn't have a native color picker dialog, so we allow editing
    // the hex value directly in the text field (already a TextField control).
    // Nothing special to do here — just focus the text field.

    // Try focusing a form control (text field / textarea) at the click position.
    // Also handles <label for="id"> clicks (implicit and explicit association).
    tab.webview.focus_form_control_at_canvas(ctrl_id);
}

// ═══════════════════════════════════════════════════════════
// Form submit callback
// ═══════════════════════════════════════════════════════════

pub(crate) struct PendingSubmit {
    control: u32,
    node: usize,
    event_type: u32,
}

/// A native text field can receive Enter while a worker owns the document.
/// Replay through the normal key and submit handlers, including cancellation.
pub(crate) fn drain_submit(index: usize) {
    let st = crate::state();
    let Some(tab) = st.tabs.get_mut(index) else { return };
    if tab.js_worker_busy {
        return;
    }
    let Some(event) = tab.pending_submit.take() else { return };
    if st.active_tab == index
        && tab.webview.node_id_for_control(event.control) == Some(event.node)
    {
        on_form_submit(event.control, event.event_type, 0);
    }
}

/// Called by libanyui when the user clicks a form submit button.
///
/// Collects form fields, URL-encodes them, resolves the action URL, and
/// navigates with either GET (query string) or POST (request body).
pub(crate) extern "C" fn on_form_submit(ctrl_id: u32, _event_type: u32, _userdata: u64) {
    if crate::keyboard::receive_control(ctrl_id, _event_type) {
        return;
    }
    let st = crate::state();
    let tab_index = st.active_tab;

    let Some(tab) = st.tabs.get_mut(tab_index) else { return };
    if tab.js_worker_busy {
        // Coalesce repeated native activations. Navigation clears the slot
        // before another document can reuse either control or node IDs.
        if let Some(node) = tab.webview.node_id_for_control(ctrl_id) {
            tab.pending_submit.get_or_insert(PendingSubmit {
                control: ctrl_id,
                node,
                event_type: _event_type,
            });
        }
        return;
    }

    if _event_type == libanyui_client::EVENT_SUBMIT
        && !st.tabs[tab_index]
            .webview
            .dispatch_enter_for_control(ctrl_id)
    {
        process_dom_event_side_effects(tab_index);
        return;
    }

    if !st.tabs[tab_index]
        .webview
        .dispatch_submit_for_control(ctrl_id)
    {
        process_dom_event_side_effects(tab_index);
        return;
    }
    if process_dom_event_side_effects(tab_index) {
        return;
    }

    // Works for both submit-button clicks and Enter key in text fields.
    let tab = &mut st.tabs[tab_index];
    if let Some(node) = tab.webview.node_id_for_control(ctrl_id) {
        submit_form(tab_index, node);
    }
}

/// Returns true when the main document starts navigating.
pub(crate) fn submit_form(tab_index: usize, submitter: usize) -> bool {
    let tab = &mut crate::state().tabs[tab_index];
    let Some((action, method, enctype)) = tab.webview.form_action_for_node(submitter) else { return false };
    let frame = tab.webview.form_target_frame(submitter);
    // Resolve the action URL relative to the current page.
    let resolved_action = if action.trim().is_empty() {
        if let Some(base) = &tab.current_url {
            crate::ui::format_url(base)
        } else {
            action
        }
    } else if let Some(base) = tab.base_url() {
        let action_url = crate::http::resolve_url(&base, &action);
        crate::ui::format_url(&action_url)
    } else {
        action
    };

    let (address, posted) = if method == "POST" && enctype == "multipart/form-data" {
        let (body, content_type) = tab.webview.multipart_form(submitter);
        (resolved_action, Some(crate::http::Posted { body, content_type }))
    } else {
        let data = tab.webview.collect_form_data_for_node(submitter);
        let mut encoded = String::new();
        for (i, (name, value)) in data.iter().enumerate() {
            if i > 0 {
                encoded.push('&');
            }
            url_encode_into(&mut encoded, name);
            encoded.push('=');
            url_encode_into(&mut encoded, value);
        }
        if method == "POST" {
            (resolved_action, Some(crate::http::Posted {
                body: encoded.into_bytes(),
                content_type: "application/x-www-form-urlencoded".into(),
            }))
        } else {
            (crate::http::form_get_url(&resolved_action, &encoded), None)
        }
    };
    if let Some(node_id) = frame {
        let Ok(url) = crate::http::parse_url(&address) else { return false };
        if !matches!(url.scheme.as_str(), "http" | "https") {
            return false;
        }
        // An inline document is managed by the srcdoc renderer. Do not
        // consume its request key or send a form into the main tab.
        if tab.webview.dom().is_none_or(|dom| dom.attr(node_id, "srcdoc").is_some()) {
            return false;
        }
        crate::resources::claim_frame_source(tab, node_id);
        let revision = tab.begin_frame_navigation(node_id);
        let page = &tab.webview;
        let Some(dom) = page.dom() else { return false };
        let (_, _, w, h) = page.node_bounds(node_id).unwrap_or((0, 0, 300, 150));
        let request = crate::net_worker::FetchRequest::IframeSnapshot {
            tab_index,
            within: Vec::new(),
            node_id,
            src: String::from(dom.attr(node_id, "src").unwrap_or("").trim()),
            url,
            posted,
            revision,
            width: w.clamp(1, 1920) as u32,
            height: h.clamp(1, 1200) as u32,
            scale_percent: page.scale_percent(),
            runs_scripts: libwebview::sandbox::runs_scripts(dom, node_id),
            saves_files: libwebview::sandbox::saves_files(dom, node_id),
            generation: tab.load_state.generation,
        };
        crate::net_worker::submit(request);
        crate::ensure_net_poll_timer();
        return false;
    }
    if let Some(body) = posted {
        crate::tab::navigate_post(&address, body);
    } else {
        crate::tab::navigate(&address);
    }
    true
}

pub(crate) fn process_dom_event_side_effects(tab_index: usize) -> bool {
    crate::apply_js_host_mutations(tab_index);
    crate::connect_pending_ws(tab_index);
    let navigated = crate::drain_js_navigation_for_tab(tab_index);
    // Event handlers may cancel the default action and schedule their own
    // submit or navigation after the page timer has already gone idle.
    crate::schedule_js_runtime_timer();
    navigated
}

// ═══════════════════════════════════════════════════════════
// URL encoding
// ═══════════════════════════════════════════════════════════

/// Percent-encode `s` and append the result to `out`.
///
/// Follows RFC 3986 unreserved characters (A-Z, a-z, 0-9, `-`, `_`, `.`, `~`).
/// Spaces are encoded as `+` for `application/x-www-form-urlencoded`.
pub(crate) fn url_encode_into(out: &mut String, s: &str) {
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => {
                out.push('%');
                let hi = b >> 4;
                let lo = b & 0xF;
                out.push(if hi < 10 {
                    (b'0' + hi) as char
                } else {
                    (b'A' + hi - 10) as char
                });
                out.push(if lo < 10 {
                    (b'0' + lo) as char
                } else {
                    (b'A' + lo - 10) as char
                });
            }
        }
    }
}
