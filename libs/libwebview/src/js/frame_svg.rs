//! Inline SVG images in headless child documents. The embedder supplies its
//! existing markup and raster backends. Neither callback may navigate the page.
use crate::{
    dom::{Dom, Tag},
    layout, WebView,
};
use alloc::{collections::BTreeMap, string::String, vec::Vec};

type Markup = fn(&Dom, usize, Option<u32>) -> Option<String>;
type Decode = fn(&[u8]) -> Option<(Vec<u32>, u32, u32)>;

pub(crate) struct FrameSvg {
    markup: Markup,
    decode: Decode,
    hashes: BTreeMap<usize, u64>,
}

impl WebView {
    /// Register the embedder's inline SVG pipeline on a child view. A script
    /// can create an SVG or replace a path long after the document was loaded.
    pub fn set_frame_svg_renderer(&mut self, markup: Markup, decode: Decode) {
        self.frame_svg = Some(FrameSvg {
            markup,
            decode,
            hashes: BTreeMap::new(),
        });
    }

    /// Keep a fingerprint only for connected SVG roots. Never retain all the
    /// old charts, or rasterize every child of a nested SVG as a separate image.
    pub fn refresh_frame_svgs(&mut self) {
        let Some(mut handler) = self.frame_svg.take() else {
            return;
        };
        let Some(dom) = self.dom_val.as_ref() else {
            self.frame_svg = Some(handler);
            return;
        };
        let mut next = BTreeMap::new();
        let mut changed = false;
        for id in super::selector::tree_order(dom, 0, true) {
            if dom.tag(id) != Some(Tag::Svg) || layout::is_inside_svg(dom, id) {
                continue;
            }
            let color = self.resolved_style_ref(id).map(|style| style.color);
            let Some(source) = (handler.markup)(dom, id, color) else {
                continue;
            };
            let hash = source
                .as_bytes()
                .iter()
                .fold(0xcbf29ce484222325u64, |hash, byte| {
                    (hash ^ *byte as u64).wrapping_mul(0x100000001b3)
                });
            let key = layout::svg_inline_key(id);
            if handler.hashes.get(&id) == Some(&hash) && self.images.has_pixels_for(&key) {
                next.insert(id, hash);
                continue;
            }
            if let Some((pixels, w, h)) = (handler.decode)(source.as_bytes()) {
                self.images.add(key, pixels, w, h);
                next.insert(id, hash);
                changed = true;
            }
        }
        for id in handler.hashes.keys() {
            if !next.contains_key(id) {
                self.images.remove(&layout::svg_inline_key(*id));
                changed = true;
            }
        }
        handler.hashes = next;
        self.frame_svg = Some(handler);
        if changed {
            self.relayout();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;
    use core::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn positioned_images_and_charts_preserve_their_intrinsic_width() {
        let mut page = WebView::new_headless(820, 520);
        page.set_html_no_js(
            r#"
            <body><div style="width:800px;height:500px;position:relative">
                <svg width="800" height="500" style="position:absolute"><path d="M1 1L4 4"/></svg>
                <img width="80" height="30" style="position:absolute">
                <canvas width="360" height="120" style="position:absolute"></canvas>
            </div></body>
        "#,
        );
        page.relayout();
        for (selector, w, h) in [("svg", 800, 500), ("img", 80, 30), ("canvas", 360, 120)] {
            let id = crate::js::query_selector(page.dom().unwrap(), selector).unwrap();
            let (_, _, width, height) = page.node_bounds(id).unwrap();
            assert_eq!((width, height), (w, h), "{selector}");
        }
    }

    #[test]
    fn updated_and_detached_svg_roots_are_reflected_in_the_image_cache() {
        static DECODE_COUNT: AtomicUsize = AtomicUsize::new(0);
        let mut page = WebView::new_headless(160, 80);
        page.set_url("https://example.test/chart");
        page.set_html_dom_only("<body><main></main></body>");
        page.set_frame_svg_renderer(
            |dom, id, _| {
                let path = *dom.get(id).children.first()?;
                dom.attr(path, "fill").map(ToString::to_string)
            },
            |src| {
                DECODE_COUNT.fetch_add(1, Ordering::Relaxed);
                let color = if src == b"red" {
                    0xffff0000
                } else {
                    0xff0000ff
                };
                Some((alloc::vec![color;32*16], 32, 16))
            },
        );
        page.execute_js(&[String::from(
            r#"
          const svgNS = "http://www.w3.org/2000/svg";
          const figure = document.createElementNS(svgNS, "svg");
          figure.setAttribute("width","32");
          figure.setAttribute("height","16");
          const path = document.createElementNS(svgNS, "path");
          path.setAttribute("fill","red");
          figure.appendChild(path);
          document.querySelector("main").appendChild(figure);
        "#,
        )]);
        page.relayout();
        page.refresh_frame_svgs();
        page.refresh_frame_svgs();
        let id = crate::js::query_selector(page.dom().unwrap(), "svg").unwrap();
        let key = layout::svg_inline_key(id);
        assert!(page.has_decoded_image(&key));
        assert_eq!(DECODE_COUNT.load(Ordering::Relaxed), 1);
        for (code, expected) in [
            (None, 0xffff0000),
            (Some("path.setAttribute('fill','blue')"), 0xff0000ff),
        ] {
            if let Some(code) = code {
                page.execute_js(&[String::from(code)]);
                page.refresh_frame_svgs();
            }
            page.render_viewport_at(0);
            let mut pixels = alloc::vec![0;160*80];
            page.snapshot_viewport_pixels(&mut pixels, 160, 80, 0);
            assert!(pixels.iter().filter(|&&px| px == expected).count() >= 100);
        }
        assert_eq!(DECODE_COUNT.load(Ordering::Relaxed), 2);
        page.execute_js(&[String::from("figure.remove()")]);
        page.refresh_frame_svgs();
        assert!(!page.has_decoded_image(&key));
    }
}
