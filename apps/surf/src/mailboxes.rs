// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Finished work on its way to the UI thread, sorted by the number of the page
//! it was loaded for. The place of a tab in the window changes when a tab
//! before it is closed. The number of a page does not.

use alloc::vec::Vec;

pub(crate) struct Mailboxes<T>(Vec<(u32, Vec<T>)>);

impl<T> Mailboxes<T> {
    pub(crate) const fn new() -> Self {
        Self(Vec::new())
    }

    /// The items for a page, the oldest first. Without items there is no box.
    pub(crate) fn of(&self, page: u32) -> &[T] {
        self.0.iter().find(|(number, _)| *number == page).map_or(&[], |(_, items)| items)
    }

    pub(crate) fn put(&mut self, page: u32, item: T) {
        match self.0.iter_mut().find(|(number, _)| *number == page) {
            Some((_, items)) => items.push(item),
            None => self.0.push((page, alloc::vec![item])),
        }
    }

    /// Give back items that were taken but not used, ahead of newer ones.
    pub(crate) fn put_back(&mut self, page: u32, mut items: Vec<T>) {
        if items.is_empty() {
            return;
        }
        items.extend(self.take(page));
        self.0.push((page, items));
    }

    pub(crate) fn take(&mut self, page: u32) -> Vec<T> {
        match self.0.iter().position(|(number, _)| *number == page) {
            Some(index) => self.0.swap_remove(index).1,
            None => Vec::new(),
        }
    }

    pub(crate) fn take_one(&mut self, page: u32, index: usize) -> Option<T> {
        let at = self.0.iter().position(|(number, items)| *number == page && index < items.len())?;
        let item = self.0[at].1.remove(index);
        if self.0[at].1.is_empty() {
            self.0.swap_remove(at);
        }
        Some(item)
    }

    /// Drop what nobody will fetch any more.
    pub(crate) fn keep(&mut self, valid: impl Fn(u32) -> bool) {
        self.0.retain(|(number, _)| valid(*number));
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
