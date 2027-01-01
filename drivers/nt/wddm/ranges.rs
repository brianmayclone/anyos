// SPDX-License-Identifier: MIT
//! The calls for addresses without memory, and for changes of addresses that stand in
//! line with the work of a context: what Vulkan and Direct3D call sparse or tiled.
//! They belong to `render.rs` and use its way to read a structure.
use super::{
    change::Change,
    objects::{How, ENQUEUE_EVENT, TOGETHER},
    render::{self, Call, Result, View, PAGE},
    user::{Op, User, INVALID_PARAMETER, NOT_SUPPORTED},
};
use alloc::vec::Vec;

/// Changes in one call
const MOST: u32 = 1024;
/// D3DDDI_UPDATEGPUVIRTUALADDRESS_OPERATION
const ENTRY: usize = 64;
// D3DDDIGPUVIRTUALADDRESS_PROTECTION_TYPE
const WRITE: u64 = 1;
const EXECUTE: u64 = 2;
pub(super) const ZERO: u64 = 4;
pub(super) const NO_ACCESS: u64 = 8;

/// When changes are done
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    /// The handle of a fence that the program sees. It is raised by one more afterwards.
    pub fence: u32,
    pub value: u64,
    /// For the fence to have this value before
    pub wait: bool,
}

pub trait Ranges {
    /// Addresses without memory. `view.protection` is for the driver.
    fn set_aside(&self, queue: u32, view: View, zero: bool) -> Result<u64>;
    /// One after the other, all of them in ranges that the program has reserved.
    /// Allocations in `list` are handles. Waits while too many calls stand in line.
    fn change(&self, device: u32, context: u32, turn: Turn, list: Vec<Change>) -> Result<()>;
    /// Signals once all of these contexts, at least one, have finished what they have now,
    /// never earlier.
    fn meet(&self, contexts: &[u32], list: &[(u32, u64)], how: How) -> Result<()>;
    /// Whether the program sees the value of this fence, or it is an older one
    fn seen(&self, fence: u32) -> Result<bool>;
}

/// D3DKMTMapGpuVirtualAddress with Zero or NoAccess
pub(super) fn set_aside<U: User>(c: &Call<U>, queue: u32, flags: u64, view: View, cards: &impl Ranges) -> Result<u64> {
    // Zero may come with Write: what is written there is lost.
    let zero = flags & !WRITE == ZERO;
    if (!zero && flags != NO_ACCESS) || view.allocation != 0 {
        return Err(INVALID_PARAMETER);
    }
    cards.set_aside(queue, View { protection: c.long([64; 2]), offset: 0, write: false, ..view }, zero)
}

/// D3DKMTUpdateGpuVirtualAddress
pub(super) fn change<U: User>(c: &Call<U>, device: u32, cards: &impl Ranges) -> Result<()> {
    let flags = c.word([48, 40]);
    if flags & !1 != 0 || c.word([24, 20]) != 0 || c.long([32, 24]) != 0 {
        return Err(INVALID_PARAMETER);
    }
    let turn = Turn { fence: c.word([8; 2]), value: c.long([40, 32]), wait: flags == 0 };
    let count = c.word([12; 2]);
    if count > MOST {
        return Err(INVALID_PARAMETER);
    }
    // One copy, which the program cannot change any more
    let list = c.list([16; 2], count, ENTRY)?;
    let list = list.chunks_exact(ENTRY).map(|data| entry(&c.part(data))).collect::<Result<_>>()?;
    cards.change(device, c.word([4; 2]), turn, list)
}

