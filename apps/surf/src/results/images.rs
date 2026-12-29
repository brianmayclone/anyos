// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Pictures have arrived.

use super::*;

pub(crate) fn image_priority_name(priority: net_worker::ImagePriority) -> &'static str {
    match priority {
        net_worker::ImagePriority::Viewport => "viewport",
        net_worker::ImagePriority::Deferred => "deferred",
    }
}

/// Handle a completed image fetch: decode SVG or raster and add to cache.
///
/// Returns `true` if the image decode can affect geometry and therefore needs
/// a relayout instead of a paint-only refresh.
pub(crate) fn handle_image_done(
    tab_index: usize,
    src: String,
    url: http::Url,
    encoded_len: usize,
    body: Vec<u8>,
    headers: String,
    decoded_raster: Option<net_worker::DecodedRaster>,
    priority: net_worker::ImagePriority,
    from_deferred: bool,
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
        "[surf] image done: tab={} src={} bytes={} priority={} gen={}",
        tab_index,
        src,
        encoded_len,
        image_priority_name(priority),
        generation
    );

    let active = if from_deferred {
        &mut st.tabs[tab_index].deferred_images_inflight
    } else {
        &mut st.tabs[tab_index].early_images_inflight
    };
    if let Some(i) = active.iter().position(|image| {
        image.generation == generation && image.src == src && image.url == url
    }) {
        active.swap_remove(i);
    }

    if let Some(sprite) = src.strip_prefix(svg_sprites::PREFIX) {
        let tab = &mut st.tabs[tab_index];
        if tab.svg_sprites.finish(sprite, body) {
            if let Some(base) = tab.current_url.clone() {
                return resources::queue_inline_svgs(&tab.webview, &base, tab_index);
            }
        }
        return false;
    }

    if resources::is_favicon_src(&src) {
        if let Some(decoded_raster) = decoded_raster {
            if let Some((pixels, w, h)) = resources::scale_icon_pixels(
                &decoded_raster.pixels,
                decoded_raster.width,
                decoded_raster.height,
            ) {
                st.tabs[tab_index].favicon_pixels = pixels;
                st.tabs[tab_index].favicon_w = w;
                st.tabs[tab_index].favicon_h = h;
                st.tabs[tab_index].requested_favicon_url = ui::format_url(&url);
                ui::update_tab_labels();
                crate::surf_log!(
                    "[surf] favicon loaded: tab={} url={} size={}x{}",
                    tab_index,
                    st.tabs[tab_index].requested_favicon_url,
                    w,
                    h
                );
            }
        } else if !src.ends_with("/favicon.ico") {
            let _ = resources::queue_favicon_fallback(tab_index);
        }
        return false;
    }

    let _ = headers;
    let mut needs_layout = false;
    if let Some(decoded_raster) = decoded_raster {
        if let Some(black_ratio_ppm) = decoded_raster.suspicious_black_ppm {
            crate::surf_log!(
                "[surf] WARN suspicious worker image decode: src={} format={} {}x{} black_ratio_ppm={} tab={}",
                src,
                libimage_client::format_name(decoded_raster.format),
                decoded_raster.width,
                decoded_raster.height,
                black_ratio_ppm,
                tab_index
            );
        }
        let request_key = resources::image_request_key_for_url(&url);
        let mut image_srcs = Vec::new();
        image_srcs.push(src.clone());
        for alias in &st.tabs[tab_index].image_request_aliases {
            if alias.request_key == request_key
                && alias.src != src
                && !image_srcs.iter().any(|existing| existing == &alias.src)
            {
                image_srcs.push(alias.src.clone());
            }
        }
        let alias_count = image_srcs.len().saturating_sub(1);
        let width = decoded_raster.width;
        let height = decoded_raster.height;
        let mut pixels = decoded_raster.pixels;
        let last_idx = image_srcs.len().saturating_sub(1);
        for (idx, image_src) in image_srcs.into_iter().enumerate() {
            let pixels_for_src = if idx == last_idx {
                core::mem::take(&mut pixels)
            } else {
                pixels.clone()
            };
            let webview = &mut st.tabs[tab_index].webview;
            needs_layout |= if decoded_raster.ratio_only {
                webview.add_ratio_only_svg(&image_src, pixels_for_src, width, height)
            } else {
                webview.add_image_and_get_layout_effect(&image_src, pixels_for_src, width, height)
            };
            webview.set_drawing(&image_src, decoded_raster.drawing.clone());
            st.tabs[tab_index].webview.image_finished(&image_src);
        }
        if alias_count > 0 {
            crate::surf_log!(
                "[surf] image aliases applied: tab={} key={} aliases={}",
                tab_index,
                request_key,
                alias_count
            );
        }
    } else {
        st.tabs[tab_index].webview.image_finished(&src);
        crate::surf_log!(
            "[surf] image unavailable after worker decode: tab={} src={} bytes={}",
            tab_index,
            src,
            encoded_len
        );
    }
    if matches!(
        st.tabs[tab_index].load_state.phase,
        PageLoadPhase::Interactive
    ) {
        pump_deferred_images_for_tab(tab_index);
    } else if from_deferred
        && tab_index == st.active_tab
        && matches!(st.tabs[tab_index].load_state.phase, PageLoadPhase::LoadingSubresources)
    {
        // Deferred images in or just outside the viewport can load
        // independently of the blocking script queue.
        promote_viewport_deferred_images_for_tab(tab_index);
    }
    schedule_js_runtime_timer();
    log_tab_load_state(tab_index, "after_image_done");
    needs_layout
}
