// SPDX-License-Identifier: MIT
//! Bringing a state to the disk while the next changes already go on.
//!
//! 1. `begin` closes the current generation. Its pages never change again.
//! 2. The caller makes the file at least `size` pages long, writes every page
//!    of the batch and empties the cache of the disk.
//! 3. It writes the head to page `slot` and empties the cache again.
//! 4. `finish` frees what only the former state needed. After an error the
//!    caller repeats from step 2; `begin` returns the same batch again.
use crate::{
    cache::Memory,
    page::{self, Bytes, HEADER},
    store::DESCRIBED,
    Error, Result, Store,
};
use alloc::{boxed::Box, vec::Vec};

pub(crate) struct Flight {
    batch: Batch,
    freed: Vec<u32>,
}
#[derive(Clone)]
pub struct Batch {
    pub pages: Vec<u32>,
    pub size: u32,
    pub slot: u32,
    pub head: Box<Bytes>,
    generation: u64,
}

impl<M: Memory> Store<M> {
    /// `None` if there is nothing to write. Only one batch is on its way.
    pub fn begin(&mut self) -> Result<Option<Batch>> {
        if let Some(flight) = &self.flight {
            return Ok(Some(flight.batch.clone()));
        }
        if !self.changed() {
            return Ok(None);
        }
        self.load_map()?;
        // The new pages of the bitmap can lengthen the file by themselves.
        let count = (self.end as usize + self.maps.len() + 2).div_ceil(DESCRIBED);
        if self.free() < count {
            return Err(Error::Space);
        }
        let durable = self.durable;
        self.cache.prepare(count, 0, |_, b| page::generation(b) > durable)?;
        let former = core::mem::take(&mut self.maps);
        self.held.extend(former.iter());
        former.iter().for_each(|p| self.cache.remove(*p));
        self.maps = (0..count).map(|_| self.take()).collect();
        let mut after = self.map.clone().expect("loaded");
        self.held.iter().for_each(|p| after.clear(*p));
        for (i, &number) in self.maps.clone().iter().enumerate() {
            let b = self.cache.get_mut(number)?;
            page::format(b, number, page::BITMAP, 0, self.generation);
            for (j, word) in after.words().iter().skip(i * DESCRIBED / 64).take(DESCRIBED / 64).enumerate() {
                page::put64(&mut b[..], HEADER + 8 * j, *word);
            }
        }
        let pages: Vec<u32> =
            self.cache.numbers().filter(|(_, b)| page::generation(b) == self.generation).map(|(p, _)| p).collect();
        for &number in &pages {
            page::seal(self.cache.get_mut(number)?);
        }
        let generation = self.generation;
        let batch =
            Batch { pages, size: self.end, slot: (generation % 2) as u32, head: self.head(generation), generation };
        self.flight = Some(Flight { batch: batch.clone(), freed: core::mem::take(&mut self.held) });
        self.generation += 1;
        self.fresh = 0;
        self.altered = false;
        Ok(Some(batch))
    }
    /// A page of the batch on its way. It stays as it is until `finish`.
    pub fn outgoing(&self, number: u32) -> Result<&Bytes> { self.cache.get(number) }
    /// The batch is on the disk.
    pub fn finish(&mut self, batch: &Batch) {
        let Some(flight) = self.flight.take_if(|f| f.batch.generation == batch.generation) else { return };
        self.durable = batch.generation;
        for number in flight.freed {
            // Left before it ever became part of a later state
            self.map.as_mut().expect("loaded").clear(number);
            self.cache.remove(number);
        }
    }
}
