// SPDX-License-Identifier: MIT
//! The older calls for work that waits for other work: mutexes, semaphores, and fences
//! that only the card sees. Also events, which tell a program that work has ended. They belong to `render.rs` and use its way to read a structure.
//!
//! Waiting and signalling stand in the queue of a context, so a call returns at once.
use super::{
    ranges::Ranges,
    render::{Call, Result},
    user::{Op, User, INVALID_PARAMETER, NOT_SUPPORTED},
};
use alloc::vec::Vec;

/// D3DDDI_MAX_OBJECT_WAITED_ON and D3DDDI_MAX_OBJECT_SIGNALED
const MOST: u32 = 32;
// D3DDDI_SYNCHRONIZATIONOBJECT_TYPE
const MUTEX: u32 = 1;
const SEMAPHORE: u32 = 2;
const FENCE: u32 = 3;
const EVENT: u32 = 4;
/// D3DDDI_MAX_BROADCAST_CONTEXT
pub(super) const TOGETHER: u32 = 64;
// D3DDDICB_SIGNALFLAGS
const AT_SUBMISSION: u32 = 1;
/// EnqueueCpuEvent: no objects, but an event
pub(super) const ENQUEUE_EVENT: u32 = 2;
const ALLOW_REWIND: u32 = 4;

/// How a program wants to signal
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct How {
    /// Already when the work before it starts. Mutexes and semaphores come after it.
    pub early: bool,
    /// A fence may get a smaller value.
    pub back: bool,
}
impl How {
    /// Without the event, which is something else
    pub(super) fn new(flags: u32) -> Result<Self> {
        if flags & !(AT_SUBMISSION | ALLOW_REWIND) != 0 {
            return Err(NOT_SUPPORTED);
        }
        Ok(Self { early: flags & AT_SUBMISSION != 0, back: flags & ALLOW_REWIND != 0 })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Object {
    Mutex { owned: bool },
    Semaphore { most: u32, free: u32 },
    Fence { value: u64 },
}

pub trait Objects {
    fn create_object(&self, device: u32, object: Object) -> Result<u32>;
    /// Signalling it sets this event of the program. Stays usable after the program has
    /// closed the handle.
    fn create_event(&self, device: u32, event: u64) -> Result<u32>;
    /// Sets this event once, when all of these contexts get there.
    fn tell(&self, contexts: &[u32], event: u64) -> Result<()>;
    /// Sets this event once, when all of these fences have their value, or one if `any`.
    fn watch(&self, device: u32, list: &[(u32, u64)], any: bool, event: u64) -> Result<()>;
    /// Any that was made by a program, also a fence that it sees
    fn destroy_object(&self, object: u32) -> Result<()>;
    /// The context signals them, or waits for one after the other, when it gets there.
    /// Fences need a `value`. All or none get into the queue. Without `signal` it waits.
    fn queue_objects(&self, context: u32, list: &[u32], value: Option<u64>, signal: Option<How>) -> Result<()>;
}

pub(super) fn run<U: User>(op: Op, c: &Call<U>, cards: &(impl Objects + Ranges)) -> Result<()> {
    let first = c.word([0; 2]);
    match op {
        Op::CreateSynchronizationObject => create(c, first, (4, 8, 72), cards),
        // Shared ones have to wait.
        Op::CreateSynchronizationObject2 if c.word([12; 2]) & 3 == 0 => create(c, first, (8, 16, 88), cards),
        Op::DestroySynchronizationObject => cards.destroy_object(first),
        Op::WaitForSynchronizationObject => cards.queue_objects(first, &handles(c)?, None, None),
        Op::WaitForSynchronizationObject2 => cards.queue_objects(first, &handles(c)?, Some(c.long([136; 2])), None),
        Op::SignalSynchronizationObject => cards.queue_objects(first, &handles(c)?, None, Some(How::new(c.word([136; 2]))?)),
        Op::SignalSynchronizationObject2 => signal_together(c, first, cards),
        _ => Err(NOT_SUPPORTED),
    }
}

/// The second form, for more contexts than this one
fn signal_together<U: User>(c: &Call<U>, context: u32, cards: &(impl Objects + Ranges)) -> Result<()> {
    let (flags, others) = (c.word([136; 2]), c.word([140; 2]));
    let how = if flags == ENQUEUE_EVENT { How::default() } else { How::new(flags)? };
    if others > TOGETHER {
        return Err(INVALID_PARAMETER);
    }
    let contexts: Vec<u32> = core::iter::once(context).chain((0..others as usize).map(|i| c.word([144 + i * 4; 2]))).collect();
    if flags == ENQUEUE_EVENT {
        return if c.word([4; 2]) == 0 { cards.tell(&contexts, c.pointer([400; 2])) } else { Err(INVALID_PARAMETER) };
    }
    let (list, value) = (handles(c)?, c.long([400; 2]));
    if others == 0 {
        return cards.queue_objects(context, &list, Some(value), Some(how));
    }
    cards.meet(&contexts, &list.into_iter().map(|object| (object, value)).collect::<Vec<_>>(), how)
}

/// Where the kind, its values and the handle stand
fn create<U: User>(c: &Call<U>, device: u32, (kind, values, handle): (usize, usize, usize), cards: &impl Objects) -> Result<()> {
    let [a, b] = [0, 4].map(|i| c.word([values + i; 2]));
    let give = |made: u32| c.give([handle; 2], &made.to_le_bytes()).inspect_err(|_| _ = cards.destroy_object(made));
    let object = match c.word([kind; 2]) {
        EVENT if kind == 8 => return give(cards.create_event(device, c.pointer([values; 2]))?),
        MUTEX => Object::Mutex { owned: a != 0 },
        SEMAPHORE if a == 0 || b > a => return Err(INVALID_PARAMETER),
        SEMAPHORE => Object::Semaphore { most: a, free: b },
        // The first form of the call has no place for its value.
        FENCE if kind == 8 => Object::Fence { value: c.long([values; 2]) },
        _ => return Err(NOT_SUPPORTED),
    };
    give(cards.create_object(device, object)?)
}

/// They stand in the structure itself.
fn handles<U: User>(c: &Call<U>) -> Result<Vec<u32>> {
    let count = c.word([4; 2]);
    if count == 0 || count > MOST {
        return Err(INVALID_PARAMETER);
    }
    Ok((0..count as usize).map(|i| c.word([8 + i * 4; 2])).collect())
}
