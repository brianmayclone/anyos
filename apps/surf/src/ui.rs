// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! UI chrome helpers and tab management for the Surf browser.
//!
//! Contains the stateless helper functions that update window/tab-bar chrome
//! (`update_title`, `update_status`, `update_tab_labels`) as well as URL
//! formatting utilities and the tab lifecycle functions (`add_tab`,
//! `close_tab`, `switch_tab`).

use alloc::string::String;
use libanyui_client as ui;
use ui::Widget;

// ═══════════════════════════════════════════════════════════
// URL helpers
// ═══════════════════════════════════════════════════════════

/// Format a parsed `Url` back into a canonical string (`scheme://host[:port]/path`).
///
/// Non-standard ports (≠ 80 for http, ≠ 443 for https) are included explicitly.
pub(crate) fn format_url(url: &crate::http::Url) -> String {
    let mut s = String::new();
    s.push_str(&url.scheme);
    s.push_str("://");
    s.push_str(&url.host);
    if (url.scheme == "http" && url.port != 80) || (url.scheme == "https" && url.port != 443) {
        s.push(':');
        push_u32(&mut s, url.port as u32);
    }
    s.push_str(&url.path);
    s
}

/// Append the decimal representation of `val` to `s` without heap allocation.
pub(crate) fn push_u32(s: &mut String, val: u32) {
    if val >= 10 {
        push_u32(s, val / 10);
    }
    s.push((b'0' + (val % 10) as u8) as char);
}

// ═══════════════════════════════════════════════════════════
// Window / chrome updates
// ═══════════════════════════════════════════════════════════

/// Update the window title to reflect the active tab's page title.
pub(crate) fn update_title() {
    let st = crate::state();
    let tab = &st.tabs[st.active_tab];
    if let Some(refusal) = &tab.not_opened {
        st.win.set_title(&alloc::format!("Surf - {}", refusal.host));
    } else if tab.page_title.is_empty() {
        st.win.set_title("Surf");
    } else {
        let mut title = String::from("Surf - ");
        title.push_str(&tab.page_title);
        st.win.set_title(&title);
    }
}

/// Update the status bar text from the active tab's `status_text`.
pub(crate) fn update_status() {
    update_navigation();
    crate::not_opened::update();
    crate::other_browser::update();
    crate::start_page::update();
    update_title();
    let st = crate::state();
    let text = st.tabs[st.active_tab].status_text.clone();
    st.status_label.set_text(&text);
    crate::load_bar::update();
}

/// Tabs without a page look like the window. Pages without a background of
/// their own expect white.
pub(crate) fn color_empty_tabs() {
    let color = ui::theme::colors().window_bg;
    for tab in &mut crate::state().tabs {
        if tab.current_url.is_none() {
            tab.webview.set_base_background(color);
        }
    }
}

/// Rebuild the tab-bar labels from all open tabs and highlight the active one.
pub(crate) fn update_tab_labels() {
    let st = crate::state();
    let mut labels = String::new();
    for (i, tab) in st.tabs.iter().enumerate() {
        if i > 0 {
            labels.push('|');
        }
        labels.push_str(&tab_bar_label(tab));
    }
    st.tab_bar_view.set_text(&labels);
    // Every tab has a symbol, so that its title keeps its place while it loads.
    let size = ui::dpi::scale_size(16, ui::theme::get_scale_factor());
    let globe = ui::Icon::system("world", ui::IconType::Outline, ui::theme::colors().text_secondary, size);
    for (i, tab) in st.tabs.iter().enumerate() {
        let (own, w, h) = crate::config::scale_icon(&tab.favicon_pixels, tab.favicon_w, tab.favicon_h, size);
        if !own.is_empty() {
            st.tab_bar_view.set_tab_icon(i as u32, &own, w, h);
        } else if let Some(globe) = &globe {
            st.tab_bar_view.set_tab_icon(i as u32, &globe.pixels, globe.width, globe.height);
        } else {
            st.tab_bar_view.clear_tab_icon(i as u32);
        }
    }
    st.tab_bar_view.set_state(st.active_tab as u32);
    crate::load_bar::update();
}

fn tab_bar_label(tab: &crate::tab::TabState) -> String {
    const MAX_CHARS: usize = 24;

    let raw = tab.tab_label();
    let mut out = String::new();
    let mut chars = 0usize;
    let mut truncated = false;
    let mut last_space = false;

    for ch in raw.chars() {
        if chars >= MAX_CHARS {
            truncated = true;
            break;
        }
        let mapped = match ch {
            '|' => '-',
            '\n' | '\r' | '\t' => ' ',
            c if c.is_control() => ' ',
            c => c,
        };
        if mapped == ' ' {
            if last_space {
                continue;
            }
            last_space = true;
        } else {
            last_space = false;
        }
        out.push(mapped);
        chars += 1;
    }

    if truncated {
        out.push_str("...");
    }
    out
}

