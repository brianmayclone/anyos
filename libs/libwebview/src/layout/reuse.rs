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
    pub position: super::block::FlowPosition,
    pub cell_borders: Option<[crate::style::BorderSide; 4]>,
    /// Floats beside the box that shorten its lines.
    pub floats: Box<[super::PlacedFloat]>,
}

#[derive(Clone, Copy, Default)]
struct Basis {
    print: u64,
    /// The target, if this is a link.
    link: Option<u64>,
    drawing: bool,
    image: bool,
    poster: bool,
    shadow_root: bool,
    /// What the boxes of its children depend on.
    frame: u64,
    /// Effort of its layout, in nodes. Text is measured word by word.
    weight: u32,
}

impl Basis {
    /// Whether an image, a drawing or a video belongs to the box.
    fn shows_picture(&self) -> bool {
        self.drawing || self.image || self.poster
    }

    fn new(dom: &Dom, id: NodeId) -> Self {
        let print = print(dom, id);
        Self {
            print,
            frame: frame(dom, id).unwrap_or(print),
            weight: match &dom.nodes[id].node_type {
                NodeType::Text(text) => 1 + (text.len() / 200) as u32,
                _ => 1,
            },
            link: super::link_href(dom, id).map(|href| mix_text(7, &href)),
            drawing: dom.tag(id) == Some(Tag::Svg),
            image: dom.tag(id) == Some(Tag::Img) || dom.has_tag_name(id, "a-img"),
            poster: dom.poster(id).is_some(),
            shadow_root: dom.is_shadow_root(id),
        }
    }
}

const NO_NUMBER: u32 = u32::MAX;

/// Sizes of the images of a page by a hash of their address.
struct Sizes(Vec<(u64, u64)>);

impl Sizes {
    fn new(images: &ImageCache) -> Self {
        let mut sizes: Vec<(u64, u64)> = images.entries.iter().map(|image| {
            let size = u64::from(image.width) << 32 | u64::from(image.height);
            (mix_text(0, &image.src), size << 2 | image.extent as u64)
        }).collect();
        // The last entry of an address counts, as in a map.
        sizes.reverse();
        sizes.sort_by_key(|size| size.0);
        Self(sizes)
    }

    fn get(&self, src: &str) -> u64 {
        let hash = mix_text(0, src);
        let at = self.0.partition_point(|size| size.0 < hash);
        self.0.get(at).filter(|size| size.0 == hash).map_or(0, |size| size.1)
    }
}

/// Smaller subtrees are built faster than they are compared and stored.
const MIN_NODES: u32 = 3;
/// Flex and grid measure an item before its final layout.
const KEPT_PER_NODE: usize = 3;

/// Children of a positioned box after the out-of-flow ones among them got
/// their places. The box contains all of them, so where it is does not matter.
#[derive(Clone)]
struct Placed {
    /// The list as layout had left it.
    from: super::Children,
    /// Width and height of the box and of the viewport.
    room: [i32; 4],
    children: super::Children,
}

