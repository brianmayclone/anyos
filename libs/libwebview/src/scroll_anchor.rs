//! Keeping the place somebody reads at while contents above it change.
//! https://drafts.csswg.org/css-scroll-anchoring/
use crate::{
    dom::Dom,
    layout::{BoxType, LayoutBox},
    style::{ComputedStyle, Position},
    WebView,
};
use alloc::vec::Vec;

/// An element that is kept in place, and those after it in case it goes away.
const CANDIDATES: usize = 4;

/// Of a box between the kept element and the scrolled one: a script that
/// changes these moves things on purpose.
#[derive(PartialEq)]
struct Frame {
    position: Position,
    offsets: [Option<i32>; 4],
    margins: [i32; 4],
    paddings: [i32; 4],
    sizes: [Option<i32>; 6],
    limits: [i32; 2],
    shift: [i32; 7],
}

impl Frame {
    fn of(style: &ComputedStyle) -> Self {
        let effects = &style.effects;
        Self {
            position: style.position,
            offsets: [style.top, style.right_offset, style.bottom_offset, style.left_offset],
            margins: [style.margin_top, style.margin_right, style.margin_bottom, style.margin_left],
            paddings: [style.padding_top, style.padding_right, style.padding_bottom, style.padding_left],
            sizes: [style.width, style.height, style.max_width, style.max_height, style.width_pct, style.height_pct],
            limits: [style.min_width, style.min_height],
            shift: [effects.transform_tx, effects.transform_ty, effects.transform_tx_pct, effects.transform_ty_pct,
                effects.transform_sx, effects.transform_sy, effects.transform_rotate],
        }
    }
}

struct Candidate {
    node: usize,
    /// Where it was within the scrolled contents.
    y: i32,
    around: Vec<(usize, Frame)>,
}

/// What stays in place in a scrolled element, or in the page.
pub(crate) struct Anchor {
    scroller: Option<usize>,
    offset: i32,
    candidates: Vec<Candidate>,
}

struct Search<'a> {
    styles: &'a [ComputedStyle],
    view: (i32, i32),
    found: Vec<(usize, i32)>,
}

impl Search<'_> {
    fn can_hold(&self, bx: &LayoutBox, holds_absolute: bool) -> bool {
        !(bx.is_fixed || bx.is_sticky || bx.is_out_of_flow && !holds_absolute)
            && bx.node_id.and_then(|id| self.styles.get(id)).is_none_or(|style| !style.no_scroll_anchor)
    }

    /// The first elements that can be seen in full. One that is cut off only
    /// counts if nothing inside of it does.
    fn below(&mut self, bx: &LayoutBox, y: i32, holds_absolute: bool) {
        for child in bx.children.iter() {
            if self.found.len() == CANDIDATES {
                return;
            }
            let top = y + child.y;
            let (start, end) = if child.overflow_hidden { (top, top + child.height) } else {
                (top + child.subtree_top, top + child.subtree_bottom)
            };
            if end <= self.view.0 || start >= self.view.1 || start == end || !self.can_hold(child, holds_absolute) {
                continue;
            }
            let own = child.node_id.filter(|_| matches!(child.box_type, BoxType::Block | BoxType::InlineBlock));
            let count = self.found.len();
            if (own.is_none() || start < self.view.0 || end > self.view.1) && !child.overflow_hidden {
                self.below(child, top, holds_absolute || child.is_positioned);
            }
            if self.found.len() == count {
                self.found.extend(own.map(|id| (id, top)));
            }
        }
    }
}

/// Where the first box of a node is within the scrolled contents.
fn place(bx: &LayoutBox, y: i32, node: usize) -> Option<i32> {
    bx.children.iter().find_map(|child| {
        let top = y + child.y;
        if child.node_id == Some(node) {
            return Some(top);
        }
        if child.overflow_hidden { None } else { place(child, top, node) }
    })
}

/// The nodes from the kept one up to the scrolled one, both included.
fn around(dom: &Dom, node: usize, scroller: Option<usize>) -> impl Iterator<Item = usize> + '_ {
    let mut at = Some(node);
    core::iter::from_fn(move || {
        let id = at?;
        at = if Some(id) == scroller { None } else { dom.nodes.get(id)?.parent };
        Some(id)
    })
}