/// Apply the current theme palette to Surf's chrome controls.
pub(crate) fn apply_theme() {
    libwebview::set_preferred_color_scheme(!ui::theme::is_light());
    let st = crate::state();
    let tc = ui::theme::colors();

    st.toolbar.set_color(tc.toolbar_bg);
    st.nav_group.set_color(tc.toolbar_bg);
    st.actions.set_color(tc.toolbar_bg);
    st.btn_back
        .set_system_icon("chevron-left", ui::IconType::Outline, tc.text, 20);
    st.btn_forward
        .set_system_icon("chevron-right", ui::IconType::Outline, tc.text, 20);
    st.nav_states = None;
    st.btn_bookmarks
        .set_system_icon("bookmark", ui::IconType::Outline, tc.text, 20);
    st.btn_menu
        .set_system_icon("menu-2", ui::IconType::Outline, tc.text, 20);
    crate::downloads::apply_theme();
    st.status_label.set_color(tc.toolbar_bg);
    st.status_label.set_text_color(tc.text_secondary);
    st.content_view.set_color(tc.window_bg);
    st.devtools.paint();
    update_navigation();
    crate::start_page::update();
}

/// Native IconButtons dim disabled pixels. Avoid a second tint or repeated
/// property updates while the status bar reports loading progress.
fn update_navigation() {
    let st = crate::state();
    let tab = &st.tabs[st.active_tab];
    let enabled = [
        tab.can_go_back(),
        tab.can_go_forward(),
        crate::tab::can_stop(tab) || !tab.url_text.is_empty(),
        crate::printing::available(tab),
        crate::tab::can_stop(tab),
    ];
    if st.nav_states != Some(enabled) {
        st.btn_back.set_enabled(enabled[0]);
        st.btn_forward.set_enabled(enabled[1]);
        let (icon, label) = if enabled[4] { ("x", "Stop") } else { ("refresh", "Reload") };
        st.btn_reload.set_system_icon(icon, ui::IconType::Outline, ui::theme::colors().text, 20);
        st.btn_reload.set_tooltip(anyos_std::i18n::t(label));
        st.btn_reload.set_enabled(enabled[2]);
        if let Some(menu) = &st.menu_bar {
            menu.update_item(crate::printing::MENU_PRINT, if enabled[3] { 0 } else { ui::MENU_FLAG_DISABLED });
        }
        st.nav_states = Some(enabled);
    }
}

/// Poll for compositor theme changes and re-apply Surf chrome colors.
pub(crate) fn ensure_theme_timer() {
    let st = crate::state();
    if st.theme_timer != 0 {
        return;
    }

    st.theme_timer = ui::set_timer(500, || {
        let st = crate::state();
        // A scale change need not change the logical window dimensions.
        if st.resize_timer == 0 && st.tabs.get(st.active_tab).is_some_and(|tab|
            tab.webview.scale_percent() != ui::theme::get_scale_factor()
                && !tab.media.as_ref().is_some_and(crate::media::Player::has_overlay)
        ) {
            crate::schedule_active_webview_resize(0);
        }
        let is_light = ui::theme::is_light();
        if st.last_theme_light != is_light {
            st.last_theme_light = is_light;
            apply_theme();
            color_empty_tabs();
            update_tab_labels();
            update_status();
            update_devtools();
        }
    });
}

// ═══════════════════════════════════════════════════════════
// Tab lifecycle
// ═══════════════════════════════════════════════════════════

