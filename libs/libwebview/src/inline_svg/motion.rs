//! SVG shapes have no layout box. Their animation samples belong to the
//! containing drawing, which may be cached independently of page layout.
use crate::{css::{CssValue, Declaration, Property}, dom::{Dom, Tag}, WebView};
use alloc::{collections::{BTreeMap, BTreeSet}, vec::Vec};

type Samples = BTreeMap<usize, Vec<(Property, CssValue)>>;

#[derive(Default)]
pub(crate) struct Motion {
    roots: BTreeMap<usize, Samples>,
    changed: BTreeSet<usize>,
    revisions: BTreeMap<usize, u64>,
    serial: u64,
}

impl Motion {
    pub(crate) fn update<'a>(&mut self, dom: &Dom, frames: impl Iterator<Item = (usize, &'a Vec<Declaration>)>) {
        let mut next = BTreeMap::<usize, Samples>::new();
        for (id, declarations) in frames {
            if declarations.is_empty() || dom.tag(id) != Some(Tag::Unknown) {
                continue;
            }
            let mut parent = dom.nodes[id].parent;
            let mut root = None;
            while let Some(node) = parent {
                if dom.tag(node) == Some(Tag::Svg) {
                    root = Some(node);
                }
                parent = dom.nodes[node].parent;
            }
            let Some(root) = root else { continue };
            if !dom.is_connected(root) { continue; }
            for d in declarations {
                if matches!(d.property, Property::Opacity | Property::SvgLook(_)) {
                    // On the last tick the same value can be both current and held.
                    let values = next.entry(root).or_default().entry(id).or_default();
                    if let Some((_, value)) = values.iter_mut().find(|(p, _)| p == &d.property) {
                        value.clone_from(&d.value);
                    } else {
                        values.push((d.property.clone(), d.value.clone()));
                    }
                }
            }
        }
        for (&root, samples) in &next {
            if self.roots.get(&root) != Some(samples) {
                self.serial = self.serial.wrapping_add(1);
                self.revisions.insert(root, self.serial);
                self.changed.insert(root);
            }
        }
        for root in self.roots.keys().filter(|root| !next.contains_key(root)) {
            self.revisions.remove(root);
            self.changed.insert(*root);
        }
        self.roots = next;
    }

    pub(super) fn revision(&self, root: usize) -> Option<u64> {
        self.revisions.get(&root).copied()
    }

    pub(super) fn value(&self, root: usize, node: usize, property: &Property) -> Option<&CssValue> {
        self.roots.get(&root)?.get(&node)?.iter().rev().find(|(p, _)| p == property).map(|(_, v)| v)
    }
}

