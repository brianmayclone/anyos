//! The nodes that scripts created: -1, -2, -3 and so on.

use alloc::{string::String, vec::Vec};
use core::cell::{Cell, RefCell};

/// A node created via document.createElement().
#[derive(Clone)]
pub(super) struct VirtualNode {
    pub(super) id: i64,
    pub(super) tag: String,
    pub(super) attrs: Vec<(String, String)>,
    pub(super) text_content: String,
    pub(super) child_ids: Vec<i64>,
    pub(super) parent_id: Option<i64>,
}

/// A number for each of these IDs. They are given out one after the other,
/// so the ID itself is the position.
#[derive(Default)]
struct ById(Vec<u32>);

const NONE: u32 = u32::MAX;

impl ById {
    fn place(id: i64) -> Option<usize> {
        usize::try_from(id.checked_neg()?.checked_sub(1)?).ok()
    }

    #[inline]
    fn get(&self, id: i64) -> Option<usize> {
        self.0.get(Self::place(id)?).filter(|&&value| value != NONE).map(|&value| value as usize)
    }

    fn set(&mut self, id: i64, value: usize) {
        let (Some(place), Ok(value)) = (Self::place(id), u32::try_from(value)) else { return };
        if place >= self.0.len() {
            self.0.resize(place + 1, NONE);
        }
        self.0[place] = value;
    }
}

/// The document's nodes that created ones have become.
#[derive(Default)]
pub(super) struct RealNodes {
    ids: ById,
    /// How often this changed.
    changes: usize,
}

impl RealNodes {
    #[inline]
    pub(super) fn get(&self, id: i64) -> Option<usize> {
        self.ids.get(id)
    }

    pub(super) fn insert(&mut self, id: i64, node: usize) {
        self.ids.set(id, node);
        self.changes += 1;
    }

    pub(super) fn clear(&mut self) {
        self.ids = ById::default();
        self.changes += 1;
    }
}

/// All nodes that scripts created, in order. They stay when they become part
/// of the document. Text nodes may be missing.
#[derive(Default)]
pub(super) struct VirtualNodes {
    list: Vec<VirtualNode>,
    places: ById,
    /// The positions of those outside the document's arena, and how many
    /// nodes and changes of the arena were looked at for that.
    open: RefCell<(Vec<usize>, usize, usize)>,
    /// Whether a `<base>` is among the nodes looked at so far, and how many.
    base: Cell<(bool, usize)>,
}

impl core::ops::Deref for VirtualNodes {
    type Target = [VirtualNode];
    fn deref(&self) -> &Self::Target {
        &self.list
    }
}

impl VirtualNodes {
    pub(super) fn push(&mut self, node: VirtualNode) {
        self.places.set(node.id, self.list.len());
        self.list.push(node);
    }

    #[inline]
    pub(super) fn find(&self, id: i64) -> Option<&VirtualNode> {
        self.list.get(self.places.get(id)?)
    }

    #[inline]
    pub(super) fn find_mut(&mut self, id: i64) -> Option<&mut VirtualNode> {
        self.list.get_mut(self.places.get(id)?)
    }

    /// Whether scripts ever created a `<base>`.
    pub(super) fn has_base(&self) -> bool {
        let (known, seen) = self.base.get();
        let found = known || self.list.iter().skip(seen).any(|node| node.tag.eq_ignore_ascii_case("base"));
        self.base.set((found, self.list.len()));
        found
    }

    /// The nodes that have no counterpart in the arena yet and pass `test`.
    /// None if there are more than `most` to look at.
    pub(super) fn open(&self, real: &RealNodes, most: usize, test: impl Fn(&VirtualNode) -> bool) -> Option<Vec<i64>> {
        let mut open = self.open.borrow_mut();
        let (positions, seen, changes) = &mut *open;
        let outside = |at: &usize| real.get(self.list[*at].id).is_none();
        if core::mem::replace(changes, real.changes) != real.changes {
            positions.retain(outside);
        }
        positions.extend((*seen..self.list.len()).filter(outside));
        *seen = self.list.len();
        (positions.len() <= most)
            .then(|| positions.iter().map(|&at| &self.list[at]).filter(|node| test(node)).map(|node| node.id).collect())
    }
}
