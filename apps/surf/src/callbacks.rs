// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! libanyui C-ABI callbacks and form-encoding utilities for the Surf browser.
//!
//! These callbacks are registered with `WebView::set_link_callback` and
//! `WebView::set_submit_callback` and are invoked by the UI toolkit when the
//! user interacts with rendered page controls.

use alloc::string::String;
use alloc::vec::Vec;

/// Preserve viewport coordinates across a JS worker handoff. Canvas rows can
/// be recycled or their last mouse position overwritten before it returns.
#[derive(Clone, Copy)]
pub(crate) struct CanvasInput {
    ctrl_id: u32,
    point: (i32, i32, i32),
    down: Option<bool>,
    time: u32,
    /// What the page looked like, see `WebView::scroll_mark`.
    mark: i32,
}

pub(crate) fn drain_pointer(index: usize) {
    // Keep the queue allocated across pointer moves. Re-check the tab on
    // every iteration because a click can navigate, start JS, or switch tabs.
    // Navigation clears pending events before publishing the new document.
    loop {
        let st = crate::state();
        let Some(tab) = st.tabs.get_mut(index) else { return };
        if st.active_tab != index {
            tab.pending_pointer.clear();
            return;
        }
        if tab.js_worker_busy {
            return;
        }
        let Some(input) = tab.pending_pointer.pop_front() else { return };
        let (x, y, scroll) = input.point;
        let scroll = tab.webview.scroll_since(scroll, input.mark);
        if let Some(down) = input.down {
            if down {
                tab.webview.set_press_time(input.time);
            }
            let activate = tab.webview.mouse_button_click_target(x, y, scroll, down);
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
    if matches!(_event_type, ui::EVENT_MOUSE_MOVE | ui::EVENT_MOUSE_DOWN | ui::EVENT_MOUSE_UP | ui::EVENT_CLICK) {
        let st = crate::state();
        let index = st.active_tab;
        let tab = &mut st.tabs[index];
        if let Some(point) = tab.webview.canvas_viewport_point(ctrl_id) {
            let down = match _event_type {
                ui::EVENT_CLICK => return,
                ui::EVENT_MOUSE_DOWN => {
                    ui::Control::from_id(ctrl_id).focus();
                    Some(true)
                }
                ui::EVENT_MOUSE_UP => Some(false),
                _ => None,
            };
            let input = CanvasInput { ctrl_id, point, down, time: anyos_std::sys::uptime_ms(), mark: tab.webview.scroll_mark() };
            let pending = &mut tab.pending_pointer;
            if down.is_none() && pending.back().is_some_and(|p| p.down.is_none()) {
                pending.pop_back();
            }
            if pending.len() >= 128 {
                pending.clear();
            }
            pending.push_back(input);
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
        let resolved = if link_url.starts_with("file://") {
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
        let tab = &st.tabs[tab_index];
        if let Some((action, method, enctype)) = tab.webview.form_action_for_node(node_id) {
            let data = tab.webview.collect_form_data_for_node(node_id);
            submit_form_data(tab, action, method, enctype, data);
        }
        return;
    }

    // Try reset button hit — resets all controls in the parent <form>.
    if tab.webview.is_reset_button(ctrl_id) {
        tab.webview.reset_form(ctrl_id);
        return;
    }

    // Try file input hit — open a file dialog (HTML §4.10.5.1.18).
    if let Some(node_id) = tab.webview.canvas_file_input_hit(ctrl_id) {
        if let Some(path) = libanyui_client::FileDialog::open_file() {
            tab.webview.set_file_input_value(node_id, &path);
        }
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

    let tab = &st.tabs[tab_index];

    // Works for both submit-button clicks and Enter key in text fields.
    let (action, method, enctype) = match tab.webview.form_action_for(ctrl_id) {
        Some(ame) => ame,
        None => return,
    };

    // Collect form data.
    let data = tab.webview.collect_form_data(ctrl_id);

    submit_form_data(tab, action, method, enctype, data);
}

pub(crate) fn submit_form_data(
    tab: &crate::tab::TabState,
    action: String,
    method: String,
    enctype: String,
    data: Vec<(String, String)>,
) {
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

    if method == "POST" {
        if enctype == "multipart/form-data" {
            // Encode as multipart/form-data (RFC 7578).
            let boundary = "----anyOSFormBoundary7MA4YWxkTrZu0gW";
            let mut body = String::new();
            for (name, value) in &data {
                body.push_str("--");
                body.push_str(boundary);
                body.push_str("\r\n");
                body.push_str("Content-Disposition: form-data; name=\"");
                body.push_str(name);
                body.push_str("\"\r\n\r\n");
                body.push_str(value);
                body.push_str("\r\n");
            }
            body.push_str("--");
            body.push_str(boundary);
            body.push_str("--\r\n");
            crate::tab::navigate_post(&resolved_action, &body);
        } else {
            // Default: application/x-www-form-urlencoded.
            let mut encoded = String::new();
            for (i, (name, value)) in data.iter().enumerate() {
                if i > 0 {
                    encoded.push('&');
                }
                url_encode_into(&mut encoded, name);
                encoded.push('=');
                url_encode_into(&mut encoded, value);
            }
            crate::tab::navigate_post(&resolved_action, &encoded);
        }
    } else {
        // GET: append form data as a query string.
        let mut encoded = String::new();
        for (i, (name, value)) in data.iter().enumerate() {
            if i > 0 {
                encoded.push('&');
            }
            url_encode_into(&mut encoded, name);
            encoded.push('=');
            url_encode_into(&mut encoded, value);
        }
        let url = crate::http::form_get_url(&resolved_action, &encoded);
        crate::tab::navigate(&url);
    }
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