impl WebView {
    /// Remembers which layout the user sees, for `scroll_since`. A layout can
    /// be finished before the host has moved its view along.
    pub fn scroll_mark(&self) -> i32 {
        self.page_scroll_shifts - self.page_scroll_shift
    }

    /// Where the part of the page that was at `scroll` at the time of `mark`
    /// is now. Input that waited meant what was visible then.
    pub fn scroll_since(&self, scroll: i32, mark: i32) -> i32 {
        scroll + self.page_scroll_shifts - mark
    }

    fn anchor(&self, dom: &Dom, bx: &LayoutBox, scroller: Option<usize>, offset: i32, height: i32) -> Option<Anchor> {
        let styles = &self.resolved_styles_cache[..];
        let mut search = Search { styles, view: (offset, offset + height), found: Vec::new() };
        search.below(bx, 0, scroller.is_none() || bx.is_positioned);
        let candidates: Vec<Candidate> = search.found.into_iter().map(|(node, y)| Candidate {
            node,
            y,
            around: around(dom, node, scroller).filter_map(|id| Some((id, Frame::of(styles.get(id)?)))).collect(),
        }).collect();
        (!candidates.is_empty()).then_some(Anchor { scroller, offset, candidates })
    }

    /// Note what can be seen in all scrolled elements before a new layout.
    pub(crate) fn note_anchors(&self, dom: &Dom) -> Vec<Anchor> {
        let Some(root) = self.layout_root.as_ref() else { return Vec::new() };
        let mut anchors = Vec::new();
        if self.shown_scroll_y > 0 && self.page_scroll_request.is_none() {
            anchors.extend(self.anchor(dom, root, None, self.shown_scroll_y, self.viewport_height as i32));
        }
        for &(id, top, _) in self.scroll_offsets.iter().filter(|offset| offset.1 > 0) {
            // The box is still where it was if a script just scrolled it.
            let bx = crate::overflow_box(root, id).filter(|bx| bx.scroll_top == top);
            if let Some(bx) = bx.filter(|_| self.smooth_scrolls.iter().all(|scroll| scroll.node_id != id)) {
                anchors.extend(self.anchor(dom, bx, Some(id), top, bx.height - bx.border_bottom_width));
            }
        }
        anchors
    }