#[derive(Clone, Default)]
pub(crate) struct LayoutReuse {
    prints: Vec<u64>,
    frames: Vec<u64>,
    /// What each node itself contributes to `prints`.
    basis: Vec<Basis>,
    seen: crate::nodes::Seen,
    /// Number of each list item among its siblings, or `NO_NUMBER`.
    numbers: Vec<u32>,
    /// Target of the link around each node.
    links: Vec<u64>,
    /// Effort of each subtree.
    totals: Vec<u32>,
    /// Nodes that show an image, a drawing or a video.
    pictures: Vec<NodeId>,
    /// The last pass only depended on what `follow` knows about.
    simple: bool,
    /// Style pass this layout is based on.
    pass: u64,
    /// Nodes whose styles an animation had altered.
    altered: Vec<NodeId>,
    before: Vec<Option<Arc<ComputedStyle>>>,
    after: Vec<Option<Arc<ComputedStyle>>>,
    letters: BTreeMap<NodeId, super::letter::Letter>,
    parts: BTreeMap<NodeId, Arc<ComputedStyle>>,
    surroundings: u64,
    accepts: Vec<bool>,
    boxes: Vec<Vec<(Input, LayoutBox)>>,
    /// Only for nodes whose `boxes` would still be correct.
    placed: BTreeMap<NodeId, Placed>,
    /// Measured max-content and min-content widths with their viewport.
    widths: Vec<[Option<(i32, i32)>; 2]>,
    #[cfg(test)]
    found: core::cell::Cell<usize>,
    #[cfg(test)]
    placed_again: core::cell::Cell<usize>,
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

/// The part of `print` that matters for the children of ordinary elements.
/// They get everything else through their own styles, and neither their
/// siblings nor a class of the parent change their boxes.
fn frame(dom: &Dom, id: NodeId) -> Option<u64> {
    let NodeType::Element { tag, attrs } = &dom.nodes[id].node_type else { return None };
    if !matches!(tag, Tag::Div | Tag::Span | Tag::P | Tag::Section | Tag::Article | Tag::Main | Tag::Header
        | Tag::Footer | Tag::Nav | Tag::Aside | Tag::Body | Tag::Ul | Tag::Ol | Tag::Li)
        || dom.modal_dialogs.contains(&id)
    {
        return None;
    }
    let start = mix(*tag as u64, dom.nodes[id].parent.map_or(u64::MAX, |parent| parent as u64));
    Some(attrs.iter().filter(|attr| matches!(attr.name.as_str(), "align" | "start")).fold(start, |hash, attr| {
        mix_text(mix_text(hash, &attr.name), &attr.value)
    }))
}

fn is_list(dom: &Dom, id: NodeId) -> bool {
    matches!(dom.tag(id), Some(Tag::Ul | Tag::Ol))
}

impl LayoutReuse {
    /// Drop the boxes of a node and of all around it.
    fn forget(&mut self, flat: &super::flat::FlatTree, dom: &Dom, id: NodeId) {
        let mut changed = Some(id);
        while let Some(id) = changed.filter(|&id| id < dom.nodes.len()) {
            self.boxes[id] = Vec::new();
            self.placed.remove(&id);
            self.widths[id] = [None; 2];
            changed = flat.slots.parent(dom, id);
        }
    }

    /// Compare the page with the last pass and forget the boxes of every
    /// changed subtree. `restyled` lists the nodes with other styles than in
    /// `previous`, `altered` those with temporary values on top.
    pub fn begin<'a>(
        &mut self,
        dom: &Dom,
        images: &ImageCache,
        previous: u64,
        pass: u64,
        restyled: impl Iterator<Item = NodeId>,
        altered: Vec<NodeId>,
        generated: impl Iterator<Item = (NodeId, &'a str)>,
    ) {
        let count = dom.nodes.len();
        let surroundings = mix(0x51, crate::font_generation());
        let mut generated = generated.filter(|&(id, _)| id < count).peekable();
        let changed = self.seen.update(dom);
        let follows = self.simple && surroundings == self.surroundings && previous == self.pass
            && self.prints.len() <= count && generated.peek().is_none();
        let mut before = Vec::new();
        match &changed {
            Some(changed) => {
                self.basis.resize(count, Basis::default());
                for &id in changed {
                    let new = Basis::new(dom, id);
                    before.push(core::mem::replace(&mut self.basis[id], new));
                }
            }
            None => {
                self.basis.clear();
                self.basis.extend((0..count).map(|id| Basis::new(dom, id)));
            }
        }
        let restyled: Vec<NodeId> = restyled.collect();
        let sizes = Sizes::new(images);
        if let Some(changed) = changed.filter(|_| follows) {
            if self.follow(dom, images, &sizes, &changed, &before, &restyled, &altered) {
                self.pass = pass;
                self.altered = altered;
                #[cfg(test)]
                self.compare_with_complete(dom, images, &sizes);
                return;
            }
        }
        self.pictures = (0..count).filter(|&id| self.basis[id].shows_picture()).collect();
        self.numbers.clear();
        self.numbers.resize(count, NO_NUMBER);
        for list in (0..count).filter(|&id| is_list(dom, id)) {
            self.count_items(dom, list);
        }
        let mut prints: Vec<u64> = (0..count).map(|id| self.print_without_link(dom, images, &sizes, id)).collect();
        self.simple = generated.peek().is_none();
        for (id, src) in generated {
            prints[id] = mix(prints[id], sizes.get(src));
        }
        let slots = super::flat::Slots::new(dom);
        self.simple &= slots.is_empty();
        for (slot, nodes) in slots.assigned() {
            prints[slot] = nodes.iter().fold(mix(prints[slot], 5), |print, &node| mix(print, node as u64));
        }
        if surroundings != self.surroundings || previous != self.pass {
            self.boxes.clear();
            self.placed.clear();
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
        // Boxes know the target of the link around them.
        let mut links = alloc::vec![0u64; count];
        for &id in &order {
            links[id] = match self.basis[id].link {
                Some(link) => link,
                None => dom.nodes[id].parent.map_or(0, |parent| links[parent]),
            };
            prints[id] = mix(prints[id], links[id]);
        }
        let mut own: Vec<bool> =
            (0..count).map(|id| self.prints.get(id) == Some(&prints[id])).collect();
        let frames: Vec<u64> = self.basis.iter().map(|basis| basis.frame).collect();
        let mut same: Vec<bool> = (0..count).map(|id| self.frames.get(id) == Some(&frames[id])).collect();
        for id in restyled.into_iter().chain(altered.iter().copied()).chain(core::mem::take(&mut self.altered)) {
            if id < count {
                (own[id], same[id]) = (false, false);
            }
        }
        let mut nodes: Vec<u32> = self.basis.iter().map(|basis| basis.weight).collect();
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
                self.placed.remove(&id);
                self.widths[id] = [None; 2];
            }
        }
        self.prints = prints;
        self.frames = frames;
        self.links = links;
        self.totals = nodes;
        self.pass = pass;
        self.altered = altered;
    }

