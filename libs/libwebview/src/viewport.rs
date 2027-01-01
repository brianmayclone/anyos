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
