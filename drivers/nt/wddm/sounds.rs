// SPDX-License-Identifier: MIT
//! The events of programs that the engines of the cards have. When a card goes, they are
//! set from here, also if its engine cannot do that any more.
use super::engine::Sound;
use alloc::{collections::BTreeMap, sync::{Arc, Weak}, vec::Vec};

pub struct Sounds {
    /// For each card and event one, however often it is named. Who is in here keeps its
    /// address, so no other event gets it.
    list: BTreeMap<([u32; 2], usize), Weak<dyn Sound>>,
    /// With more than these it looks for those that have gone.
    most: usize,
}
impl Sounds {
    pub const fn new() -> Self {
        Self { list: BTreeMap::new(), most: 16 }
    }
    pub fn add(&mut self, card: [u32; 2], sound: &Arc<dyn Sound>) {
        let place = Arc::as_ptr(sound).cast::<()>() as usize;
        self.list.entry((card, place)).or_insert_with(|| Arc::downgrade(sound));
        if self.list.len() > self.most {
            self.list.retain(|_, s| s.strong_count() != 0);
            self.most = (self.list.len() * 2).max(16);
        }
    }
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.list.len()
    }
    /// Those of this card, to be set by the caller without a lock
    pub fn take(&mut self, card: [u32; 2]) -> Vec<Arc<dyn Sound>> {
        let mut found = Vec::new();
        self.list.retain(|(c, _), sound| {
            if *c == card {
                found.extend(sound.upgrade());
            }
            *c != card
        });
        found
    }
}