    /// Number the items of a list, which know their number.
    fn count_items(&mut self, dom: &Dom, list: NodeId) {
        let items = dom.nodes[list].children.iter().filter(|&&id| dom.tag(id) == Some(Tag::Li));
        for (number, &item) in items.enumerate() {
            self.numbers[item] = number as u32;
        }
    }

    /// What a node contributes, with the sizes of its images and its number.
    fn print_without_link(&self, dom: &Dom, images: &ImageCache, sizes: &Sizes, id: NodeId) -> u64 {
        let basis = &self.basis[id];
        let mut print = basis.print;
        // An image only concerns the elements that show it as their content.
        // Backgrounds have no influence on the size of a box.
        if basis.drawing {
            print = mix(print, sizes.get(&super::svg_inline_key(id)));
        } else if basis.poster {
            let shown = super::video_picture(dom, id, images);
            print = mix(mix_text(print, &shown), sizes.get(dom.poster(id).unwrap_or("")));
        } else if let Some(source) = basis.image.then(|| dom.image_source(id)).flatten() {
            // The density of the source decides about the size as well.
            let shown = source.css_px(1000) as u64;
            print = mix(mix(mix_text(print, source.url), shown), sizes.get(source.url));
        }
        if self.numbers[id] == NO_NUMBER { print } else { mix(print, u64::from(self.numbers[id])) }
    }

    /// The target of the link around a node, itself included.
    fn link_around(&self, dom: &Dom, id: NodeId) -> u64 {
        let mut at = Some(id);
        while let Some(id) = at {
            if let Some(link) = self.basis[id].link {
                return link;
            }
            at = dom.nodes[id].parent;
        }
        0
    }