impl WebView {
    /// Inline drawings which need re-rasterization since the previous sample.
    pub fn take_changed_svg_roots(&mut self) -> Vec<usize> {
        let Some(dom) = self.dom_val.as_ref() else { return Vec::new() };
        core::mem::take(&mut self.svg_motion.changed).into_iter()
            .filter(|&id| dom.tag(id) == Some(Tag::Svg) && dom.is_connected(id))
            .collect()
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::{WebView, inline_svg::{self, PaintKey}, js::query_selector};

    fn markup(view: &WebView, root: usize) -> alloc::string::String {
        let inner = inline_svg::inner_markup(view.dom().unwrap(), root).unwrap();
        inline_svg::apply_svg_paints(view, root, inline_svg::document(core::iter::empty(), &inner))
    }

    #[test]
    fn only_animated_drawings_change_and_important_paint_wins() {
        let mut view = WebView::new_headless(400, 200);
        view.set_html_no_js(r#"<style>
        path {opacity:0; stroke-dashoffset:40}
        .run path {animation:draw 400ms linear forwards}
        .keep {stroke-dashoffset:30!important}
        @keyframes draw {from {opacity:0;stroke-dashoffset:40} to {opacity:1;stroke-dashoffset:0}}
        </style><svg class="run"><path/><path class="keep"/></svg><svg id="still"><path/></svg>"#);
        let id = query_selector(view.dom().unwrap(), "svg").unwrap();
        let other = query_selector(view.dom().unwrap(), "#still").unwrap();
        let key = |page: &WebView, root| PaintKey::new(page, root, "", None, None).unwrap();
        let before = key(&view, id);
        let still = key(&view, other);
        view.tick_visual_only(200);
        let halfway = markup(&view, id);
        assert!(halfway.contains("stroke-dashoffset=\"20\""), "{halfway}");
        assert!(halfway.contains("opacity=\"0.5\""), "{halfway}");
        view.tick_visual_only(300);
        let xml = markup(&view, id);
        assert!(xml.contains("stroke-dashoffset=\"0\""), "{xml}");
        assert!(xml.contains("stroke-dashoffset=\"30\""), "{xml}");
        assert_eq!(xml.matches("opacity=\"1\"").count(), 2, "{xml}");
        assert!(before != key(&view, id) && still == key(&view, other));
        assert_eq!(view.take_changed_svg_roots(), [id]);
        view.tick_visual_only(500);
        assert!(view.take_changed_svg_roots().is_empty());
        view.execute_js(&["document.querySelector('svg').classList.remove('run')".into()]);
        view.relayout();
        assert_eq!(view.take_changed_svg_roots(), [id]);
        assert!(markup(&view, id).contains("stroke-dashoffset=\"40\""));
    }

    #[test]
    fn cancelled_stroke_reverts_before_the_next_tick() {
        let mut view = WebView::new_headless(400, 200);
        view.set_html_no_js(r#"<style>
        path {stroke-dashoffset:40}
        .run path {animation:draw 400ms linear forwards}
        @keyframes draw {from {stroke-dashoffset:40px} to {stroke-dashoffset:0}}
        </style><svg class="run"><path/></svg>"#);
        let id = query_selector(view.dom().unwrap(), "svg").unwrap();
        view.tick_visual_only(100);
        assert!(markup(&view, id).contains("stroke-dashoffset=\"30\""));
        assert_eq!(view.take_changed_svg_roots(), [id]);
        view.execute_js(&["document.querySelector('svg').classList.remove('run')".into()]);
        view.relayout();
        assert_eq!(view.take_changed_svg_roots(), [id]);
        assert!(markup(&view, id).contains("stroke-dashoffset=\"40\""));
        view.tick_visual_only(500);
        assert!(view.take_changed_svg_roots().is_empty());
    }

    #[test]
    fn frame_restores_unfilled_stroke_and_reuses_the_final_picture() {
        use core::sync::atomic::{AtomicUsize, Ordering};
        static PAINTS: AtomicUsize = AtomicUsize::new(0);
        let mut page = WebView::new_child_frame(200, 80);
        page.set_html_no_js(r#"<style>
        path {stroke-dashoffset:40;animation:draw 400ms linear}
        @keyframes draw {from {stroke-dashoffset:40} to {stroke-dashoffset:0}}
        </style><svg width="48" height="48"><path/><path style="stroke-dashoffset:7!important"/></svg>"#);
        page.set_frame_svg_renderer(
            |dom, id, _| Some(inline_svg::document(core::iter::empty(), &inline_svg::inner_markup(dom, id)?)),
            |bytes| {
                let xml = core::str::from_utf8(bytes).unwrap();
                let count = PAINTS.fetch_add(1, Ordering::Relaxed);
                let offset = if count == 1 { 20 } else { 40 };
                assert!(xml.contains(&alloc::format!("stroke-dashoffset=\"{offset}\"")), "{xml}");
                assert!(xml.contains("style=\"stroke-dashoffset:7!important\""), "{xml}");
                Some((alloc::vec![0xff112233], 1, 1))
            },
        );
        page.refresh_frame_svgs();
        for step in [200, 200, 200] {
            page.tick_visual_only(step);
            page.refresh_frame_svgs();
        }
        assert_eq!(PAINTS.load(Ordering::Relaxed), 3);
    }
}
