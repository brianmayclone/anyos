/// A shape has no box of its own. Replace just its enclosing image.
pub(crate) fn refresh_animated_drawings(tab_index: usize) {
    let Some(tab) = crate::state().tabs.get_mut(tab_index) else { return };
    if tab.js_worker_busy { return; }
    let Some(base) = tab.current_url.as_ref() else { return };
    let roots = tab.webview.take_changed_svg_roots();
    if roots.is_empty() { return; }
    if super::raster_drawings(&tab.webview, base, tab_index, roots, false) {
        crate::request_image_refresh(tab_index);
    }
}