    /// Do the work of `begin` only for the changed nodes and those around
    /// them. False, with nothing forgotten, if that is not enough. `before`
    /// holds what the changed nodes contributed until now.
    fn follow(
        &mut self,
        dom: &Dom,
        images: &ImageCache,
        sizes: &Sizes,
        changed: &[NodeId],
        before: &[Basis],
        restyled: &[NodeId],
        altered: &[NodeId],
    ) -> bool {
        let (known, count) = (self.prints.len(), dom.nodes.len());
        if changed.iter().any(|&id| self.basis[id].shadow_root) {
            return false;
        }
        for &id in changed {
            // Whatever is inside knows the link, although it did not change.
            if id < known && !dom.nodes[id].children.is_empty() && self.link_around(dom, id) != self.links[id] {
                return false;
            }
        }
        self.numbers.resize(count, NO_NUMBER);
        self.links.resize(count, 0);
        self.totals.resize(count, 0);
        self.prints.resize(count, 0);
        self.frames.resize(count, 0);
        self.boxes.resize_with(count, Vec::new);
        self.widths.resize(count, [None; 2]);
        self.accepts.resize(count, false);
        // Nodes to compare, some of them twice.
        let mut asked = changed.to_vec();
        for (&id, before) in changed.iter().zip(before) {
            if !dom.nodes[id].parent.is_some_and(|parent| is_list(dom, parent)) {
                self.numbers[id] = NO_NUMBER;
            }
            if self.basis[id].shows_picture() && (id >= known || !before.shows_picture()) {
                self.pictures.push(id);
            }
        }
        let basis = &self.basis;
        self.pictures.retain(|&id| basis[id].shows_picture());
        asked.extend_from_slice(&self.pictures);
        for &list in changed.iter().filter(|&&id| is_list(dom, id)) {
            self.count_items(dom, list);
            asked.extend(dom.nodes[list].children.iter().filter(|&&id| dom.tag(id) == Some(Tag::Li)));
        }

        // Nodes whose own box is no longer correct, and those whose children
        // have to be built again as well.
        let mut stale = Vec::new();
        let mut frames = Vec::new();
        for id in asked {
            self.links[id] = self.link_around(dom, id);
            let print = mix(self.print_without_link(dom, images, sizes, id), self.links[id]);
            if id >= known || self.prints[id] != print {
                self.prints[id] = print;
                stale.push(id);
            }
            if id >= known || self.frames[id] != self.basis[id].frame {
                self.frames[id] = self.basis[id].frame;
                frames.push(id);
            }
        }
        for &id in restyled.iter().chain(altered).chain(&self.altered).filter(|&&id| id < count) {
            stale.push(id);
            frames.push(id);
        }

        // Everything around them contains their boxes.
        let mut inside = alloc::vec![false; count];
        let mut order = Vec::new();
        for id in stale {
            let mut at = Some(id);
            while let Some(id) = at.filter(|&id| !core::mem::replace(&mut inside[id], true)) {
                at = dom.nodes[id].parent;
                if at.is_none() {
                    order.push(id);
                }
            }
        }
        let mut at = 0;
        while at < order.len() {
            let id = order[at];
            at += 1;
            order.extend(dom.nodes[id].children.iter().copied().filter(|&child| {
                child < count && inside[child] && dom.nodes[child].parent == Some(id)
            }));
        }
        for &id in order.iter().rev() {
            let children = dom.nodes[id].children.iter().filter(|&&child| child < count && dom.nodes[child].parent == Some(id));
            self.totals[id] = children.fold(self.basis[id].weight, |sum, &child| sum.saturating_add(self.totals[child]));
            self.accepts[id] = self.totals[id] >= MIN_NODES;
            self.drop_boxes(id);
        }
        for id in frames {
            for &child in dom.nodes[id].children.iter().filter(|&&child| child < count && dom.nodes[child].parent == Some(id)) {
                self.drop_boxes(child);
            }
        }
        true
    }

    fn drop_boxes(&mut self, id: NodeId) {
        self.boxes[id] = Vec::new();
        self.placed.remove(&id);
        self.widths[id] = [None; 2];
    }

    /// The short way has to know the same about every node of the page.
    #[cfg(test)]
    fn compare_with_complete(&self, dom: &Dom, images: &ImageCache, sizes: &Sizes) {
        let mut complete = Self { basis: self.basis.clone(), numbers: alloc::vec![NO_NUMBER; dom.nodes.len()], ..Self::default() };
        for list in (0..dom.nodes.len()).filter(|&id| is_list(dom, id)) {
            complete.count_items(dom, list);
        }
        let mut order: Vec<NodeId> = (0..dom.nodes.len()).filter(|&id| dom.nodes[id].parent.is_none()).collect();
        let mut at = 0;
        while at < order.len() {
            let id = order[at];
            at += 1;
            order.extend(dom.nodes[id].children.iter().filter(|&&child| dom.nodes[child].parent == Some(id)));
            let print = mix(complete.print_without_link(dom, images, sizes, id), self.link_around(dom, id));
            assert_eq!(self.prints[id], print, "print of node {id}");
            assert_eq!(self.frames[id], self.basis[id].frame, "frame of node {id}");
        }
        let mut totals: Vec<u32> = self.basis.iter().map(|basis| basis.weight).collect();
        for &id in order.iter().rev() {
            if let Some(parent) = dom.nodes[id].parent {
                totals[parent] = totals[parent].saturating_add(totals[id]);
            }
            assert_eq!(self.totals[id], totals[id], "size of the subtree of node {id}");
            assert_eq!(self.accepts[id], totals[id] >= MIN_NODES);
        }
    }
}

