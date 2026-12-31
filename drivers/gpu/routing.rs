//! Process preferences last until address-space teardown. A live context never
//! migrates to another instance, even if a second adapter appears later.
use alloc::vec::Vec;

#[path = "routing/choice.rs"]
pub mod choice;

pub const fn bdf(bus: u8, slot: u8, function: u8) -> u16 {
    (bus as u16) << 8 | (slot as u16) << 3 | function as u16
}

#[derive(Default)]
pub struct Routes(Vec<Entry>);
struct Entry {
    owner: u64,
    secondary: Option<bool>,
    pinned: bool,
}
impl Routes {
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    pub fn get(&self, owner: u64, auto: bool) -> (bool, bool) {
        match self.0.iter().find(|r| r.owner == owner) {
            Some(r) => (r.secondary.unwrap_or(auto), r.pinned),
            None => (auto, false),
        }
    }

    pub fn choose(&mut self, owner: u64, secondary: Option<bool>) -> bool {
        if owner == 0 {
            return false;
        }
        if let Some(r) = self.0.iter_mut().find(|r| r.owner == owner) {
            if r.pinned {
                return false;
            }
            r.secondary = secondary;
            return true;
        }
        if self.0.try_reserve(1).is_err() {
            return false;
        }
        self.0.push(Entry {
            owner,
            secondary,
            pinned: false,
        });
        true
    }

    pub fn pin(&mut self, owner: u64, auto: bool) -> Option<bool> {
        if let Some(r) = self.0.iter_mut().find(|r| r.owner == owner) {
            r.pinned = true;
            return Some(*r.secondary.get_or_insert(auto));
        }
        if owner == 0 || self.0.try_reserve(1).is_err() {
            return None;
        }
        self.0.push(Entry {
            owner,
            secondary: Some(auto),
            pinned: true,
        });
        Some(auto)
    }

    // Video encoders use the same release hook but have their own selector.
    pub fn track(&mut self, owner: u64) {
        if !self.0.iter().any(|r| r.owner == owner) {
            self.0.push(Entry {
                owner,
                secondary: None,
                pinned: false,
            });
        }
    }

    pub fn retire(&mut self, owner: u64) -> Option<bool> {
        let i = self.0.iter().position(|r| r.owner == owner)?;
        let r = self.0.swap_remove(i);
        Some(r.secondary.unwrap_or(false))
    }
}
