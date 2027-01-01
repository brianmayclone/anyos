// SPDX-License-Identifier: MIT
//! Resources with a name that other devices of the same program open. Other programs
//! cannot: for them a name of this program leads nowhere.
use super::{
    render::{write, Call, Render, Result},
    user::{Luid, Op, User, INVALID_PARAMETER, NOT_SUPPORTED},
};
use alloc::{sync::Arc, vec::Vec};

/// What whoever opens a resource gets to know about it
#[derive(Debug, PartialEq)]
pub struct Shared {
    /// From the library that made it, for the one that opens it
    pub runtime: Vec<u8>,
    /// For the driver, about all of it and about each allocation, as the driver left it
    pub common: Vec<u8>,
    pub private: Vec<Vec<u8>>,
}
impl Shared {
    pub fn bytes(&self) -> usize {
        self.runtime.len() + self.common.len() + self.each()
    }
    fn each(&self) -> usize {
        self.private.iter().map(Vec::len).sum()
    }
}

pub trait Sharing {
    /// The name for a resource of this device. It is gone when the first of its
    /// allocations has gone everywhere.
    fn share(&self, device: u32, resource: u32, what: Shared) -> Result<u32>;
    fn shared(&self, device: u32, name: u32) -> Result<Arc<Shared>>;
    /// Handles for the same memory, which stays until all of them are gone: one for
    /// the resource, and one for each allocation
    fn open_shared(&self, device: u32, name: u32) -> Result<(u32, Vec<u32>)>;
}

/// Which allocations the names of all programs stand for, and how often each is open
pub struct Names(Vec<Name>);
struct Name {
    number: u32,
    owner: u64,
    luid: Luid,
    what: Arc<Shared>,
    members: Vec<(u32, usize)>,
}
impl Names {
    /// Bytes of private data that one program may leave here
    const MOST: usize = 4 << 20;

    pub const fn new() -> Self {
        Self(Vec::new())
    }
    /// Each of these allocations has one handle already. False without room for it.
    pub fn add(&mut self, number: u32, owner: u64, luid: Luid, what: Shared, members: &[u32]) -> bool {
        let used: usize = self.0.iter().filter(|n| n.owner == owner).map(|n| n.what.bytes()).sum();
        if used + what.bytes() > Self::MOST || self.0.try_reserve(1).is_err() {
            return false;
        }
        let members = members.iter().map(|id| (*id, 1)).collect();
        self.0.push(Name { number, owner, luid, what: Arc::new(what), members });
        true
    }
    /// What is known about it, and its allocations. None once a part of it has gone.
    pub fn get(&self, number: u32, owner: u64, luid: Luid) -> Option<(&Arc<Shared>, Vec<u32>)> {
        let name = self.0.iter().find(|n| (n.number, n.owner, n.luid) == (number, owner, luid))?;
        let whole = name.members.iter().all(|m| m.1 != 0);
        whole.then(|| (&name.what, name.members.iter().map(|m| m.0).collect()))
    }
    /// All of its allocations have one more handle.
    pub fn opened(&mut self, number: u32) {
        let name = self.0.iter_mut().filter(|n| n.number == number);
        name.flat_map(|n| &mut n.members).for_each(|m| m.1 += 1);
    }
    /// One handle of this allocation is gone, and nobody sees anything through it any
    /// more. True if it was the last one.
    pub fn release(&mut self, owner: u64, luid: Luid, id: u32) -> bool {
        let of = |n: &Name| (n.owner, n.luid) == (owner, luid);
        let Some(i) = self.0.iter().position(|n| of(n) && n.members.iter().any(|m| m.0 == id)) else { return true };
        let mut last = true;
        for member in self.0[i].members.iter_mut().filter(|m| m.0 == id) {
            member.1 = member.1.saturating_sub(1);
            last = member.1 == 0;
        }
        if self.0[i].members.iter().all(|m| m.1 == 0) {
            self.0.swap_remove(i);
        }
        last
    }
    pub fn has(&self, number: u32) -> bool {
        self.0.iter().any(|n| n.number == number)
    }
    /// The program has gone, or only from this card.
    pub fn end(&mut self, owner: u64, luid: Option<Luid>) {
        self.0.retain(|n| n.owner != owner || luid.is_some_and(|l| l != n.luid));
    }
}

pub(super) fn run<U: User>(op: Op, c: &Call<U>, cards: &(impl Render + Sharing)) -> Result<()> {
    let (device, name) = (c.word([0; 2]), c.word([4; 2]));
    match op {
        Op::QueryResourceInfo => {
            let known = cards.shared(device, name)?;
            let to = c.pointer([8; 2]);
            if to != 0 {
                fits(known.runtime.len(), to, c.word([16, 12]))?;
                write(c.user, to, &known.runtime)?;
            }
            let sizes = [known.runtime.len(), known.each(), known.common.len(), known.private.len()];
            c.give([16, 12], &sizes.map(|n| (n as u32).to_le_bytes()).concat())
        }
        Op::OpenResource => open(c, device, name, cards),
        _ => Err(NOT_SUPPORTED),
    }
}

fn fits(bytes: usize, to: u64, room: u32) -> Result<()> {
    if bytes == 0 || (to != 0 && bytes <= room as usize) { Ok(()) } else { Err(INVALID_PARAMETER) }
}

fn open<U: User>(c: &Call<U>, device: u32, name: u32, cards: &(impl Render + Sharing)) -> Result<()> {
    let known = cards.shared(device, name)?;
    let [infos, runtime, common, each] = [[16, 12], [24, 16], [40, 24], [56, 32]].map(|at| c.pointer(at));
    if infos == 0 || c.word([8; 2]) as usize != known.private.len() {
        return Err(INVALID_PARAMETER);
    }
    // Everything is checked before something is opened.
    if runtime != 0 {
        fits(known.runtime.len(), runtime, c.word([32, 20]))?;
    }
    fits(known.common.len(), common, c.word([48, 28]))?;
    fits(known.each(), each, c.word([64, 36]))?;
    let (resource, handles) = cards.open_shared(device, name)?;
    let tell = || {
        if runtime != 0 {
            write(c.user, runtime, &known.runtime)?;
        }
        write(c.user, common, &known.common)?;
        // D3DDDI_OPENALLOCATIONINFO: handle, private data and its size
        let stride = if c.narrow { 12 } else { 24 };
        let mut at = each;
        for (i, (handle, private)) in handles.iter().zip(&known.private).enumerate() {
            write(c.user, at, private)?;
            let place = if private.is_empty() { 0 } else { at };
            let size = private.len() as u32;
            let info = if c.narrow {
                [*handle, place as u32, size].map(u32::to_le_bytes).concat()
            } else {
                [u64::from(*handle), place, size.into()].map(u64::to_le_bytes).concat()
            };
            write(c.user, infos + (i * stride) as u64, &info)?;
            at += private.len() as u64;
        }
        c.give([64, 36], &[known.each() as u32, resource].map(u32::to_le_bytes).concat())
    };
    tell().inspect_err(|_| _ = cards.destroy_resource(device, resource))
}
