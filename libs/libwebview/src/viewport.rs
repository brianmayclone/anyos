//! Keep the CSS viewport and physical pixel scale together across document changes.
use super::*;

impl WebView {
    pub(super) fn configure_dom(&self, dom: &mut dom::Dom) {
        dom.gutter = self.gutter();
        dom.viewport = (self.viewport_width, self.viewport_height as i32);
        dom.scale_percent = self.scale_percent;
    }

    pub fn scale_percent(&self) -> u32 {
        self.scale_percent
    }

    /// Keep the host's current scale when only the content area changes.
    pub fn resize(&mut self, w: u32, h: u32) {
        self.resize_scaled(w, h, self.scale_percent);
    }

    /// Dimensions are CSS pixels. A scale-only change can select a new image.
    pub fn resize_scaled(&mut self, w: u32, h: u32, scale_percent: u32) {
        let scale_percent = if scale_percent == 0 { 100 } else { scale_percent };
        if self.viewport_width == w as i32 && self.viewport_height == h && self.scale_percent == scale_percent {
            return;
        }
        let density_changed = self.scale_percent != scale_percent;
        self.scale_percent = scale_percent;
        self.renderer.set_tile_density(scale_percent);
        self.viewport_width = w as i32;
        self.page_width = self.viewport_width;
        self.paint_width = self.page_width;
        self.viewport_height = h;
        self.prepared_stylesheets = None;
        self.invalidate_image_usage_cache();
        self.keyframes_dirty = true;
        self.js_runtime.set_scaled_viewport(w, h, scale_percent);
        if let Some(mut dom) = self.dom_val.take() {
            self.configure_dom(&mut dom);
            self.dom_val = Some(dom);
        }
        if !self.headless {
            self.scroll_view.set_size(w, h);
        }

        // If we have a DOM, re-layout (invalidates cached layout tree).
        if self.dom_val.is_some() {
            self.relayout();
            if density_changed {
                self.update_child_pixels();
            }
        } else if !self.headless {
            self.content_view.set_size(w, h.max(1));
            self.color_page(self.base_background);
        }
    }
}

#[test]
fn density_survives_worker_return_at_constant_css_width() {
    let mut page = WebView::new_headless(400, 300);
    page.set_html_no_js("<body><img src='low.png' srcset='high.png 2x'></body>");
    page.execute_js(&["console.log(window.devicePixelRatio)".into()]);
    let worker = page.take_js_execution_state().unwrap();
    page.resize_scaled(400, 300, 150);
    assert!(page.finish_js_execution_state(worker));
    let dom = page.dom().unwrap();
    let image = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(dom::Tag::Img)).unwrap();
    assert_eq!(dom.picture_url(image).as_deref(), Some("high.png"));
    page.execute_js(&["console.log(window.devicePixelRatio)".into()]);
    assert_eq!(page.js_console().join("|"), "1|1.5");
}

#[test]
fn frame_density_follows_parent_on_attachment_resize_and_worker_return() {
    fn document(name: &str) -> WebView {
        let mut view = WebView::new_child_frame(320, 180);
        view.set_url(&alloc::format!("https://example.test/{name}"));
        view.set_html_no_js("<body><img src='low.png' srcset='high.png 2x'><iframe width='320' height='180' src='child'></iframe></body>");
        view.execute_js(&["document.title = 'ready'".into()]);
        view
    }
    fn attach(page: &mut WebView, child: WebView) -> usize {
        let dom = page.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(dom::Tag::Iframe)).unwrap();
        assert!(page.complete_frame_navigation(id, "child", "https://example.test/child", alloc::boxed::Box::new(child)));
        id
    }
    let mut parent = document("parent");
    let mut child = document("child");
    let nested = attach(&mut child, document("child"));
    parent.resize_scaled(320, 180, 150);
    let id = attach(&mut parent, child);
    for scale in [150, 200, 100] {
        if scale == 200 {
            let state = parent.take_js_execution_state().unwrap();
            parent.resize_scaled(320, 180, scale);
            parent.finish_js_execution_state(state);
        } else {
            parent.resize_scaled(320, 180, scale);
        }
        for path in [&[id][..], &[id, nested][..]] {
            let page = parent.embedded_page(path).unwrap();
            assert_eq!(page.scale_percent(), scale);
            let dom = page.dom().unwrap();
            let image = (0..dom.nodes.len()).find(|&i| dom.tag(i) == Some(dom::Tag::Img)).unwrap();
            let expected = if scale > 100 { "high.png" } else { "low.png" };
            assert_eq!(dom.picture_url(image).as_deref(), Some(expected));
        }
    }
}

#[test]
fn resolution_changes_at_constant_viewport_width() {
    let mut page = WebView::new_headless(400, 300);
    page.set_html_no_js(r#"<style>#probe {width:100px}
        @media (min-resolution: 144dpi) { #probe {width:150px} }</style>
        <style media="(resolution: 2dppx)">#probe {width:200px}</style>
        <body><div id="probe">density</div>
        <picture><source media="(min-resolution: 1.5dppx)" srcset="high.png">
        <img src="low.png"></picture></body>"#);
    for scale in [100, 150, 200, 100] {
        page.resize_scaled(400, 300, scale);
        let dom = page.dom().unwrap();
        let image = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(dom::Tag::Img)).unwrap();
        assert_eq!(dom.picture_url(image).as_deref(), Some(if scale >= 150 { "high.png" } else { "low.png" }));
        page.execute_js(&["console.log(document.getElementById('probe').getBoundingClientRect().width)".into()]);
    }
    assert_eq!(page.js_console().join("|"), "100|150|200|100");
}
