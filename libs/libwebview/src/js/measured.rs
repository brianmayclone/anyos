//! Where the boxes of a layout are. A pass writes down what it found in the
//! order of the boxes. The next one takes over the notes for every list of
//! boxes that is still the same, instead of reading the boxes again.
use super::*;
use crate::layout::{BoxType, Children, ListMark};
use core::sync::atomic::{AtomicU64, Ordering};
use transformed::Matrix;

/// Lists with fewer notes than this are read again.
const WORTHWHILE: usize = 12;
const NO_EXTRA: u32 = u32::MAX;

/// One box of a node.
#[derive(Clone, Copy)]
struct Note {
    id: u32,
    /// Place in `extras`.
    extra: u32,
    rect: [i32; 4],
    fixed: bool,
    /// The box determines the used margins and paddings of its node.
    used: bool,
}

#[derive(Clone)]
struct Extra {
    /// See `Geometry::scroll_sizes`.
    sizes: Option<[i32; 4]>,
    /// See `Geometry::scrolled`.
    scrolled: [i32; 2],
    tracks: Option<Arc<[Vec<i32>; 2]>>,
}

/// Lengths of the four lists of `Notes`.
#[derive(Clone, Copy)]
struct Place {
    boxes: usize,
    extras: usize,
    pieces: usize,
    lists: usize,
}

/// The notes of a list of boxes and all that is inside.
struct List {
    mark: ListMark,
    origin: (i32, i32),
    fixed: bool,
    from: Place,
    to: Place,
    reach: (i32, i32),
}

#[derive(Default)]
struct Notes {
    boxes: Vec<Note>,
    extras: Vec<Extra>,
    pieces: Vec<Fragment>,
    /// A list comes after the ones inside of it.
    lists: Vec<List>,
    /// Addresses of `lists`, sorted.
    index: Vec<(usize, u32)>,
}

impl Notes {
    fn clear(&mut self) {
        self.boxes.clear();
        self.extras.clear();
        self.pieces.clear();
        self.lists.clear();
        self.index.clear();
    }

    fn place(&self) -> Place {
        Place { boxes: self.boxes.len(), extras: self.extras.len(), pieces: self.pieces.len(), lists: self.lists.len() }
    }

    fn find(&self, address: usize) -> Option<usize> {
        let at = self.index.binary_search_by_key(&address, |&(address, _)| address).ok()?;
        Some(self.index[at].1 as usize)
    }
}

/// The notes of the last pass.
#[derive(Default)]
pub(super) struct Measured {
    /// The pass that `notes` and the `Geometry` with the same number are from.
    pass: u64,
    notes: Notes,
    spare: Notes,
    /// How many notes were used again.
    #[cfg(test)]
    taken: usize,
}

struct Walk<'a> {
    out: &'a mut Geometry,
    old: &'a mut Notes,
    new: &'a mut Notes,
    turned: Vec<(usize, Matrix)>,
    /// The notes of this pass cannot be used for another one.
    spoiled: bool,
    #[cfg(test)]
    taken: usize,
}

/// What a box or a list tells the one around it.
struct Found {
    /// How far the contents reach, right and down.
    reach: (i32, i32),
    /// The notes stay true wherever the list is moved to.
    movable: bool,
}

