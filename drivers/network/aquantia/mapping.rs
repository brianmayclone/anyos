//! The registers stay mapped when an adapter goes, for the next one in its
//! place. That may be of the other generation, which has more of them.

#[derive(Clone, Copy)]
pub struct Mapping {
    pub physical: u64,
    pub base: u64,
    pub pages: usize,
}

impl Mapping {
    /// The base, if this covers as many pages at the physical address
    pub fn serves(&self, physical: u64, pages: usize) -> Option<u64> {
        (self.physical == physical && self.pages >= pages).then_some(self.base)
    }
}