/// Where a layout pass finds the boxes of the last one.
#[derive(Default)]
pub(crate) struct ReuseSlot(RefCell<Option<Box<LayoutReuse>>>, core::cell::Cell<bool>);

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

    /// The budget of the pass ended the box that is being built.
    pub(super) fn cut(&self) {
        self.1.set(true);
    }

    /// Build a box and tell whether it became complete.
    pub(super) fn watch<T>(&self, build: impl FnOnce() -> T) -> (T, bool) {
        let outside = self.1.replace(false);
        let made = build();
        let complete = !self.1.get();
        self.1.set(outside || !complete);
        (made, complete)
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

    /// The children of `bx` with all of them in place, if known.
    pub(super) fn placed(&self, id: NodeId, bx: &LayoutBox, viewport: [i32; 2]) -> Option<super::Children> {
        let slot = self.0.borrow();
        let reuse = slot.as_ref()?;
        let room = [bx.width, bx.height, viewport[0], viewport[1]];
        let known = reuse.placed.get(&id).filter(|known| known.room == room && known.from.is_same(&bx.children))?;
        #[cfg(test)]
        reuse.placed_again.set(reuse.placed_again.get() + 1);
        Some(known.children.clone())
    }

    pub(super) fn keep_placed(&self, id: NodeId, from: super::Children, bx: &LayoutBox, viewport: [i32; 2]) {
        if let Some(reuse) = self.0.borrow_mut().as_mut() {
            let room = [bx.width, bx.height, viewport[0], viewport[1]];
            reuse.placed.insert(id, Placed { from, room, children: bx.children.clone() });
        }
    }
}

impl PseudoStyles {
    /// Generated content is resolved only now, so compare its final form.
    pub(super) fn check_generated_boxes(&mut self, dom: &Dom) {
        let Some(mut reuse) = self.reuse.take() else { return };
        if reuse.letters != self.letters.shown {
            let old = core::mem::replace(&mut reuse.letters, self.letters.shown.clone());
            for &id in old.keys().chain(self.letters.shown.keys()) {
                if old.get(&id) != self.letters.shown.get(&id) {
                    reuse.forget(&self.flat, dom, id);
                }
            }
        }
        if reuse.parts != self.parts {
            let old = core::mem::replace(&mut reuse.parts, self.parts.clone());
            for &id in old.keys().chain(self.parts.keys()) {
                if old.get(&id) != self.parts.get(&id) {
                    reuse.forget(&self.flat, dom, id);
                }
            }
        }
        for after in [false, true] {
            let new = if after { &self.after } else { &self.before };
            let mut old = core::mem::take(if after { &mut reuse.after } else { &mut reuse.before });
            for id in 0..new.len().max(old.len()) {
                let (a, b) = (old.get(id).and_then(Option::as_ref), new.get(id).and_then(Option::as_ref));
                let same = match (a, b) {
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
                    (None, None) => true,
                    _ => false,
                };
                if !same {
                    reuse.forget(&self.flat, dom, id);
                }
            }
            old.clone_from(new);
            *(if after { &mut reuse.after } else { &mut reuse.before }) = old;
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
             .q{position:relative;padding:3px}.q::after{content:'y';position:absolute;right:1px;bottom:2px}\
             .x{position:fixed;left:5px;bottom:9px}.h{display:none}.w{width:60%;padding:2%}ol{margin:9px}.c::before{content:'x '}ul,.f{list-style:lower-roman}</style>\
             <body><div id=r></div><script>var ready=1</script>",
        );
        page.eval_js_for_devtools(
            "var r=document.getElementById('r'),seed=7,all=[];\
             function rnd(n){seed=(seed*1103515245+12345)%2147483648;return Math.floor(seed/65536)%n}\
             function make(d){var e=document.createElement(['div','p','ol','li','a','span','table','ul','li'][rnd(9)]);\
               e.className='fglpahwcqqax'[rnd(12)];e.appendChild(document.createTextNode('word '.repeat(rnd(9))));\
               all.push(e);for(var i=0;d&&i<3;i++)e.appendChild(make(d-1));return e}\
             for(var i=0;i<5;i++)r.appendChild(make(3));\
             function step(){var e=all[rnd(all.length)];switch(rnd(8)){\
               case 0:e.className='fglpahwcqqax'[rnd(12)];break;case 1:e.firstChild.data='other text '+rnd(99);break;\
               case 2:e.appendChild(make(1));break;case 3:if(e.lastChild)e.removeChild(e.lastChild);break;\
               case 6:e.setAttribute(['title','align','start'][rnd(3)],['center','3','right'][rnd(3)]);break;\
               case 7:var o=all[rnd(all.length)];if(!e.contains(o)&&!o.contains(e))e.insertBefore(o,e.childNodes[rnd(3)]||null);break;\
               case 4:e.style.height=rnd(90)+'px';break;case 5:e.href='/'+rnd(9);r.insertBefore(make(1),r.firstChild)}}",
        );
        page.relayout();
        let (mut found, mut placed) = (0, 0);
        for step in 0..600 {
            page.eval_js_for_devtools("step()");
            page.relayout();
            if step % 6 != 5 {
                continue;
            }
            // `verify` sees boxes before out-of-flow ones get their places.
            let reuse = page.take_layout_reuse();
            found += reuse.found.get();
            placed += reuse.placed_again.get();
            let made = page.layout_root.take();
            page.relayout();
            assert!(made == page.layout_root, "step {step}");
        }
        assert!(found > 100 && placed > 100, "{found} {placed}");
    }

