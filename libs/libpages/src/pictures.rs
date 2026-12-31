//! Pictures of pages that need not be drawn again.
use crate::contract::{Paged, Surface};
use alloc::{collections::BTreeMap, vec, vec::Vec};

pub struct Picture {
    pub width: usize,
    pub height: usize,
    version: u64,
    pub pixels: Vec<u32>,
}

pub struct Pictures {
    all: BTreeMap<u64, Picture>,
    /// Pixels of all of them together.
    most: usize,
}

impl Pictures {
    pub fn new(most: usize) -> Self {
        Pictures { all: BTreeMap::new(), most }
    }
    pub fn clear(&mut self) {
        self.all.clear();
    }
    /// Also one that is out of date.
    pub fn get(&self, id: u64) -> Option<&Picture> {
        self.all.get(&id)
    }
    pub fn is_ready(&self, of: &dyn Paged, page: usize, width: usize, height: usize) -> bool {
        self.all.get(&of.page_id(page)).is_some_and(|p| (p.width, p.height, p.version) == (width, height, of.version(page)))
    }
    /// Draws the page if there is no picture like this. Says whether it did.
    pub fn make(&mut self, of: &dyn Paged, page: usize, width: usize, height: usize) -> bool {
        if width == 0 || height == 0 || self.is_ready(of, page, width, height) {
            return false;
        }
        let id = of.page_id(page);
        let mut pixels = self.all.remove(&id).map_or(Vec::new(), |p| p.pixels);
        let mut used: usize = self.all.values().map(|p| p.pixels.len()).sum();
        if used + width * height > self.most {
            // The ones that are farthest away go first.
            let places: BTreeMap<u64, usize> = (0..of.pages()).map(|p| (of.page_id(p), p.abs_diff(page))).collect();
            let mut order: Vec<(usize, u64)> = self.all.keys().map(|k| (places.get(k).copied().unwrap_or(usize::MAX), *k)).collect();
            order.sort_unstable();
            while used + width * height > self.most {
                let Some((_, far)) = order.pop() else { break };
                used -= self.all.remove(&far).map_or(0, |p| p.pixels.len());
            }
        }
        if pixels.len() == width * height {
            pixels.fill(!0);
        } else {
            drop(pixels);
            pixels = vec![!0; width * height];
        }
        let (w, h) = of.size(page);
        let view = [width as f64 / w.max(1e-3), 0., 0., height as f64 / h.max(1e-3), 0., 0.];
        of.paint(page, view, [0, 0, width as i32, height as i32], &mut Surface { pixels: &mut pixels, width, height });
        self.all.insert(id, Picture { width, height, version: of.version(page), pixels });
        true
    }
}
