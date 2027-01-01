// SPDX-License-Identifier: MIT
//! Callback objects: named lists of routines that one part of a driver calls in
//! another one (`ExCreateCallback` and its relatives in wdm.h). Each driver has
//! its own, as no driver may run on the turn of another. Those of the system,
//! for its clock and its power, do not exist: nothing would ever call them.
use alloc::{string::String, vec::Vec};

/// Names and routines of one driver. More is a fault of the driver.
const MOST: usize = 64;
const OBJECTS: u64 = 0x5e79_0000;
const ROUTINES: u64 = 0x5e7a_0000;
const STEP: u64 = 0x10;

pub type Routine = (u64, u64);
struct Entry {
    owner: usize,
    name: String,
    several: bool,
}
struct Registered {
    id: u64,
    object: u64,
    routine: Routine,
}
pub struct Table {
    /// An entry keeps its place, which is its address for the driver.
    entries: Vec<Entry>,
    routines: Vec<Registered>,
    /// Which routine runs on which thread
    running: Vec<(u64, u32)>,
    next: u64,
}

impl Table {
    pub const fn new() -> Self {
        Self { entries: Vec::new(), routines: Vec::new(), running: Vec::new(), next: 0 }
    }
    /// The object of this name, a new one if that is wished. It stays until the restart.
    pub fn open(&mut self, owner: usize, name: &str, create: bool, several: bool) -> Option<u64> {
        let same = |e: &Entry| e.owner == owner && e.name.eq_ignore_ascii_case(name);
        let at = match self.entries.iter().position(same) {
            Some(at) => at,
            None => {
                let own = self.entries.iter().filter(|e| e.owner == owner).count();
                if !create || name.is_empty() || own >= MOST {
                    return None;
                }
                self.entries.push(Entry { owner, name: name.into(), several });
                self.entries.len() - 1
            }
        };
        Some(OBJECTS + at as u64 * STEP)
    }
    fn entry(&self, owner: usize, object: u64) -> Option<&Entry> {
        let at = object.checked_sub(OBJECTS).filter(|at| at % STEP == 0)? / STEP;
        self.entries.get(at as usize).filter(|e| e.owner == owner)
    }
    /// The handle to end it with. None for a second routine where only one may be.
    pub fn register(&mut self, owner: usize, object: u64, routine: Routine) -> Option<u64> {
        let several = self.entry(owner, object)?.several;
        let here = self.routines.iter().filter(|r| r.object == object).count();
        if routine.0 == 0 || here >= if several { MOST } else { 1 } {
            return None;
        }
        self.next += 1;
        let id = ROUTINES + self.next * STEP;
        self.routines.push(Registered { id, object, routine });
        Some(id)
    }
    pub fn end(&mut self, owner: usize, id: u64) {
        let Some(at) = self.routines.iter().position(|r| r.id == id) else { return };
        if self.entry(owner, self.routines[at].object).is_some() {
            self.routines.remove(at);
        }
    }
    /// Whom to call, in the order in which they came
    pub fn routines(&self, owner: usize, object: u64) -> Vec<u64> {
        if self.entry(owner, object).is_none() {
            return Vec::new();
        }
        self.routines.iter().filter(|r| r.object == object).map(|r| r.id).collect()
    }
    /// The routine is called now. None if it has ended since the list was made.
    pub fn begin(&mut self, id: u64, thread: u32) -> Option<Routine> {
        let routine = self.routines.iter().find(|r| r.id == id)?.routine;
        self.running.push((id, thread));
        Some(routine)
    }
    pub fn done(&mut self, id: u64, thread: u32) {
        if let Some(at) = self.running.iter().rposition(|r| *r == (id, thread)) {
            self.running.remove(at);
        }
    }
    /// It still runs on another thread. Its code and data are needed until then. A
    /// routine that ends itself does not wait for itself.
    pub fn busy(&self, id: u64, thread: u32) -> bool {
        self.running.iter().any(|r| r.0 == id && r.1 != thread)
    }
}