    // Long pages end at a budget at first. What it cut off is no box to keep.
    #[test]
    fn passes_with_a_budget_share_complete_boxes() {
        let mut html = alloc::string::String::from("<style>.f{display:flex}.h{height:90px;overflow:visible}</style><body><main>");
        for at in 0..900 {
            let class = ["", "f", "h"][at % 3];
            html.push_str(&alloc::format!("<section class='{class}'><div id=s{at}><p>text {at}</p><p>more</p></div></section>"));
        }
        html.push_str("</main><script>var ready=1</script>");
        let mut page = WebView::new_headless(500, 400);
        page.set_html(&html);
        page.relayout();
        let mut budgets = 0;
        for step in 0..12 {
            budgets += usize::from(page.deferred_full_layout_pending);
            page.eval_js_for_devtools(&alloc::format!("document.getElementById('s{}').firstChild.textContent='other '.repeat(40)", step * 7));
            page.relayout();
            if step % 3 == 2 {
                page.upgrade_deferred_layout();
            }
        }
        while page.deferred_full_layout_pending {
            page.upgrade_deferred_layout();
        }
        assert!(budgets > 4 && page.layout_reuse.as_ref().is_some_and(|reuse| reuse.found.get() > 100));
        let made = page.layout_root.take();
        page.layout_reuse = None;
        page.relayout();
        assert!(made == page.layout_root, "differs from a new layout");
    }

    // Pictures arrive one by one and links move around their contents.
    #[test]
    fn pictures_and_links_only_concern_their_own_boxes() {
        let mut page = WebView::new_headless(500, 400);
        page.set_html(
            "<style>.b::before{content:url(3.png)}.c{content:url(4.png)}.f{display:flex}</style><body><div id=r></div>\
             <script>var r=document.getElementById('r'),seed=3,all=[];\
             function rnd(n){seed=(seed*1103515245+12345)%2147483648;return Math.floor(seed/65536)%n}\
             function make(d){var e=document.createElement(['div','a','a','img','span','picture'][rnd(d?6:4)]);\
               if(e.tagName=='IMG'){if(rnd(2))e.src=rnd(5)+'.png';else e.srcset=rnd(5)+'.png '+(1+rnd(2))+'x'}\
               else{e.className=['','b','c','f'][rnd(4)];if(e.tagName=='A')e.href='/'+rnd(4);\
                 if(e.tagName=='PICTURE'){var s=document.createElement('source');s.srcset=rnd(5)+'.png 2x';e.append(s,make(0))}\
                 else e.append('w'.repeat(rnd(9)));for(var i=0;d&&i<3;i++)e.append(make(d-1))}\
               all.push(e);return e}\
             for(var i=0;i<6;i++)r.append(make(3));\
             function step(){var a=all[rnd(all.length)],b=all[rnd(all.length)];switch(rnd(4)){\
               case 0:if(a.tagName=='A')a.href='/'+rnd(9);break;case 1:if(!a.contains(b)&&a.tagName!='IMG')a.append(b);break;\
               case 2:if(a.tagName=='IMG')a.src=rnd(5)+'.png';break;case 3:a.className=['','b','c','f'][rnd(4)]}}</script>",
        );
        page.relayout();
        let mut seed = 5u32;
        for round in 0..400 {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            if round % 2 == 0 {
                let (w, h) = (1 + (seed >> 8) % 60, 1 + (seed >> 16) % 40);
                page.add_image(&alloc::format!("{}.png", (seed >> 24) % 5), alloc::vec![0; (w * h) as usize], w, h);
            } else {
                page.eval_js_for_devtools("step()");
            }
            page.relayout();
        }
        assert!(page.layout_reuse.as_ref().is_some_and(|reuse| reuse.found.get() > 100));
    }