fn entry<U: User>(e: &Call<U>) -> Result<Change> {
    let [a, bytes, c, offset, size] = [8, 16, 24, 32, 40].map(|at| e.long([at; 2]));
    let map = |flags: u64, protection: u64| {
        // Without memory from then on
        if matches!(flags & !WRITE, ZERO | NO_ACCESS) {
            return Ok(Change::Clear { at: a, bytes, zero: flags & ZERO != 0 });
        }
        if flags & !(WRITE | EXECUTE) != 0 {
            return Err(NOT_SUPPORTED);
        }
        let size = if size == 0 { bytes } else { size };
        if offset % PAGE != 0 || size % PAGE != 0 || size > bytes || size == 0 || bytes % size != 0 {
            return Err(INVALID_PARAMETER);
        }
        let (write, execute) = (flags & WRITE != 0, flags & EXECUTE != 0);
        Ok(Change::Map { at: a, bytes, allocation: c as u32, offset, size, write, execute, protection })
    };
    range(a, bytes)?;
    // D3DDDI_UPDATEGPUVIRTUALADDRESS_OPERATION_TYPE
    match e.word([0; 2]) {
        0 => map(WRITE, 0),
        // What is not clearly zero may not be read at all. Drivers of card makers also give
        // other values here, and then their program waits for ever for what was refused.
        1 => Ok(Change::Clear { at: a, bytes, zero: c & (ZERO | NO_ACCESS) == ZERO }),
        2 => range(c, bytes).map(|_| Change::Copy { from: a, at: c, bytes }),
        3 => map(e.long([48; 2]), e.long([56; 2])),
        _ => Err(INVALID_PARAMETER),
    }
}
fn range(at: u64, bytes: u64) -> Result<()> {
    let whole = at % PAGE == 0 && bytes % PAGE == 0 && bytes != 0;
    if whole && at.checked_add(bytes).is_some() { Ok(()) } else { Err(INVALID_PARAMETER) }
}

/// D3DKMTSignalSynchronizationObjectFromGpu2, with one event or with fences
pub(super) fn signal<U: User>(c: &Call<U>, cards: &(impl render::Render + super::objects::Objects + Ranges)) -> Result<()> {
    let flags = c.word([16, 8]);
    let how = if flags == ENQUEUE_EVENT { How::default() } else { How::new(flags)? };
    if c.word([20, 12]) > TOGETHER {
        return Err(INVALID_PARAMETER);
    }
    let contexts = c.handles([24, 16], [20, 12])?;
    if flags == ENQUEUE_EVENT {
        return if c.word([0; 2]) == 0 { cards.tell(&contexts, c.pointer([32, 24])) } else { Err(INVALID_PARAMETER) };
    }
    in_line(c, &contexts, c.handles([8, 4], [0; 2])?, [32, 24], Some(how), cards)
}

/// D3DKMTSignalSynchronizationObjectFromGpu, or the wait without `signal`
pub(super) fn in_line_of_one<U: User>(
    c: &Call<U>, signal: Option<How>, cards: &(impl render::Render + super::objects::Objects + Ranges),
) -> Result<()> {
    in_line(c, &[c.word([0; 2])], c.handles([8; 2], [4; 2])?, [16; 2], signal, cards)
}

/// What the last field is depends on the kind of the objects: a list with a value for each,
/// or one value, which only the older fences need.
fn in_line<U: User>(
    c: &Call<U>, contexts: &[u32], objects: Vec<u32>, last: render::At, signal: Option<How>,
    cards: &(impl render::Render + super::objects::Objects + Ranges),
) -> Result<()> {
    let seen = objects.iter().map(|f| cards.seen(*f)).collect::<Result<Vec<_>>>()?;
    let list: Vec<(u32, u64)> = if seen.iter().all(|s| *s) {
        let values = c.list(last, objects.len() as u32, 8)?;
        let values = values.chunks_exact(8).map(|b| b.iter().rev().fold(0, |sum, b| sum << 8 | u64::from(*b)));
        objects.into_iter().zip(values).collect()
    } else if seen.iter().any(|s| *s) {
        return Err(INVALID_PARAMETER);
    } else if let [context] = contexts {
        return cards.queue_objects(*context, &objects, Some(c.long(last)), signal);
    } else {
        objects.into_iter().map(|object| (object, c.long(last))).collect()
    };
    match (contexts, signal) {
        ([context], _) => cards.queue(*context, &list, signal),
        (_, Some(how)) => cards.meet(contexts, &list, how),
        _ => Err(INVALID_PARAMETER),
    }
}
