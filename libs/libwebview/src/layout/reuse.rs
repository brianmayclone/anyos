//! Reuse of finished subtrees between two layouts of a page.
//!
//! The box of a node depends on its subtree, on the space offered to it and,
//! for list numbers and similar details, on its parent and its position among
//! the siblings. When none of that changed, the box of the last pass is still
//! correct. Child lists are shared, so taking it over copies a single box.

use super::LayoutBox;
use crate::{
    dom::{Dom, NodeId, NodeType, Tag},
    style::{ComputedStyle, PseudoStyles},
    ImageCache,
};
use alloc::{boxed::Box, collections::BTreeMap, sync::Arc, vec::Vec};
use core::cell::RefCell;

/// Everything a caller hands to `build_block_internal` for one node.
#[derive(Clone, PartialEq)]
pub(super) struct Input {
    pub available_width: i32,
    pub viewport_w: i32,
    pub parent_height: i32,
    pub forced_outer_width: Option<i32>,
    pub forced_outer_height: Option<i32>,
    pub ordinal: Option<u32>,
    pub cell_borders: Option<[crate::style::BorderSide; 4]>,
    /// Floats beside the box that shorten its lines.
    pub floats: Box<[super::PlacedFloat]>,
}

/// Smaller subtrees are built faster than they are compared and stored.
const MIN_NODES: u32 = 6;
/// Flex and grid measure an item before its final layout.
const KEPT_PER_NODE: usize = 3;

#[derive(Default)]
pub(crate) struct LayoutReuse {
    prints: Vec<u64>,
    /// Style pass this layout is based on.
    pass: u64,
    /// Nodes whose styles an animation had altered.
    altered: Vec<NodeId>,
    before: Vec<Option<Arc<ComputedStyle>>>,
    after: Vec<Option<Arc<ComputedStyle>>>,
    surroundings: u64,
    accepts: Vec<bool>,
    boxes: Vec<Vec<(Input, LayoutBox)>>,
    /// Measured max-content and min-content widths with their viewport.
    widths: Vec<[Option<(i32, i32)>; 2]>,
    #[cfg(test)]
    found: core::cell::Cell<usize>,
}

fn mix(hash: u64, value: u64) -> u64 {
    (hash ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29)
}

fn mix_text(mut hash: u64, text: &str) -> u64 {
    let mut chunks = text.as_bytes().chunks_exact(8);
    for chunk in &mut chunks {
        hash = mix(hash, u64::from_le_bytes(chunk.try_into().unwrap()));
    }
    let mut tail = [0u8; 8];
    tail[..chunks.remainder().len()].copy_from_slice(chunks.remainder());
    mix(mix(hash, u64::from_le_bytes(tail)), text.len() as u64)
}

/// The content of one node, including which children it has.
fn print(dom: &Dom, id: NodeId) -> u64 {
    let node = &dom.nodes[id];
    let mut hash = mix(0x51, node.parent.map_or(u64::MAX, |parent| parent as u64));
    match &node.node_type {
        NodeType::Element { tag, attrs } => {
            hash = mix(hash, 1 + *tag as u64);
            for attr in attrs {
                hash = mix_text(mix_text(hash, &attr.name), &attr.value);
            }
        }
        NodeType::Text(text) => hash = mix_text(mix(hash, u64::MAX), text),
        NodeType::Comment(_) => hash = mix(hash, u64::MAX - 1),
    }
    if dom.modal_dialogs.contains(&id) {
        hash = mix(hash, 3);
    }
    node.children.iter().fold(hash, |hash, &child| mix(hash, child as u64))
}