    /// Lay out, change something, and compare with a layout from scratch.
    fn check(html: &str, change: &str) {
        let mut page = WebView::new_headless(500, 400);
        page.set_html(&alloc::format!("<body>{html}<script>var a=document.getElementById('a')</script>"));
        page.relayout();
        page.eval_js_for_devtools(change);
        page.relayout();
        let made = page.layout_root.take();
        page.layout_reuse = None;
        page.relayout();
        assert!(made == page.layout_root, "{html} {change}");
    }

    #[test]
    fn generated_boxes_of_empty_elements_follow_their_styles() {
        let html = "<style>.q,.r{position:relative;height:20px}.q::after,.r::after{content:'y';position:absolute;right:1px}\
            .r::after{right:30px}</style><p>x</p><p>y</p><div id=a class=q></div>";
        check(html, "a.className='r'");
        check(html, "a.style.paddingRight='9px'");
    }

    #[test]
    fn children_notice_what_they_take_from_their_parent() {
        let item = "<li><b>one</b> <i>two</i></li>";
        for list in ["ol", "ul style='list-style:decimal'", "ol style='display:flex'", "ol style='display:grid'"] {
            let html = alloc::format!("<{list} id=a>{}", item.repeat(4));
            for change in [
                "a.insertBefore(document.createElement('li'),a.firstChild)",
                "a.removeChild(a.children[1])",
                "a.setAttribute('start',7)",
                "a.appendChild(a.firstChild)",
                "a.className='x'",
            ] {
                check(&html, change);
            }
        }
        let blocks = "<div style='width:90px'><p>one</p><p>two</p></div>".repeat(3);
        for (attributes, change) in [
            ("align=center", "a.removeAttribute('align')"),
            ("", "a.setAttribute('align','right')"),
            ("", "a.style.display='flex'"),
            ("style='display:grid'", "a.style.display=''"),
            ("", "a.style.cssText='background:linear-gradient(red,blue);background-clip:text'"),
            ("", "a.insertBefore(document.createTextNode('x'),a.children[1])"),
            ("", "a.style.lineHeight='40px'"),
        ] {
            check(&alloc::format!("<div id=a {attributes}>{blocks}</div>"), change);
        }
        check("<details id=a><summary><b>x</b><i>y</i></summary><p>text</p></details>", "a.open=true");
    }

    // An attribute of the editor is no reason to break all its lines again.
    #[test]
    fn long_texts_survive_changes_around_them() {
        let mut page = WebView::new_headless(500, 400);
        let text = alloc::format!("<p>{}</p>", "word ".repeat(80)).repeat(20);
        page.set_html(&alloc::format!("<body><div id=a>{text}</div><script>var a=document.getElementById('a')</script>"));
        page.relayout();
        for change in ["a.className='x'", "a.setAttribute('data-x','1')", "a.append(document.createElement('p'))"] {
            let before = page.layout_reuse.as_ref().unwrap().found.get();
            page.eval_js_for_devtools(change);
            page.relayout();
            let found = page.layout_reuse.as_ref().unwrap().found.get() - before;
            assert!(found >= 20, "{change}: {found}");
        }
    }

    #[test]
    fn a_new_link_target_reaches_all_text_inside() {
        let mut page = WebView::new_headless(500, 400);
        page.set_html("<body><a href=/1><div><p>one <b>two</b> three</p><p>four</p></div></a><script>var a=document.links[0]</script>");
        page.relayout();
        page.eval_js_for_devtools("a.href='/2'");
        page.relayout();
        page.eval_js_for_devtools("a.removeAttribute('href')");
        page.relayout();
    }
}
