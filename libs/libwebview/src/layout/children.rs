//! Child boxes, shared between copies of a layout tree.
//!
//! A finished subtree can be placed in a later tree without copying it. Any
//! change to a shared list copies that one level first, so a parent may still
//! move or stretch the boxes it receives.

use super::LayoutBox;
use alloc::{sync::Arc, vec::Vec};
use core::ops::{Deref, DerefMut};

#[derive(Clone, Default)]
pub struct Children {
    list: Option<Arc<Vec<LayoutBox>>>,
    /// The boxes below were left alone since their extents were computed.
    /// Changing any of them needs mutable access to all lists above it.
    pub(super) settled: bool,
}

impl Children {
    /// Another tree or a store holds the same list.
    pub(super) fn is_shared(&self) -> bool {
        self.list.as_ref().is_some_and(|list| Arc::strong_count(list) > 1)
    }

    /// The very same list, or none in both.
    pub(super) fn is_same(&self, other: &Self) -> bool {
        match (&self.list, &other.list) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        }
    }
}

struct Nothing(Vec<LayoutBox>);
// SAFETY: The list is empty and never changes.
unsafe impl Sync for Nothing {}
static NOTHING: Nothing = Nothing(Vec::new());

impl From<Vec<LayoutBox>> for Children {
    fn from(list: Vec<LayoutBox>) -> Self {
        Self { list: (!list.is_empty()).then(|| Arc::new(list)), settled: false }
    }
}

impl PartialEq for Children {
    fn eq(&self, other: &Self) -> bool {
        match (&self.list, &other.list) {
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) => true,
            _ => **self == **other,
        }
    }
}

impl Deref for Children {
    type Target = Vec<LayoutBox>;

    #[inline]
    fn deref(&self) -> &Vec<LayoutBox> {
        self.list.as_deref().unwrap_or(&NOTHING.0)
    }
}

impl DerefMut for Children {
    #[inline]
    fn deref_mut(&mut self) -> &mut Vec<LayoutBox> {
        self.settled = false;
        Arc::make_mut(self.list.get_or_insert_with(Arc::default))
    }
}

impl<'a> IntoIterator for &'a Children {
    type Item = &'a LayoutBox;
    type IntoIter = core::slice::Iter<'a, LayoutBox>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut Children {
    type Item = &'a mut LayoutBox;
    type IntoIter = core::slice::IterMut<'a, LayoutBox>;

    fn into_iter(self) -> Self::IntoIter {
        // Leave a shared empty list alone.
        match &mut self.list {
            Some(list) if !list.is_empty() => {
                self.settled = false;
                Arc::make_mut(list).iter_mut()
            }
            _ => [].iter_mut(),
        }
    }
}