/// Open a new blank tab and make it the active tab.
pub(crate) fn add_tab() {
    crate::media::fullscreen::leave();
    let active = crate::state().active_tab;
    crate::callbacks::leave_page(active);
    let st = crate::state();
    let mut tab = crate::tab::TabState::new();
    tab.webview
        .set_link_callback(crate::callbacks::on_link_click, 0);
    tab.webview
        .set_submit_callback(crate::callbacks::on_form_submit, 0);
    // Hide all existing tabs while we add the new one.
    for t in &mut st.tabs {
        if let Some(p) = &mut t.media {
            p.visible(false);
        }
        t.webview.scroll_view().set_visible(false);
    }
    // It fills the window from its first picture on.
    let (w, h) = st.content_view.get_size();
    if w > 0 && h > 0 {
        tab.webview.resize_scaled(w, h, ui::theme::get_scale_factor());
    }
    st.content_view.add(tab.webview.scroll_view());
    tab.webview.scroll_view().set_dock(ui::DOCK_FILL);
    tab.webview.scroll_view().on_scroll(|_| {
        crate::mark_scroll_activity();
    });

    crate::devtools::detach();
    st.tabs.push(tab);
    color_empty_tabs();
    st.active_tab = st.tabs.len() - 1;
    update_devtools();
    crate::resize_active_webview_now();
    show_address("");
    crate::start_page::clear();
    crate::load_bar::switched();
    st.url_field.focus();
    update_status();
    update_title();
    update_tab_labels();
}

/// Open a new tab with this address.
pub(crate) fn add_tab_with_url(url: &str) {
    add_tab();
    crate::tab::open_typed(url);
}

/// Close the tab at `idx`.
///
/// Quits the application when the last tab is closed.
pub(crate) fn close_tab(idx: usize) {
    let st = crate::state();
    if idx >= st.tabs.len() {
        return;
    }
    if st.tabs.len() <= 1 {
        crate::downloads::quit();
        return;
    }
    crate::net_worker::handle_closed_tab(idx);
    crate::media::clear(idx);
    st.tabs[idx].webview.scroll_view().remove();
    st.tabs.remove(idx);
    if idx < st.active_tab {
        st.active_tab -= 1;
    } else if st.active_tab >= st.tabs.len() {
        st.active_tab = st.tabs.len() - 1;
    update_devtools();
    }
    switch_tab(st.active_tab);
}

// ═══════════════════════════════════════════════════════════
// DevTools console panel
// ═══════════════════════════════════════════════════════════

/// Toggle the DevTools window open/closed.
pub(crate) fn toggle_devtools() {
    crate::devtools::toggle();
}

/// Clear the DevTools console output (legacy entry; the new devtools panel
/// repopulates from `js_console()` on every refresh).
pub(crate) fn clear_devtools() {
    let st = crate::state();
    st.devtools.console_output.set_text("");
}

/// Refresh all DevTools panels.
pub(crate) fn update_devtools() {
    crate::devtools::refresh_all();
}

/// Make the tab at `idx` the active (visible) tab.
pub(crate) fn switch_tab(idx: usize) {
    crate::media::fullscreen::leave();
    if idx >= crate::state().tabs.len() {
        return;
    }
    let active = crate::state().active_tab;
    if active != idx {
        crate::callbacks::leave_page(active);
    }
    let st = crate::state();
    if idx >= st.tabs.len() {
        return;
    }
    for (i, t) in st.tabs.iter_mut().enumerate() {
        if let Some(p) = &mut t.media {
            p.visible(i == idx);
        }
        t.webview.scroll_view().set_visible(i == idx && t.not_opened.is_none() && !t.media.as_ref().is_some_and(|p| p.full_tab()));
    }
    if st.active_tab != idx { crate::devtools::detach(); }
    st.active_tab = idx;
    // Its pictures may have made room for those of other tabs.
    crate::resources::requeue_evicted_images(idx);
    update_devtools();
    if crate::active_tab_has_viewport_size_mismatch() {
        crate::schedule_active_webview_resize(0);
    }
    let url_text = st.tabs[st.active_tab].url_text.clone();
    show_address(&url_text);
    crate::load_bar::switched();
    update_title();
    update_status();
    update_tab_labels();
}

/// Put an address into the address field.
pub(crate) fn show_address(text: &str) {
    let st = crate::state();
    st.url_field.set_text(text);
    // The field may hold less than a very long address.
    st.url_shown = typed_address();
}

/// Show where the page went, unless the user is typing another address.
pub(crate) fn follow_address(text: &str) {
    if typed_address() == crate::state().url_shown {
        show_address(text);
    }
}

/// A new page is on its way. What was typed until now is no longer needed.
pub(crate) fn accept_address() {
    crate::state().url_shown = typed_address();
}

/// What the address bar holds now.
pub(crate) fn typed_address() -> String {
    text_of(&crate::state().url_field)
}

/// The text of a field with one line.
pub(crate) fn text_of(field: &ui::Control) -> String {
    let mut buf = [0u8; 2048];
    let len = (field.get_text(&mut buf) as usize).min(buf.len());
    String::from(core::str::from_utf8(&buf[..len]).unwrap_or(""))
}