impl LayoutReuse {
    /// Compare the page with the last pass and forget the boxes of every
    /// changed subtree. `restyled` lists the nodes with other styles than in
    /// `previous`, `altered` those with temporary values on top.
    pub fn begin(
        &mut self,
        dom: &Dom,
        images: &ImageCache,
        previous: u64,
        pass: u64,
        restyled: impl Iterator<Item = NodeId>,
        altered: Vec<NodeId>,
    ) {
        let count = dom.nodes.len();
        let mut surroundings = mix(0x51, crate::font_generation());
        // An inline SVG only concerns its own element. Anything may refer to
        // other images.
        let mut drawings = BTreeMap::new();
        for image in &images.entries {
            let size = u64::from(image.width) << 32 | u64::from(image.height);
            if image.src.starts_with("__svg_") {
                drawings.insert(image.src.as_str(), size);
                continue;
            }
            surroundings = mix(mix_text(surroundings, &image.src), size);
        }
        let mut prints: Vec<u64> = (0..count).map(|id| print(dom, id)).collect();
        if !drawings.is_empty() {
            for id in (0..count).filter(|&id| dom.tag(id) == Some(Tag::Svg)) {
                let size = drawings.get(super::svg_inline_key(id).as_str());
                prints[id] = mix(prints[id], size.copied().unwrap_or(0));
            }
        }
        let slots = super::flat::Slots::new(dom);
        for (slot, nodes) in slots.assigned() {
            prints[slot] = nodes.iter().fold(mix(prints[slot], 5), |print, &node| mix(print, node as u64));
        }
        // Descendants show the target of a link around them.
        for id in 0..count {
            if dom.tag(id) == Some(Tag::A) {
                surroundings = mix_text(mix(surroundings, id as u64), dom.attr(id, "href").unwrap_or(""));
            }
        }
        if surroundings != self.surroundings || previous != self.pass {
            self.boxes.clear();
            self.widths.clear();
        }
        self.surroundings = surroundings;

        // Parents before children.
        let mut order: Vec<NodeId> = (0..count).filter(|&id| dom.nodes[id].parent.is_none()).collect();
        let mut at = 0;
        // Assigned nodes belong below their slot, whose boxes contain them.
        let assigned: BTreeMap<NodeId, &[NodeId]> = slots.assigned().collect();
        while at < order.len() {
            let id = order[at];
            at += 1;
            order.extend(dom.nodes[id].children.iter().copied()
                .filter(|&child| child < count && slots.parent(dom, child) == Some(id)));
            order.extend(assigned.get(&id).copied().unwrap_or_default());
        }
        let mut own: Vec<bool> =
            (0..count).map(|id| self.prints.get(id) == Some(&prints[id])).collect();
        for id in restyled.chain(altered.iter().copied()).chain(core::mem::take(&mut self.altered)) {
            if let Some(own) = own.get_mut(id) {
                *own = false;
            }
        }
        let same = own.clone();
        let mut nodes = alloc::vec![1u32; count];
        for &id in order.iter().rev() {
            if let Some(parent) = slots.parent(dom, id) {
                nodes[parent] = nodes[parent].saturating_add(nodes[id]);
                own[parent] &= own[id];
            }
        }
        self.boxes.resize_with(count, Vec::new);
        self.widths.resize(count, [None; 2]);
        self.accepts.clear();
        self.accepts.resize(count, false);
        for &id in &order {
            self.accepts[id] = nodes[id] >= MIN_NODES;
            if !own[id] || slots.parent(dom, id).is_some_and(|parent| !same[parent]) {
                self.boxes[id] = Vec::new();
                self.widths[id] = [None; 2];
            }
        }
        self.prints = prints;
        self.pass = pass;
        self.altered = altered;
    }
}

/// Where a layout pass finds the boxes of the last one.
#[derive(Default)]
pub(crate) struct ReuseSlot(RefCell<Option<Box<LayoutReuse>>>);

// Copies of the styles belong to other passes.
impl Clone for ReuseSlot {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for ReuseSlot {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl ReuseSlot {
    pub fn put(&self, reuse: Box<LayoutReuse>) {
        self.0.replace(Some(reuse));
    }

    pub fn take(&self) -> Option<Box<LayoutReuse>> {
        self.0.take()
    }

    pub(super) fn accepts(&self, id: NodeId) -> bool {
        self.0.borrow().as_ref().is_some_and(|reuse| reuse.accepts.get(id) == Some(&true))
    }

    /// An intrinsic width, measured once per change of the subtree.
    pub(super) fn width(&self, id: NodeId, least: bool, viewport_w: i32, measure: impl FnOnce() -> i32) -> i32 {
        let known = self.0.borrow().as_ref().and_then(|reuse| *reuse.widths.get(id)?.get(usize::from(least))?);
        if let Some((_, width)) = known.filter(|known| known.0 == viewport_w) {
            return width;
        }
        let width = measure();
        if let Some(entry) = self.0.borrow_mut().as_mut().and_then(|reuse| reuse.widths.get_mut(id)) {
            entry[usize::from(least)] = Some((viewport_w, width));
        }
        width
    }