    /// Scroll as far as the noted elements moved.
    pub(crate) fn hold_anchors(&mut self, dom: &Dom, anchors: Vec<Anchor>) {
        let mut scrolled = false;
        for anchor in anchors {
            let Some(root) = self.layout_root.as_ref() else { return };
            let bx = match anchor.scroller {
                Some(id) => crate::overflow_box(root, id),
                None => Some(root),
            };
            let Some(bx) = bx else { continue };
            // Whether this is wanted is up to the new styles.
            let off = |id: usize| self.resolved_styles_cache.get(id).is_some_and(|style| style.no_scroll_anchor);
            if anchor.scroller.or_else(|| dom.find_html()).is_some_and(off) {
                continue;
            }
            let Some((kept, y)) = anchor.candidates.iter()
                .find_map(|kept| Some((kept, place(bx, 0, kept.node)?))) else { continue };
            let same = around(dom, kept.node, anchor.scroller).eq(kept.around.iter().map(|(id, _)| *id))
                && kept.around.iter().all(|(id, frame)| {
                    self.resolved_styles_cache.get(*id).is_some_and(|style| Frame::of(style) == *frame)
                });
            if !same || y == kept.y {
                continue;
            }
            let top = (anchor.offset + y - kept.y).max(0);
            match anchor.scroller {
                Some(id) => {
                    let (now, left) = self.current_scroll_offsets_for_node(id);
                    let top = top.min(bx.scroll_limit());
                    // Shorter contents may have moved it already.
                    if now != top {
                        self.set_scroll_offsets_for_node(id, top, left);
                        scrolled = true;
                    }
                }
                None => {
                    self.page_scroll_shift += top - anchor.offset;
                    self.page_scroll_shifts += top - anchor.offset;
                }
            }
        }
        if scrolled {
            self.refresh_overflow_positions();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{format, string::String};

    fn run(page: &mut WebView, script: &str) {
        page.execute_js(&[String::from(script)]);
        page.relayout();
    }

    fn list() -> WebView {
        let mut page = WebView::new_headless(800, 600);
        page.set_html_no_js(&format!("<!DOCTYPE html><style>i{{display:block;height:20px}}</style>\
            <div id=s style='height:100px;overflow:auto'>{}</div>", "<i></i>".repeat(40)));
        page.relayout();
        run(&mut page, "s.scrollTop = 100");
        page
    }

    fn offset(page: &mut WebView) -> String {
        page.execute_js(&[String::from("console.log(s.scrollTop)")]);
        page.js_console().last().cloned().unwrap()
    }

    // The expected values are those of Chrome.
    #[test]
    fn a_list_stays_at_the_row_somebody_reads() {
        for (script, expected) in [
            ("s.prepend(document.createElement('i'), document.createElement('i'))", "140"),
            ("s.firstChild.remove()", "80"),
            ("s.children[1].style.height = '50px'", "130"),
            // The first row that can be seen goes away as well.
            ("s.children[5].remove(); s.prepend(document.createElement('i'), document.createElement('i'))", "120"),
            ("s.append(document.createElement('i'))", "100"),
            // The script takes care of it, or wants the rows to move.
            ("s.prepend(document.createElement('i')); s.scrollTop = 30", "30"),
            ("s.children[5].style.marginTop = '33px'", "100"),
            ("s.style.paddingTop = '44px'", "100"),
            ("s.style.overflowAnchor = 'none'; s.prepend(document.createElement('i'))", "100"),
        ] {
            let mut page = list();
            run(&mut page, script);
            assert_eq!(offset(&mut page), expected, "{script}");
        }
        let mut page = list();
        run(&mut page, "s.style.overflowAnchor = 'none'");
        run(&mut page, "s.prepend(document.createElement('i'))");
        assert_eq!(offset(&mut page), "100");
        run(&mut page, "s.style.overflowAnchor = ''; s.prepend(document.createElement('i'))");
        assert_eq!(offset(&mut page), "120");
    }

    #[test]
    fn the_page_follows_what_was_inserted_above() {
        let mut page = WebView::new_headless(800, 600);
        page.set_html_no_js("<!DOCTYPE html><style>body{margin:0}p{margin:0;height:300px}</style><div id=above></div>\
            <p><p><p><p><p><p><p><p>");
        page.relayout();
        page.shown_scroll_y = 700;
        let before = page.scroll_mark();
        run(&mut page, "above.style.height = '150px'");
        assert_eq!(page.page_scroll_shift, 150);
        // The host still shows the old picture.
        assert_eq!(page.scroll_since(700, before), 850);
        assert_eq!(page.scroll_since(700, page.scroll_mark()), 850);
        assert!(page.take_page_scroll_request().is_some());
        assert_eq!(page.scroll_since(700, before), 850);
        assert_eq!(page.scroll_since(850, page.scroll_mark()), 850);
        assert_eq!(page.page_scroll_shift, 0);
        // A script that scrolls the page itself is not corrected.
        page.shown_scroll_y = 700;
        run(&mut page, "above.style.height = '10px'; scrollTo(0, 650)");
        assert_eq!(page.take_page_scroll_request(), Some(650));
    }

    #[test]
    fn a_new_page_starts_at_its_top() {
        let mut page = list();
        page.shown_scroll_y = 700;
        page.page_scroll_shift = 40;
        page.navigate_clear();
        assert_eq!((page.shown_scroll_y, page.page_scroll_shift), (0, 0));
    }

    #[test]
    fn a_quiet_page_hears_of_scrolling_at_once() {
        let mut page = list();
        run(&mut page, "addEventListener('scroll', () => console.log('at ' + scrollY)); setTimeout(() => {}, 9000)");
        for _ in 0..3 {
            page.run_timers(1);
        }
        assert!(page.next_js_task_delay_ms().is_some_and(|delay| delay > 1000));
        page.js_runtime.page_scrolled(300);
        assert_eq!(page.next_js_task_delay_ms(), Some(0));
        page.run_timers(0);
        assert_eq!(page.js_console().last().map(String::as_str), Some("at 300"));
        assert!(page.next_js_task_delay_ms().is_some_and(|delay| delay > 1000));
    }
}