impl Walk<'_> {
    fn list(&mut self, children: &Children, x: i32, y: i32, fixed: bool, outer: Option<&Matrix>) -> Found {
        let mut found = Found { reach: (i32::MIN, i32::MIN), movable: true };
        if children.is_empty() {
            return found;
        }
        if outer.is_none() && !self.old.lists.is_empty() {
            if let Some(at) = self.old.find(children.address()).filter(|&at| self.old.lists[at].fixed == fixed) {
                found.reach = self.old.lists[at].reach;
                self.take_over(at, x, y);
                return found;
            }
        }
        let from = self.new.place();
        for child in children {
            let inner = self.visit(child, x, y, fixed, outer);
            found.movable &= inner.movable;
            // Fixed layers escape.
            if !child.is_fixed {
                found.reach.0 = found.reach.0.max(child.x.saturating_add(inner.reach.0));
                found.reach.1 = found.reach.1.max(child.y.saturating_add(inner.reach.1));
            }
        }
        let to = self.new.place();
        if found.movable && outer.is_none() && to.boxes - from.boxes + to.pieces - from.pieces >= WORTHWHILE {
            if let Some(mark) = children.mark() {
                self.new.lists.push(List { mark, origin: (x, y), fixed, from, to, reach: found.reach });
            }
        }
        found
    }

    /// The boxes are those of the last pass, perhaps at another place.
    fn take_over(&mut self, at: usize, x: i32, y: i32) {
        let start = self.new.place();
        #[cfg(test)]
        {
            self.taken += self.old.lists[at].to.boxes - self.old.lists[at].from.boxes;
        }
        let List { origin, from, to, .. } = self.old.lists[at];
        let (dx, dy) = (x.wrapping_sub(origin.0), y.wrapping_sub(origin.1));
        let moved = |[x, y, w, h]: [i32; 4]| [x.wrapping_add(dx), y.wrapping_add(dy), w, h];
        self.new.extras.extend_from_slice(&self.old.extras[from.extras..to.extras]);
        self.new.boxes.reserve(to.boxes - from.boxes);
        for note in &self.old.boxes[from.boxes..to.boxes] {
            let mut note = *note;
            note.rect = moved(note.rect);
            if note.extra != NO_EXTRA {
                note.extra = (note.extra as usize - from.extras + start.extras) as u32;
            }
            let id = note.id as usize;
            if self.out.rects.get(id).is_some_and(Option::is_none) {
                self.out.rects[id] = Some(note.rect);
                self.out.fixed[id] = note.fixed;
                self.out.used[id] = note.used && id < self.out.controls.len();
                if let Some(extra) = self.new.extras.get(note.extra as usize) {
                    self.out.take_extra(id, extra);
                }
            } else if note.used {
                // Another box determines the values of the node now.
                self.spoiled = true;
            }
            self.new.boxes.push(note);
        }
        self.new.pieces.extend(self.old.pieces[from.pieces..to.pieces].iter()
            .map(|piece| Fragment { rect: moved(piece.rect), ..*piece }));
        let place = |old: Place| Place {
            boxes: old.boxes - from.boxes + start.boxes,
            extras: old.extras - from.extras + start.extras,
            pieces: old.pieces - from.pieces + start.pieces,
            lists: old.lists - from.lists + start.lists,
        };
        // The lists inside and this one, which follows them.
        for list in &mut self.old.lists[from.lists..=at] {
            self.new.lists.push(List {
                mark: core::mem::take(&mut list.mark),
                origin: (list.origin.0.wrapping_add(dx), list.origin.1.wrapping_add(dy)),
                fixed: list.fixed, from: place(list.from), to: place(list.to), reach: list.reach,
            });
        }
    }

    fn visit(&mut self, b: &crate::LayoutBox, ox: i32, oy: i32, fixed: bool, outer: Option<&Matrix>) -> Found {
        let fixed = fixed || b.is_fixed;
        let x = if b.is_fixed { b.x } else { ox.saturating_add(b.x) };
        let y = if b.is_fixed { b.y } else { oy.saturating_add(b.y) };
        let own = transformed::of(b, x, y, outer.unwrap_or(&transformed::SAME));
        let mut movable = !b.is_fixed && own.is_none();
        let matrix = own.as_ref().or(outer);
        let rect = [x, y, b.width.max(0), b.height.max(0)];
        let replaced = matches!(b.box_type, BoxType::Inline | BoxType::InlineBlock);
        if let Some(id) = b.text_node.or(b.node_id.filter(|_| replaced)) {
            let text = b.text.as_deref().filter(|_| b.text_node.is_some()).unwrap_or("");
            // The text itself lies elsewhere in memory.
            #[cfg(test)]
            assert_eq!(b.spaced && b.text_node.is_some(), text.starts_with([' ', '\t', '\n']), "{text:?}");
            self.new.pieces.push(Fragment {
                id, rect, fixed,
                len: text.len() as u32, spaced: b.spaced && b.text_node.is_some(),
                font: b.custom_font_id, size: b.font_size, bold: b.bold, italic: b.italic,
            });
        }
        let node = b.node_id.filter(|_| !b.effects.is_backdrop);
        // The first box of a node counts.
        let first = node.filter(|&id| self.out.rects.get(id).is_some_and(Option::is_none));
        let used = b.box_type != BoxType::Inline;
        if let Some(id) = first {
            self.out.rects[id] = Some(rect);
            self.out.fixed[id] = fixed;
            if let Some(matrix) = matrix {
                self.turned.push((id, *matrix));
            }
            if let Some(style) = self.out.controls.get_mut(id).filter(|_| used) {
                style.take_used(b);
                self.out.used[id] = true;
            }
        }
        // The values would be missing if this became the first box.
        movable &= !used || node.is_none_or(|id| first.is_some() && self.out.used[id]);
        let note = self.new.boxes.len();
        if let Some(id) = node {
            self.new.boxes.push(Note { id: id as u32, extra: NO_EXTRA, rect, fixed, used });
        }
        let width = b.width.saturating_sub(b.border_left_width).saturating_sub(b.border_right_width).max(0);
        let height = b.height.saturating_sub(b.border_top_width).saturating_sub(b.border_bottom_width).max(0);
        // Extents are local to the unscrolled padding box. A nested scroller
        // clips its own contents.
        let inner = self.list(&b.children, x.saturating_sub(b.scroll_left), y.saturating_sub(b.scroll_top), fixed, matrix);
        let sw = width.max(inner.reach.0.saturating_sub(b.border_left_width));
        let end = if b.overflow_hidden { inner.reach.1.max(b.flow_end()) } else { inner.reach.1 };
        let sh = height.max(end.saturating_sub(b.border_top_width));
        let scrolled = [b.scroll_left, b.scroll_top];
        let sizes = ((width, height) != (b.width, b.height) || (sw, sh) != (width, height)).then_some([width, height, sw, sh]);
        if node.is_some() && (sizes.is_some() || b.grid_tracks.is_some() || scrolled != [0; 2]) {
            let extra = Extra { sizes, scrolled, tracks: b.grid_tracks.clone() };
            if let Some(id) = first {
                self.out.take_extra(id, &extra);
            }
            self.new.boxes[note].extra = self.new.extras.len() as u32;
            self.new.extras.push(extra);
        }
        let reach = if b.overflow_hidden {
            (b.width, b.height)
        } else {
            (if b.clips_across { b.width } else { b.width.max(sw.saturating_add(b.border_left_width)) },
             b.height.max(sh.saturating_add(b.border_top_width)))
        };
        Found { reach, movable: movable && inner.movable }
    }
}