    pub(super) fn find(&self, id: NodeId, input: &Input) -> Option<LayoutBox> {
        let slot = self.0.borrow();
        let reuse = slot.as_ref()?;
        let made = reuse.boxes[id].iter().find(|(known, _)| known == input).map(|(_, made)| made.clone());
        #[cfg(test)]
        reuse.found.set(reuse.found.get() + usize::from(made.is_some()));
        made
    }

    pub(super) fn store(&self, id: NodeId, input: Input, made: &LayoutBox) {
        let mut slot = self.0.borrow_mut();
        let Some(reuse) = slot.as_mut() else { return };
        let kept = &mut reuse.boxes[id];
        if kept.len() == KEPT_PER_NODE {
            kept.remove(0);
        }
        kept.push((input, made.clone()));
    }
}

impl PseudoStyles {
    /// Generated content is resolved only now, so compare its final form.
    pub(super) fn check_generated_boxes(&mut self, dom: &Dom) {
        let Some(mut reuse) = self.reuse.take() else { return };
        for (old, new) in [(&mut reuse.before, &self.before), (&mut reuse.after, &self.after)] {
            for id in 0..new.len().max(old.len()) {
                let (a, b) = (old.get(id).and_then(Option::as_ref), new.get(id).and_then(Option::as_ref));
                let same = match (a, b) {
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
                    (None, None) => true,
                    _ => false,
                };
                let mut changed = (!same).then_some(id);
                while let Some(id) = changed.filter(|&id| id < dom.nodes.len()) {
                    reuse.boxes[id] = Vec::new();
                    reuse.widths[id] = [None; 2];
                    changed = self.flat.slots.parent(dom, id);
                }
            }
            old.clone_from(new);
        }
        self.reuse.put(reuse);
    }
}

/// Tests, and hosts that ask for it, build every reused box again.
#[cfg(feature = "host")]
pub(super) fn verify(id: NodeId, known: &LayoutBox, fresh: impl FnOnce() -> LayoutBox) {
    if !cfg!(test) && std::env::var_os("LIBWEBVIEW_VERIFY_LAYOUT").is_none() {
        return;
    }
    if fresh() != *known {
        std::eprintln!("[layout] reused box of node {id} differs from a new one");
        assert!(!cfg!(test), "reused box differs from a new one");
    }
}

#[cfg(test)]
mod tests {
    use crate::WebView;

    // `verify` compares each reused box with a new one during these passes.
    #[test]
    fn random_changes_give_the_same_layout_as_a_new_page() {
        let mut page = WebView::new_headless(500, 400);
        page.set_html(
            "<style>.f{display:flex;gap:4px}.g{display:grid;grid-template-columns:1fr 2fr}\
             .l{float:left;width:80px}.p{position:relative;left:3px}.a{position:absolute;right:0}\
             .h{display:none}.w{width:60%;padding:2%}ol{margin:9px}.c::before{content:'x '}</style>\
             <body><div id=r></div><script>var ready=1</script>",
        );
        page.eval_js_for_devtools(
            "var r=document.getElementById('r'),seed=7,all=[];\
             function rnd(n){seed=(seed*1103515245+12345)%2147483648;return Math.floor(seed/65536)%n}\
             function make(d){var e=document.createElement(['div','p','ol','li','a','span','table'][rnd(7)]);\
               e.className='fglpahwc'[rnd(8)];e.appendChild(document.createTextNode('word '.repeat(rnd(9))));\
               all.push(e);for(var i=0;d&&i<3;i++)e.appendChild(make(d-1));return e}\
             for(var i=0;i<5;i++)r.appendChild(make(3));\
             function step(){var e=all[rnd(all.length)];switch(rnd(6)){\
               case 0:e.className='fglpahwc'[rnd(8)];break;case 1:e.firstChild.data='other text '+rnd(99);break;\
               case 2:e.appendChild(make(1));break;case 3:if(e.lastChild)e.removeChild(e.lastChild);break;\
               case 4:e.style.height=rnd(90)+'px';break;case 5:e.href='/'+rnd(9);r.insertBefore(make(1),r.firstChild)}}",
        );
        page.relayout();
        for _ in 0..40 {
            page.eval_js_for_devtools("step()");
            page.relayout();
        }
        assert!(page.layout_reuse.as_ref().is_some_and(|reuse| reuse.found.get() > 100));
    }
}
