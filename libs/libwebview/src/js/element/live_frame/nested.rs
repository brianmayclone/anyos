//! Pages embedded in embedded pages. Consent dialogs come this way: a frame
//! of the site that holds a frame of the provider.
//!
//! The embedder looks for frames, fetches them and hands them over here. A
//! place is the chain of frame elements that leads to a page.
use super::*;
use alloc::vec::Vec;

/// Frames in frames of the page. Advertising nests them without end.
const DEPTH: usize = 3;

/// A frame that arrived while a worker held the document.
pub(crate) struct Waiting {
    within: Vec<usize>,
    id: usize,
    src: String,
    requested_url: String,
    pixels: Vec<u32>,
    size: (u32, u32),
    page: Option<Box<WebView>>,
}

impl WebView {
    /// Places of embedded pages that have changed since the last call and may
    /// hold new frames.
    pub fn changed_embedded_pages(&mut self) -> Vec<Vec<usize>> {
        let mut found = Vec::new();
        self.note_changed(&mut Vec::new(), &mut found);
        found
    }

    fn note_changed(&mut self, place: &mut Vec<usize>, found: &mut Vec<Vec<usize>>) {
        if place.len() + 1 >= DEPTH {
            return;
        }
        for (&id, frame) in &mut self.js_runtime.live_frames {
            place.push(id);
            let now = (frame.page.dom().map_or(0, |dom| dom.nodes.len()), frame.page.layouts);
            if core::mem::replace(&mut frame.searched, now) != now {
                found.push(place.clone());
            }
            frame.page.note_changed(place, found);
            place.pop();
        }
    }

    /// The page at a place, this one if it is empty.
    pub fn embedded_page(&self, within: &[usize]) -> Option<&WebView> {
        within.iter().try_fold(self, |page, id| Some(&*page.js_runtime.live_frames.get(id)?.page))
    }

    /// Show a fetched frame of an embedded page and bring it to life.
    pub fn complete_embedded_frame(
        &mut self,
        within: &[usize],
        id: usize,
        src: &str,
        requested_url: &str,
        pixels: Vec<u32>,
        size: (u32, u32),
        page: Option<Box<WebView>>,
    ) -> bool {
        let Some(dom) = self.dom_val.as_ref() else {
            self.waiting_embedded.push(Waiting {
                within: within.into(), id, src: src.into(), requested_url: requested_url.into(), pixels, size, page,
            });
            return true;
        };
        let Some((&first, rest)) = within.split_first() else {
            let valid = self.dom().is_some_and(|dom| valid_frame_target(dom, id, src));
            if valid {
                self.add_image(&crate::iframe_snapshot_key(id), pixels, size.0, size.1);
                if let Some(page) = page {
                    self.complete_frame_navigation(id, src, requested_url, page);
                }
                self.repaint_from_cached_layout();
            }
            return valid;
        };
        let Some(frame) = self.js_runtime.live_frames.get_mut(&first) else { return false };
        if !frame.attached(dom, first) || !frame.page.complete_embedded_frame(rest, id, src, requested_url, pixels, size, page) {
            return false;
        }
        frame.dirty = true;
        self.update_child_pixels();
        true
    }

    /// Hand over what arrived while the document was away.
    pub(crate) fn take_in_embedded(&mut self) {
        for w in core::mem::take(&mut self.waiting_embedded) {
            self.complete_embedded_frame(&w.within, w.id, &w.src, &w.requested_url, w.pixels, w.size, w.page);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(url: &str, html: &str, script: &str) -> Box<WebView> {
        let mut page = WebView::new_headless(300, 150);
        page.set_url(url);
        page.set_html_dom_only(html);
        page.enable_frame_messaging();
        page.execute_js(&[script.into()]);
        Box::new(page)
    }

    fn iframe(page: &WebView) -> usize {
        let dom = page.dom().unwrap();
        (0..dom.nodes.len()).find(|&n| dom.tag(n) == Some(Tag::Iframe)).unwrap()
    }

    /// A site, its frame, and the frame of a provider in that.
    fn site() -> (WebView, usize, usize) {
        let (mut site, outer) = super::super::tests::parent();
        site.eval_js_for_devtools("f.onload = null; addEventListener('message', e => globalThis.heard = e.data)");
        let middle = page("https://other.test/a.html", "<body style='margin:0'><p>x</p></body>",
            "const g = document.createElement('iframe'); g.src = 'https://third.test/b.html'; g.style.cssText = 'display:block;width:300px;height:150px;border:0';
             document.body.prepend(g); addEventListener('message', e => parent.postMessage('via ' + e.data, '*'))");
        assert!(site.complete_frame_navigation(outer, "input.html", "https://other.test/a.html", middle));
        site.run_timers_with_budget(16, 32);
        assert_eq!(site.changed_embedded_pages(), [[outer]]);
        let inner = iframe(site.embedded_page(&[outer]).unwrap());
        (site, outer, inner)
    }

    fn provider() -> Box<WebView> {
        page("https://third.test/b.html", "<body style='margin:0;background:#ff0000'><b>OK</b></body>", "parent.postMessage('hello', '*')")
    }

    fn check(mut site: WebView, outer: usize, inner: usize) {
        for _ in 0..8 {
            site.run_timers_with_budget(16, 32);
        }
        assert_eq!({ site.eval_js_for_devtools("heard"); site.js_console().last().cloned().unwrap() }, "< via hello");
        assert!(site.embedded_page(&[outer, inner]).is_some());
        let picture = site.images.peek(&crate::iframe_snapshot_key(outer)).unwrap();
        assert_eq!(picture.pixels[100 * 300 + 200], 0xFFFF0000, "the inner page is not in the picture");
    }

    #[test]
    fn a_frame_in_a_frame_talks_and_shows() {
        let (mut site, outer, inner) = site();
        assert!(site.complete_embedded_frame(&[outer], inner, "https://third.test/b.html", "https://third.test/b.html",
            alloc::vec![0xFFFF0000; 300 * 150], (300, 150), Some(provider())));
        check(site, outer, inner);
    }

    #[test]
    fn it_may_arrive_while_a_worker_has_the_document() {
        let (mut site, outer, inner) = site();
        let state = site.take_js_execution_state().unwrap();
        assert!(site.complete_embedded_frame(&[outer], inner, "https://third.test/b.html", "https://third.test/b.html",
            alloc::vec![0xFFFF0000; 300 * 150], (300, 150), Some(provider())));
        site.finish_js_execution_state(state);
        check(site, outer, inner);
    }

    #[test]
    fn a_frame_nobody_asked_for_stays_out() {
        let (mut site, outer, inner) = site();
        let mut give = |within: &[usize], id, src: &str| site.complete_embedded_frame(within, id, src, src, alloc::vec![0; 4], (2, 2), Some(provider()));
        assert!(!give(&[outer], inner, "https://third.test/else.html"));
        assert!(!give(&[outer, inner], 3, "https://third.test/b.html"));
        assert!(!give(&[outer + 1], inner, "https://third.test/b.html"));
    }
}
