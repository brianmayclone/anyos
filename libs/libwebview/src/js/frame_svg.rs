//! Inline SVGs and embedded images in headless child documents. The embedder
//! supplies its markup and raster backends. Callbacks must not navigate the page.
use crate::{
    dom::{Dom, Tag},
    inline_svg, layout, WebView,
};
use alloc::{collections::{BTreeMap, BTreeSet}, string::String, vec::Vec};

type Markup = fn(&Dom, usize, Option<u32>) -> Option<String>;
type DataImage = fn(&str) -> Option<(Vec<u32>, u32, u32)>;
type Decode = fn(&[u8]) -> Option<(Vec<u32>, u32, u32)>;

pub(crate) struct FrameSvg {
    markup: Markup,
    decode: Decode,
    data_image: Option<DataImage>,
    hashes: BTreeMap<usize, Known>,
    /// Nodes that are an SVG or show an image, connected or not.
    found: BTreeSet<usize>,
    /// The nodes and styles `found` was made from.
    seen: crate::nodes::Seen,
    pass: u64,
}

/// What the pixels of an SVG were made from.
#[derive(Clone)]
struct Known {
    /// Its nodes and colour, see `state`.
    state: u64,
    paint: Option<inline_svg::PaintKey>,
    markup: u64,
}

fn mix(hash: u64, value: u64) -> u64 {
    (hash ^ value).wrapping_mul(0x9e3779b97f4a7c15).rotate_left(29)
}

/// A number that changes with everything the markup of an SVG depends on.
fn state(dom: &Dom, id: usize, color: Option<u32>) -> u64 {
    let marks = dom.nodes.marks();
    let mut hash = color.map_or(1, |color| mix(2, color as u64));
    let mut pending = alloc::vec![id];
    while let Some(id) = pending.pop() {
        hash = mix(hash, marks[id]);
        // Text outlines can change when a font finishes loading even if
        // the document and its styles have stayed the same.
        if dom.raw_tag_name(id).is_some_and(|name| name.eq_ignore_ascii_case("text")) {
            hash = mix(hash, crate::font_generation());
        }
        pending.extend_from_slice(&dom.nodes[id].children);
    }
    hash
}

/// Whether a walk from the root comes to the node. The content of templates
/// is no part of the document.
fn is_connected(dom: &Dom, mut id: usize) -> bool {
    while let Some(parent) = dom.nodes[id].parent {
        if dom.tag(parent) == Some(Tag::Template) {
            return false;
        }
        id = parent;
    }
    id == 0
}

/// What the page has to do for its new images.
#[derive(Default, Debug, PartialEq)]
pub(super) struct NewImages {
    /// Lay out again: some of them have a size of their own on the page.
    pub(super) sized: bool,
    /// Paint again. Images of backgrounds and masks fill boxes that exist.
    pub(super) painted: bool,
}

impl WebView {
    /// Supply raw markup before resolving CSS variables and currentColor. A script
    /// can create an SVG or replace a path long after the document was loaded.
    pub fn set_frame_svg_renderer(&mut self, markup: Markup, decode: Decode) {
        self.set_frame_image_renderers(markup, decode, None);
    }

    /// The optional data URI decoder runs on the child document's worker.
    /// It must return pixels directly, without accessing the outer tab.
    pub fn set_frame_image_renderers(
        &mut self,
        markup: Markup,
        decode: Decode,
        data_image: Option<DataImage>,
    ) {
        self.frame_svg = Some(FrameSvg {
            data_image,
            markup,
            decode,
            hashes: BTreeMap::new(),
            found: BTreeSet::new(),
            seen: Default::default(),
            pass: 0,
        });
    }

    /// Keep a fingerprint only for connected SVG roots. Never retain all the
    /// old charts, or rasterize every child of a nested SVG as a separate image.
    pub fn refresh_frame_svgs(&mut self) {
        let new = self.update_frame_svgs();
        if new.sized || new.painted {
            self.relayout();
        }
    }

