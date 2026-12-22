//! Native fullscreen via browser controls or a clicked, mounted video.
//! Wait for the compositor acknowledgement before moving any surfaces.
use super::{state, Canvas, Target, VideoEvent, Widget};

pub(crate) fn repaint() {
    let st = state();
    if let Some(player) = st.tabs[st.active_tab].media.as_mut() {
        let _ = player.paint_canvas(false);
    }
}

fn restore_page(saved: Option<(i32, i32)>, view: &mut libwebview::WebView) {
    view.scroll_view().set_visible(true);
    if let Some((x, y)) = saved {
        view.scroll_view().set_scroll_offsets(x, y);
        let (_, clamped) = view.scroll_view().scroll_offsets();
        view.render_viewport_at(clamped);
    }
}

pub(crate) fn toggle() {
    let st = state();
    if st.fullscreen {
        st.win.exit_fullscreen();
    } else {
        st.win.set_fullscreen_capable(true);
    }
}

/// Only the active, already presented video can replace the desktop. A
/// page cannot promote a hidden tab or arbitrary HTML to a native canvas.
pub(super) fn request(index: usize, node: usize, enter: bool) {
    let st = state();
    let tab = &mut st.tabs[index];
    let mounted = tab.media.as_ref().is_some_and(|player| {
        matches!(&player.target, Target::Embedded(id, src, _) if *id == node
            && tab.webview.video_source(node) == Some(src.as_str()))
            && player.visible
            && player.clock.visible()
            && tab
                .webview
                .node_bounds(node)
                .is_some_and(|(_, _, w, h)| w > 0 && h > 0)
    });
    if index != st.active_tab
        || !mounted
        || st.video_fullscreen_request.is_some()
        || st.fullscreen == enter
    {
        super::signal(&mut tab.webview, node, VideoEvent::Fullscreen(None));
        crate::schedule_js_runtime_timer();
        return;
    }
    let timer = libanyui_client::set_timer(1500, reject_pending);
    st.video_fullscreen_request = Some((index, node, timer));
    toggle();
}

fn reject_pending() {
    let st = state();
    if let Some((index, node, timer)) = st.video_fullscreen_request.take() {
        crate::defer_kill_timer(timer);
        // Pair a cancelled entry with an exit, including a late compositor reply.
        if !st.fullscreen {
            st.win.exit_fullscreen();
        }
        if let Some(tab) = st.tabs.get_mut(index) {
            super::signal(&mut tab.webview, node, VideoEvent::Fullscreen(None));
            crate::schedule_js_runtime_timer();
        }
    }
}

pub(crate) fn leave() {
    reject_pending();
    let st = state();
    if st.fullscreen {
        st.win.exit_fullscreen();
        // Navigation and tab switching can change the active tab before
        // acknowledgement. Detach the outgoing tab's canvas from the window.
        let tab = &mut st.tabs[st.active_tab];
        if let Some(player) = tab.media.as_mut() {
            if let Some(canvas) = player.overlay.take() {
                canvas.remove();
                restore_page(player.page_scroll.take(), &mut tab.webview);
                player.notify(&mut tab.webview, VideoEvent::Fullscreen(Some(false)));
                crate::schedule_js_runtime_timer();
            }
        }
    }
}

pub(crate) fn pause_or_resume() {
    let st = state();
    let tab = &mut st.tabs[st.active_tab];
    let Some(player) = tab.media.as_mut() else {
        return;
    };
    if player.clock.ended {
        return;
    }
    player.paused = !player.paused;
    player.visible(true);
    let event = if player.paused {
        VideoEvent::Paused
    } else {
        VideoEvent::Playing
    };
    player.notify(&mut tab.webview, event);
    crate::schedule_js_runtime_timer();
}

pub(crate) fn changed(active: bool) {
    let st = state();
    if st.fullscreen == active {
        return;
    }
    let request = st.video_fullscreen_request.take();
    if let Some((_, _, timer)) = request {
        crate::defer_kill_timer(timer);
    }
    st.fullscreen = active;
    st.toolbar.set_visible(!active);
    st.tab_bar_view.set_visible(!active);
    st.status_label.set_visible(!active);
    let tab = &mut st.tabs[st.active_tab];
    st.url_progress.set_visible(!active && tab.is_loading);
    if let Some(player) = tab.media.as_mut() {
        if let Target::Embedded(node, _, controls) = &player.target {
            if request.is_some() || (!active && player.overlay.is_some()) {
                player.notify(&mut tab.webview, VideoEvent::Fullscreen(Some(active)));
                crate::schedule_js_runtime_timer();
            }
            if active {
                let frame = &mut player.frame[player.clock.front];
                if let Some(current) = tab.webview.video_frame(*node, *controls) {
                    if current.len() == frame.len() {
                        frame.copy_from_slice(current);
                    }
                }
                player.page_scroll = Some(tab.webview.scroll_view().scroll_offsets());
                tab.webview.scroll_view().set_visible(false);
                let canvas = Canvas::new(player.decoder.width(), player.decoder.height());
                canvas.set_dock(libanyui_client::DOCK_FILL);
                canvas.set_color(0xff000000);
                canvas.on_click(|_| pause_or_resume());
                st.content_view.add(&canvas);
                player.overlay = Some(canvas);
            } else if let Some(canvas) = player.overlay.take() {
                canvas.remove();
                restore_page(player.page_scroll.take(), &mut tab.webview);
                if player.clock.visible() {
                    tab.webview.present_video_frame(
                        *node,
                        *controls,
                        &mut player.frame[player.clock.front],
                        player.decoder.width(),
                        player.decoder.height(),
                    );
                }
            }
        }
        player.last_size = (0, 0);
        let _ = player.paint_canvas(true);
    }
    crate::surf_log!("[surf-media] fullscreen={}", active);
    crate::schedule_active_webview_resize(50);
}
