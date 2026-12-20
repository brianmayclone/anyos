//! Native fullscreen is entered only from the browser controls or keyboard shortcut.
//! Wait for the compositor acknowledgement before moving any surfaces.
use super::{state, Canvas, Target, VideoEvent, Widget};

pub(crate) fn repaint() {
    let st = state();
    if let Some(player) = st.tabs[st.active_tab].media.as_mut() {
        let _ = player.paint_canvas(false);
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

pub(crate) fn leave() {
    let st = state();
    if st.fullscreen {
        st.win.exit_fullscreen();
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
    st.fullscreen = active;
    st.toolbar.set_visible(!active);
    st.tab_bar_view.set_visible(!active);
    st.status_label.set_visible(!active);
    let tab = &mut st.tabs[st.active_tab];
    st.url_progress.set_visible(!active && tab.is_loading);
    if let Some(player) = tab.media.as_mut() {
        if let Target::Embedded(node, _, controls) = &player.target {
            if active {
                let frame = &mut player.frame[player.clock.front];
                if let Some(current) = tab.webview.video_frame(*node, *controls) {
                    if current.len() == frame.len() {
                        frame.copy_from_slice(current);
                    }
                }
                tab.webview.scroll_view().set_visible(false);
                let canvas = Canvas::new(player.decoder.width(), player.decoder.height());
                canvas.set_dock(libanyui_client::DOCK_FILL);
                canvas.set_color(0xff000000);
                canvas.on_click(|_| pause_or_resume());
                st.content_view.add(&canvas);
                player.overlay = Some(canvas);
            } else if let Some(canvas) = player.overlay.take() {
                canvas.remove();
                tab.webview.scroll_view().set_visible(true);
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