    /// Prepare the images of this document that have none yet.
    pub(super) fn update_frame_svgs(&mut self) -> NewImages {
        let mut new = NewImages::default();
        let Some(mut handler) = self.frame_svg.take() else {
            return new;
        };
        let Some(dom) = self.dom_val.as_ref() else {
            self.frame_svg = Some(handler);
            return new;
        };
        let mut next = BTreeMap::new();
        let mut missing = Vec::new();
        // Lists repeat one icon many times.
        let mut by_markup: Option<BTreeMap<u64, usize>> = None;
        let loads = handler.data_image.is_some() || self.loads_late();
        let generated = &self.resolved_pseudo_styles;
        // This runs for every picture of the frame. Only few nodes have an
        // image, and only nodes that changed can become one of them.
        let altered = handler.seen.update(dom);
        let (pass, replaced) = self.style_reuse.last_pass();
        let known = self.style_reuse.holds(&self.resolved_styles_cache);
        let restyled = match replaced {
            _ if !known || handler.pass == 0 => None,
            _ if pass == handler.pass => Some(&[][..]),
            replaced if pass == handler.pass + 1 => replaced,
            _ => None,
        };
        handler.pass = if known { pass } else { 0 };
        let all_styles = &self.resolved_styles_cache;
        let styles_of = |id: usize| [
            all_styles.get(id),
            generated.before.get(id).and_then(|s| s.as_deref()),
            generated.after.get(id).and_then(|s| s.as_deref()),
        ];
        // An SVG, or something that can show an image.
        let has_image = |id: usize, tag: Tag| loads
            && (matches!(tag, Tag::Img | Tag::Unknown)
                || styles_of(id).iter().flatten().any(|style| style.image_urls(None).next().is_some()));
        let shows = |id: &usize| dom.nodes.get(*id).and_then(|_| dom.tag(*id))
            .is_some_and(|tag| tag == Tag::Svg || has_image(*id, tag));
        match (altered, restyled) {
            (Some(altered), Some(restyled)) => {
                handler.found.extend(altered.into_iter().filter(shows));
                handler.found.extend(restyled.iter().map(|(id, _)| *id).filter(shows));
                for generated in [&generated.before, &generated.after] {
                    handler.found.extend(generated.iter().enumerate().filter(|(_, style)| style.is_some()).map(|(id, _)| id).filter(shows));
                }
            }
            _ => handler.found = (0..dom.nodes.len()).filter(shows).collect(),
        }
        let candidates: Vec<usize> = handler.found.iter().copied().collect();
        for id in candidates {
            let Some(tag) = dom.nodes.get(id).and_then(|_| dom.tag(id)) else {
                handler.found.remove(&id);
                continue;
            };
            let styles = styles_of(id);
            let has_image = has_image(id, tag);
            if tag != Tag::Svg && !has_image {
                handler.found.remove(&id);
                continue;
            }
            if !is_connected(dom, id) {
                continue;
            }
            if has_image {
                for (source, sized) in styles.into_iter().flatten()
                    .flat_map(|style| style.image_urls(None).map(|(src, _)| (src, style.generated.content_url.as_deref() == Some(src))))
                    .chain(dom.image_source(id).map(|src| (src.url, true)))
                {
                    if !source.starts_with("data:") {
                        missing.push(String::from(source));
                        continue;
                    }
                    if !source.starts_with("data:image/") || self.images.has_pixels_for(source) {
                        continue;
                    }
                    if let Some((pixels, w, h)) = handler.data_image.and_then(|decode| decode(source)) {
                        self.images.add(String::from(source), pixels, w, h);
                        new.painted = true;
                        new.sized |= sized;
                    }
                }
            }
            if tag != Tag::Svg || layout::is_inside_svg(dom, id) {
                continue;
            }
            let color = self.resolved_style_ref(id).map(|style| style.color);
            let key = layout::svg_inline_key(id);
            // The subtree marks already cover the raw markup. Also track the
            // surrounding selector tree, style sheets and viewport, without
            // serializing every unchanged icon on each frame.
            let state = state(dom, id, color);
            let paint = inline_svg::PaintKey::prepared(
                self, id, "", color, inline_svg::raster_target(self, id), 0,
            );
            if let Some(known) = handler.hashes.get(&id).filter(|known| {
                known.state == state && paint.is_some() && known.paint == paint
            }) {
                if self.images.has_pixels_for(&key) {
                    next.insert(id, known.clone());
                    continue;
                }
            }
            let Some(raw) = (handler.markup)(dom, id, color) else {
                continue;
            };
            let source = inline_svg::apply_svg_paints(self, id, raw);
            let source = inline_svg::apply_svg_inherited_color(source, color);
            let hash = source
                .as_bytes()
                .iter()
                .fold(0xcbf29ce484222325u64, |hash, byte| {
                    (hash ^ *byte as u64).wrapping_mul(0x100000001b3)
                });
            if handler.hashes.get(&id).is_some_and(|known| known.markup == hash) && self.images.has_pixels_for(&key) {
                next.insert(id, Known { state, paint, markup: hash });
                continue;
            }
            let by_markup = by_markup.get_or_insert_with(||
                handler.hashes.iter().map(|(&id, known)| (known.markup, id)).collect());
            let known = by_markup
                .get(&hash)
                .and_then(|&other| self.images.peek(&layout::svg_inline_key(other)))
                .filter(|image| image.has_pixels())
                .map(|image| (Vec::clone(&image.pixels), image.width, image.height));
            if let Some((pixels, w, h)) = known.or_else(|| (handler.decode)(source.as_bytes())) {
                by_markup.insert(hash, id);
                self.images.add(key, pixels, w, h);
                next.insert(id, Known { state, paint, markup: hash });
                new.sized = true;
            }
        }
        for id in handler.hashes.keys() {
            if !next.contains_key(id) {
                self.images.remove(&layout::svg_inline_key(*id));
                new.sized = true;
            }
        }
        handler.hashes = next;
        self.frame_svg = Some(handler);
        for source in missing {
            if !self.images.has_pixels_for(&source) {
                self.want_late_image(&source);
            }
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;
    use core::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn child_svg_follows_page_rules_and_ancestor_changes() {
        let mut page = WebView::new_child_frame(240, 96);
        page.set_html_no_js(r#"<style>
            :root { --ink:#0077ff } .dot {fill:#0077ff}
            .done .dot {display:none}
            </style><main><svg width="32" height="16">
            <circle class="dot"/><circle fill="var(--ink)"/></svg></main>"#);
        page.set_frame_svg_renderer(
            |dom, id, _| Some(inline_svg::document(core::iter::empty(), &inline_svg::inner_markup(dom, id)?)),
            |bytes| {
                let svg = core::str::from_utf8(bytes).unwrap();
                assert_eq!(svg.matches("#0077ff").count(), 2, "{svg}");
                let hidden = svg.contains("display=\"none\"");
                Some((alloc::vec![if hidden { 0 } else { 0xff0077ff }], 1, 1))
            },
        );
        let id = crate::js::query_selector(page.dom().unwrap(), "svg").unwrap();
        let key = layout::svg_inline_key(id);
        page.refresh_frame_svgs();
        assert_eq!(page.images.peek(&key).unwrap().pixels[0], 0xff0077ff);
        assert_eq!(page.update_frame_svgs(), NewImages::default());
        page.execute_js(&[String::from("document.querySelector('main').className='done'")]);
        page.refresh_frame_svgs();
        assert_eq!(page.images.peek(&key).unwrap().pixels[0], 0);
    }

    #[test]
    fn only_images_with_a_size_ask_for_a_layout() {
        let style = "url(data:image/png,x)";
        for (html, sized) in [
            (format!("<b style='background-image:{style}'>a</b>"), false),
            (format!("<b style='-webkit-mask-image:{style}'>a</b>"), false),
            (format!("<style>b::before {{ content: {style} }}</style><b>a</b>"), true),
            ("<img src='data:image/png,x'>".to_string(), true),
        ] {
            let mut page = WebView::new_child_frame(240, 96);
            page.set_html_no_js(&html);
            page.set_frame_image_renderers(|_, _, _| None, |_| None, Some(|_| Some((alloc::vec![0; 4], 2, 2))));
            assert_eq!(page.update_frame_svgs(), NewImages { sized, painted: true }, "{html}");
            assert_eq!(page.update_frame_svgs(), NewImages::default(), "{html}");
        }
    }

    #[test]
    fn embedded_backgrounds_in_child_documents_decode_once_and_paint() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        let mut page = WebView::new_child_frame(240, 96);
        page.set_html_no_js(
            r#"
            <style>
                a {display:inline-block;width:40px;height:16px;
                    background-image:url("data:image/svg+xml,%3Csvg%2F%3E")}
            </style>
            <a></a><a></a><img src="https://example.test/other.png">
            <div style="background-image:url(https://example.test/banner.png)"></div>
        "#,
        );
        page.set_frame_image_renderers(
            |_, _, _| None,
            |_| None,
            Some(|url| {
                assert_eq!(url, "data:image/svg+xml,%3Csvg%2F%3E");
                CALLS.fetch_add(1, Ordering::Relaxed);
                Some((alloc::vec![0xffaabbcc; 40*16], 40, 16))
            }),
        );
        page.refresh_frame_svgs();
        page.refresh_frame_svgs();
        assert_eq!(CALLS.load(Ordering::Relaxed), 1);
        page.render_viewport_at(0);
        let mut pixels = alloc::vec![0;240*96];
        page.snapshot_viewport_pixels(&mut pixels, 240, 96, 0);
        assert!(pixels.iter().filter(|&&px| px == 0xffaabbcc).count() >= 2 * 40 * 16);
    }

    #[test]
    fn images_of_changed_nodes_and_styles_are_found_later() {
        let mut page = WebView::new_child_frame(240, 96);
        page.set_html_no_js("<style>.a{background-image:url('data:image/png;base64,QQ==')}\
            .b::after{content:'x';background-image:url('data:image/png;base64,Qg==')}</style><body><p>1</p><p>2</p></body>");
        page.set_frame_image_renderers(|_, _, _| None, |_| None, Some(|_| Some((alloc::vec![1], 1, 1))));
        page.refresh_frame_svgs();
        for (code, source) in [
            ("document.querySelector('p').className = 'a'", "data:image/png;base64,QQ=="),
            ("document.querySelector('p').className = 'b'", "data:image/png;base64,Qg=="),
            ("const i = document.createElement('img'); i.src = 'data:image/png;base64,Qw=='; document.body.append(i)", "data:image/png;base64,Qw=="),
        ] {
            assert!(!page.has_decoded_image(source));
            page.execute_js(&[String::from(code)]);
            page.relayout();
            page.refresh_frame_svgs();
            assert!(page.has_decoded_image(source), "{code}");
            page.refresh_frame_svgs();
        }
        let found = &page.frame_svg.as_ref().unwrap().found;
        assert!(found.len() == 2, "{found:?}");
    }

    #[test]
    fn centered_svg_background_preserves_its_viewbox_inside_a_clipped_link() {
        let mut page = WebView::new_child_frame(120, 60);
        page.set_html_no_js(
            r#"
            <style>
                body {margin:0}
                a {display:block;width:40px;height:16px;overflow:hidden;text-indent:-9999px;
                    background-image:url("data:image/svg+xml,%3Csvg%2F%3E");
                    background-position:center;background-size:40px 20px}
            </style>
            <body><a>Placeholder</a></body>
        "#,
        );
        page.set_frame_image_renderers(
            |_, _, _| None,
            |_| None,
            Some(|_| Some((alloc::vec![0xffaabbcc; 40*12], 40, 12))),
        );
        page.refresh_frame_svgs();
        page.render_viewport_at(0);
        let mut pixels = alloc::vec![0;120*60];
        page.snapshot_viewport_pixels(&mut pixels, 120, 60, 0);
        let rows: Vec<_> = (0..20)
            .filter(|y| pixels[y * 120 + 15] == 0xffaabbcc)
            .collect();
        assert_eq!(rows, (2..14).collect::<Vec<_>>());
    }

    #[test]
    fn inline_generated_icon_shares_the_label_line_in_a_child_frame() {
        let mut page = WebView::new_child_frame(180, 90);
        page.set_html_no_js(r#"
            <style>
                body {margin:0}
                button {display:block;appearance:none;width:150px;line-height:20px;
                    padding:0;border:0;text-align:center;background:#ff0000}
                button::after {content:"";display:inline-block;width:12px;height:12px;
                    margin-left:4px;background-image:url("data:image/svg+xml,%3Csvg%2F%3E")}
            </style>
            <body><button>Go</button></body>
        "#);
        page.set_frame_image_renderers(
            |_, _, _| None,
            |_| None,
            Some(|_| Some((alloc::vec![0xff00ff00; 144], 12, 12))),
        );
        page.refresh_frame_svgs();
        page.render_viewport_at(0);
        let mut pixels = alloc::vec![0; 180 * 90];
        page.snapshot_viewport_pixels(&mut pixels, 180, 90, 0);
        let icon: Vec<_> = pixels.iter().enumerate()
            .filter_map(|(i, &color)| (color == 0xff00ff00).then_some((i % 180, i / 180)))
            .collect();
        assert_eq!(icon.len(), 144);
        assert!(icon.iter().all(|&(x, y)| x > 72 && x < 110 && y < 20));
    }

    #[test]
    fn invert_filters_compose_and_do_not_leak_to_siblings() {
        let mut page = WebView::new_child_frame(120, 60);
        page.set_html_no_js(r#"
            <style>body{margin:0}a{display:block;width:40px;height:12px;background:red}</style>
            <body><a style="filter:invert()"></a>
            <div style="filter:invert(25%)"><a></a></div>
            <div style="filter:invert(1)"><a style="filter:invert(1)"></a></div>
            <a style="filter:invert(1) invert(1)"></a><a></a></body>
        "#);
        page.render_viewport_at(0);
        let mut pixels = alloc::vec![0; 120 * 60];
        page.snapshot_viewport_pixels(&mut pixels, 120, 60, 0);
        let samples = [6, 18, 30, 42, 54].map(|y| pixels[y * 120 + 5]);
        assert_eq!(samples, [0xff00ffff, 0xffbf4040, 0xffff0000, 0xffff0000, 0xffff0000]);
    }

    #[test]
    fn colour_filters_run_in_the_order_of_their_value() {
        let mut page = WebView::new_child_frame(120, 84);
        page.set_html_no_js(r#"
            <style>body{margin:0}a{display:block;width:40px;height:12px;background:#c06030}</style>
            <body><a style="filter:sepia(1)"></a><a style="filter:contrast(40%)"></a>
            <a style="filter:hue-rotate(90deg)"></a><a style="filter:brightness(0) invert(1)"></a>
            <a style="filter:invert(57%) sepia(33%) saturate(6194%) hue-rotate(333deg) brightness(100%) contrast(90%)"></a>
            <a style="filter:invert(1) bogus(1)"></a>
            <div style="filter:grayscale(1)"><a style="filter:drop-shadow(0 0 1px rgba(0,0,0,0)) opacity(40%)"></a></div></body>
        "#);
        page.render_viewport_at(0);
        let mut pixels = alloc::vec![0; 120 * 84];
        page.snapshot_viewport_pixels(&mut pixels, 120, 84, 0);
        let expected = [[158, 141, 110], [153, 115, 96], [48, 140, 34], [255, 255, 255], [120, 178, 13], [192, 96, 48], [113, 113, 113]];
        for (row, expected) in expected.into_iter().enumerate() {
            let pixel = pixels[(row * 12 + 6) * 120 + 5];
            let color = [16, 8, 0].map(|shift| (pixel >> shift & 255) as i32);
            assert!(pixel >> 24 == if row == 6 { 102 } else { 255 } && color.iter().zip(expected).all(|(a, b): (_, i32)| (a - b).abs() < 2), "row {row}: {pixel:08x} {color:?}");
        }
    }

    #[test]
    fn inline_elements_paint_gradients() {
        let mut page = WebView::new_child_frame(120, 40);
        page.set_html_no_js("<style>body{margin:0;font-size:20px;line-height:40px}</style><body>\
            <a style='background:linear-gradient(red,red) 0 100%/100% 3px no-repeat'>xxxx</a></body>");
        page.render_viewport_at(0);
        let mut pixels = alloc::vec![0; 120 * 40];
        page.snapshot_viewport_pixels(&mut pixels, 120, 40, 0);
        let red = pixels.chunks(120).filter(|row| row[..10].iter().all(|px| px & 0xFFFFFF == 0xFF0000)).count();
        assert_eq!(red, 3);
    }

    #[test]
    fn arrows_made_of_borders_point_away_from_their_side() {
        let mut page = WebView::new_child_frame(80, 20);
        page.set_html_no_js("<style>body{margin:0}i{position:absolute;top:0;width:0;height:0;border:10px solid transparent}</style>\
            <body><i style='left:0;border-top-color:red'></i><i style='left:20px;border-bottom-color:red'></i>\
            <i style='left:40px;border-left-color:red'></i><i style='left:60px;border-right-color:red'></i></body>");
        page.render_viewport_at(0);
        let mut pixels = alloc::vec![0; 80 * 20];
        page.snapshot_viewport_pixels(&mut pixels, 80, 20, 0);
        // Top, right, bottom and left part of each box.
        for (at, side) in [0, 2, 3, 1].into_iter().enumerate() {
            let red = [(10, 2), (17, 10), (10, 17), (2, 10)].map(|(x, y)| pixels[y * 80 + at * 20 + x] & 0xFFFFFF == 0xFF0000);
            assert_eq!(red, core::array::from_fn(|i| i == side), "box {at}");
        }
    }

    #[test]
    fn grayscale_filters_child_icons_without_altering_shared_pixels() {
        let mut page = WebView::new_child_frame(120, 60);
        page.set_html_no_js(
            r#"
            <style>
                body {margin:0}
                a {display:block;width:40px;height:12px;
                    background-image:url("data:image/svg+xml,%3Csvg%2F%3E")}
            </style>
            <body><a style="filter:grayscale(1)"></a>
            <div style="filter:grayscale(50%)"><a></a></div>
            <a></a></body>
        "#,
        );
        page.set_frame_image_renderers(
            |_, _, _| None,
            |_| None,
            Some(|_| Some((alloc::vec![0xffff0000; 40*12], 40, 12))),
        );
        page.refresh_frame_svgs();
        page.render_viewport_at(0);
        let mut pixels = alloc::vec![0;120*60];
        page.snapshot_viewport_pixels(&mut pixels, 120, 60, 0);
        assert_eq!(pixels[6 * 120 + 5], 0xff363636);
        assert_eq!(pixels[18 * 120 + 5], 0xff9b1b1b);
        assert_eq!(pixels[30 * 120 + 5], 0xffff0000);
    }

    #[test]
    fn child_rechecks_image_sources_after_script_changes() {
        let mut page = WebView::new_child_frame(240, 96);
        page.set_html_no_js("<body><img src='data:image/png;base64,QQ=='></body>");
        page.set_frame_image_renderers(
            |_, _, _| None,
            |_| None,
            Some(|url| Some((alloc::vec![if url.ends_with("QQ==") { 1 } else { 2 }], 1, 1))),
        );
        page.refresh_frame_svgs();
        assert!(page.has_decoded_image("data:image/png;base64,QQ=="));
        page.execute_js(&[String::from(
            "document.querySelector('img').setAttribute('src','data:image/png;base64,Qg==')",
        )]);
        page.refresh_frame_svgs();
        assert_eq!(
            page.images
                .get_ref("data:image/png;base64,Qg==")
                .unwrap()
                .pixels[0],
            2
        );
    }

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