impl Geometry {
    fn take_extra(&mut self, id: usize, extra: &Extra) {
        if let Some(sizes) = extra.sizes {
            self.scroll_sizes.insert(id, sizes);
        }
        if extra.scrolled != [0; 2] {
            self.scrolled.insert(id, extra.scrolled);
        }
        if let Some(tracks) = &extra.tracks {
            self.grid_tracks.insert(id, tracks.clone());
        }
    }

    pub(super) fn measure(&mut self, last: &mut Measured, root: &crate::LayoutBox, dom: &Dom, styles: &[crate::style::ComputedStyle], viewport: (i32, i32)) {
        static PASSES: AtomicU64 = AtomicU64::new(1);
        if last.pass != self.source.measured {
            last.notes.clear();
        }
        let node_count = dom.nodes.len();
        self.rects.clear();
        self.rects.resize(node_count, None);
        self.fixed.clear();
        self.fixed.resize(node_count, false);
        self.scroll_sizes.clear();
        self.scrolled.clear();
        self.grid_tracks.clear();
        let before = core::mem::replace(&mut self.used, alloc::vec![false; node_count]);
        last.spare.clear();
        let mut walk = Walk { out: self, old: &mut last.notes, new: &mut last.spare, turned: Vec::new(), spoiled: false, #[cfg(test)] taken: 0 };
        let (right, bottom) = walk.visit(root, 0, 0, false, None).reach;
        let (turned, spoiled) = (walk.turned, walk.spoiled);
        #[cfg(test)]
        {
            last.taken += walk.taken;
        }
        core::mem::swap(&mut last.notes, &mut last.spare);
        // The lists of the last pass may go.
        last.spare.clear();
        let Notes { lists, index, .. } = &mut last.notes;
        if spoiled {
            lists.clear();
        }
        index.extend(lists.iter().enumerate().map(|(at, list)| (list.mark.address(), at as u32)));
        index.sort_unstable();
        last.pass = PASSES.fetch_add(1, Ordering::Relaxed);
        self.source.measured = last.pass;

        for id in (0..before.len().min(node_count)).filter(|&id| before[id] && !self.used[id]) {
            if let Some((control, style)) = self.controls.get_mut(id).zip(styles.get(id)) {
                control.forget_used(style);
            }
        }
        let mut inline = core::mem::take(&mut self.fragments);
        inline.clear();
        inline.extend_from_slice(&last.notes.pieces);
        self.join_fragments(dom, &inline);
        inline.sort_by_key(|fragment| fragment.id);
        // An inline element with a box on each of its lines covers all of them.
        for lines in inline.chunk_by(|a, b| a.id == b.id).filter(|lines| lines.len() > 1) {
            let id = lines[0].id;
            if self.displays.get(id) != Some(&crate::style::Display::Inline) || !matches!(dom.nodes[id].node_type, crate::dom::NodeType::Element { .. }) {
                continue;
            }
            let edges = lines.iter().map(|&Fragment { rect: [x, y, w, h], .. }| [x, y, x + w, y + h])
                .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
            self.rects[id] = edges.map(|[left, top, right, bottom]| [left, top, right - left, bottom - top]);
        }
        self.fragments = inline;
        self.transformed = turned.into_iter()
            .filter_map(|(id, matrix)| Some((id, transformed::around(&matrix, self.rects[id]?)))).collect();
        self.extent = [root.x.saturating_add(right), root.y.saturating_add(bottom)];
        self.page_width = viewport.0;
        // The layout starts from the body. The root element contains it.
        if let (Some(first @ None), Some(style)) = (self.rects.first_mut(), styles.first()) {
            let [x, y, width, below] = crate::layout::html_border_box(style, viewport.0);
            // What stands next to the body comes last and has no node.
            let beside = root.children.last().filter(|group| group.node_id.is_none() && group.box_type == crate::layout::BoxType::Block)
                .map_or(0, |group| root.y + group.y + group.height);
            let end = (root.y + root.height + root.margin.bottom - below).max(beside);
            let share = |pct: i32| (viewport.1 as i64 * pct as i64 / 10000) as i32;
            let height = style.height.or(style.height_pct.map(share)).unwrap_or(end - y)
                .max(style.min_height.max(0));
            *first = Some([x, y, width, height.max(0)]);
        }
    }
}

#[test]
fn notes_of_unchanged_lists_are_used_again() {
    let rows: String = (0..40).map(|i| alloc::format!("<div class=r id=r{i}><p>row <b>{i}</b></p><i>x</i><div style='overflow:auto;height:9px;border:1px solid'><p>long<p>text</div></div>")).collect();
    let mut page = crate::WebView::new_headless(800, 600);
    page.set_html_no_js(&alloc::format!("<body><div id=above style='height:20px'></div><section>{rows}</section><section id=second>{rows}</section>"));
    // The first layout only reaches down to the end of the screen.
    page.relayout();
    let taken = |page: &crate::WebView| page.js_runtime.measured.taken;
    // Every pass is compared with a complete one, see `update_geometry`. The
    // layout makes all boxes again when the containing blocks change.
    for (step, reuses) in [
        ("above.style.height = '50px'", true),
        ("r3.firstChild.textContent = 'other'", true),
        ("r5.remove()", true),
        ("r7.style.color = 'red'", true),
        ("second.style.position = 'fixed'", false),
        ("second.style.position = 'relative'", false),
        ("r9.style.transform = 'rotate(5deg)'", false),
        // Notes with rotated boxes are not kept.
        ("r9.style.transform = ''", false),
        ("second.style.display = 'none'", true),
        ("second.style.display = ''", true),
    ] {
        let before = taken(&page);
        page.execute_js(&[String::from(step)]);
        page.relayout();
        assert!(!reuses || taken(&page) > before + 50, "{step}: {} notes", taken(&page) - before);
    }
    // Scrolled boxes move without a layout.
    let scroller = page.dom().unwrap().nodes.iter().position(|node| matches!(&node.node_type, crate::dom::NodeType::Element { attrs, .. }
        if attrs.iter().any(|attr| attr.value.contains("overflow:auto")))).unwrap();
    let before = taken(&page);
    page.set_scroll_offsets_for_node(scroller, 4, 0);
    page.refresh_overflow_positions();
    assert!(taken(&page) > before + 50);
}
