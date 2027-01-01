// SPDX-License-Identifier: MIT
//! The calls of programs for 3D: devices, memory, addresses, work and fences.
//! Like `user.rs` this takes calls apart and checks them, knows no card, and
//! hands on only copies. Works on plain data, also in host tests.
//!
//! Offsets are those of d3dkmthk.h and d3dukmdt.h, `[64 bits, 32 bits]`.
use super::facts::{self, Facts};
use super::objects::{self, How, Objects};
use super::ranges::{self, Ranges};
use super::sharing::{self, Shared, Sharing};
use super::user::{Op, Status, User, ACCESS_VIOLATION, INVALID_PARAMETER, NOT_SUPPORTED, PRIVATE_LIMIT, SUCCESS};
use alloc::vec::Vec;

/// Allocations, fences or handles in one call
const MOST: u32 = 1024;
pub(super) const PAGE: u64 = 4096;
pub type Result<T> = core::result::Result<T, Status>;

/// An allocation that a program wants, or got
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub handle: u32,
    /// For the driver, from the vendor's own library. It may change it.
    pub private: Vec<u8>,
    /// Where the program already has the memory for it, or 0
    pub memory: u64,
}
/// A fence that the program reads itself
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fence {
    pub handle: u32,
    pub seen: u64,
    /// For the card, 0 if it cannot reach it
    pub address: u64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub allocation: u32,
    pub offset: u64,
    pub bytes: u64,
    /// 0 leaves the place to the system.
    pub at: u64,
    pub low: u64,
    /// 0 is no limit.
    pub high: u64,
    pub write: bool,
    pub execute: bool,
    pub protection: u64,
}

/// Commands for the card
#[derive(Debug, PartialEq)]
pub struct Work {
    pub commands: u64,
    pub bytes: u32,
    pub private: Vec<u8>,
    /// The driver only acts as if the card did it.
    pub idle: bool,
    /// Allocations for a screen that it writes to. They only have to be there, because
    /// no screen shows one of them yet.
    pub pictures: Vec<u32>,
}

/// The cards for one program. Everything it names is a handle of its own.
/// Paging is done when a call returns, so its fence has the value already.
pub trait Render {
    fn create_device(&self, adapter: u32) -> Result<u32>;
    fn destroy_device(&self, device: u32) -> Result<()>;
    fn create_context(&self, device: u32, node: u32, private: &mut Vec<u8>) -> Result<u32>;
    fn destroy_context(&self, context: u32) -> Result<()>;
    /// All or none. `common` belongs to all of them. As a `resource` they get a
    /// name for all of them, otherwise it is 0.
    fn create_allocations(&self, device: u32, common: Vec<u8>, list: &mut [Made], resource: bool) -> Result<u32>;
    fn destroy_allocations(&self, device: u32, list: &[u32]) -> Result<()>;
    fn destroy_resource(&self, device: u32, resource: u32) -> Result<()>;
    fn create_paging_queue(&self, device: u32) -> Result<(u32, Fence)>;
    fn destroy_paging_queue(&self, queue: u32) -> Result<()>;
    /// Raises the queue's fence, and returns its value.
    fn paged(&self, queue: u32) -> Result<u64>;
    fn resident(&self, queue: u32, list: &[u32]) -> Result<()>;
    fn evict(&self, device: u32, list: &[u32]) -> Result<()>;
    fn map(&self, queue: u32, view: View) -> Result<u64>;
    fn reserve(&self, owner: u32, view: View) -> Result<u64>;
    fn free(&self, adapter: u32, at: u64, bytes: u64) -> Result<()>;
    /// The same for all of these contexts, or for none.
    fn submit(&self, contexts: &[u32], work: Work) -> Result<()>;
    fn create_fence(&self, device: u32, value: u64) -> Result<Fence>;
    fn destroy_fence(&self, fence: u32) -> Result<()>;
    /// `back`: also to a smaller value
    fn signal(&self, device: u32, list: &[(u32, u64)], back: bool) -> Result<()>;
    /// How often each of these fences went back. Their values do not matter.
    fn times(&self, device: u32, list: &[(u32, u64)]) -> Result<Vec<u64>>;
    /// Until all have their value, or one if `any`. It also counts what they had since they
    /// went back `since` times, or from now on if that is empty.
    fn wait(&self, device: u32, list: &[(u32, u64)], any: bool, since: Vec<u64>) -> Result<()>;
    /// `signal` or wait, when the context gets there
    fn queue(&self, context: u32, list: &[(u32, u64)], signal: Option<How>) -> Result<()>;
    fn lock(&self, device: u32, allocation: u32) -> Result<u64>;
    fn unlock(&self, device: u32, allocation: u32) -> Result<()>;
}

/// One structure of the program
pub(super) struct Call<'a, U> {
    data: &'a [u8],
    at: u64,
    pub(super) narrow: bool,
    pub(super) user: &'a U,
}
pub(super) type At = [usize; 2];
impl<U: User> Call<'_, U> {
    pub(super) fn word(&self, at: At) -> u32 {
        let at = at[self.narrow as usize];
        self.data.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub(super) fn long(&self, at: At) -> u64 {
        u64::from(self.word(at)) | u64::from(self.word(at.map(|a| a + 4))) << 32
    }
    pub(super) fn pointer(&self, at: At) -> u64 {
        if self.narrow { self.word(at).into() } else { self.long(at) }
    }
    pub(super) fn give(&self, at: At, data: &[u8]) -> Result<()> {
        write(self.user, self.at + at[self.narrow as usize] as u64, data)
    }
    pub(super) fn give_pointer(&self, at: At, value: u64) -> Result<()> {
        if self.narrow {
            return self.give(at, &u32::try_from(value).map_err(|_| INVALID_PARAMETER)?.to_le_bytes());
        }
        self.give(at, &value.to_le_bytes())
    }
    pub(super) fn private(&self, at: At, size: At) -> Result<Vec<u8>> {
        private(self.user, self.pointer(at), self.word(size))
    }
    /// Handles in the memory of the program
    pub(super) fn handles(&self, at: At, count: At) -> Result<Vec<u32>> {
        let bytes = self.list(at, self.word(count), 4)?;
        Ok(bytes.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
    }
    /// Fences and the value for each
    fn fences(&self, values: At) -> Result<Vec<(u32, u64)>> {
        let handles = self.handles([8; 2], [4; 2])?;
        let values = self.list(values, handles.len() as u32, 8)?;
        let values = values.chunks_exact(8).map(|b| b.iter().rev().fold(0, |sum, b| sum << 8 | u64::from(*b)));
        Ok(handles.into_iter().zip(values).collect())
    }
    pub(super) fn list(&self, at: At, count: u32, bytes: usize) -> Result<Vec<u8>> {
        let from = self.pointer(at);
        if count == 0 || count > MOST || from == 0 {
            return Err(INVALID_PARAMETER);
        }
        self.user.read(from, count as usize * bytes).ok_or(ACCESS_VIOLATION)
    }
}
impl<'a, U> Call<'a, U> {
    /// One entry of a list that was copied already
    pub(super) fn part<'b>(&self, data: &'b [u8]) -> Call<'b, U> where 'a: 'b {
        Call { data, at: 0, narrow: self.narrow, user: self.user }
    }
}
pub(super) fn write(user: &impl User, at: u64, data: &[u8]) -> Result<()> {
    if data.is_empty() || user.write(at, data) { Ok(()) } else { Err(ACCESS_VIOLATION) }
}
fn private(user: &impl User, from: u64, bytes: u32) -> Result<Vec<u8>> {
    if (from == 0) != (bytes == 0) || bytes > PRIVATE_LIMIT {
        return Err(INVALID_PARAMETER);
    }
    if bytes == 0 { Ok(Vec::new()) } else { user.read(from, bytes as usize).ok_or(ACCESS_VIOLATION) }
}

/// Serves a call for 3D. `data` is the structure at the address `at`.
pub fn serve(op: Op, data: &[u8], at: u64, narrow: bool, user: &impl User, cards: &(impl Render + Facts + Objects + Ranges + Sharing)) -> Status {
    let call = Call { data, at, narrow, user };
    match run(op, &call, cards) {
        Ok(()) => SUCCESS,
        Err(status) => status,
    }
}

fn run<U: User>(op: Op, c: &Call<U>, cards: &(impl Render + Facts + Objects + Ranges + Sharing)) -> Result<()> {
    let first = c.word([0; 2]);
    match op {
        Op::CreateDevice => {
            // The old way of a program with buffers of the kernel
            if c.word([8, 4]) & 1 != 0 {
                return Err(NOT_SUPPORTED);
            }
            let device = cards.create_device(first)?;
            c.give([12, 8], &device.to_le_bytes()).inspect_err(|_| _ = cards.destroy_device(device))
        }
        Op::DestroyDevice => cards.destroy_device(first),
        Op::CreateContextVirtual => create_context(c, first, cards),
        Op::DestroyContext => cards.destroy_context(first),
        Op::CreateAllocation => create_allocations(c, first, cards),
        Op::DestroyAllocation | Op::DestroyAllocation2 => {
            let (resource, count) = (c.word([4; 2]), c.word([16, 12]));
            if resource != 0 {
                return if count == 0 { cards.destroy_resource(first, resource) } else { Err(INVALID_PARAMETER) };
            }
            cards.destroy_allocations(first, &c.handles([8; 2], [16, 12])?)
        }
        Op::CreatePagingQueue => {
            if c.word([24, 20]) != 0 {
                return Err(INVALID_PARAMETER);
            }
            let (queue, fence) = cards.create_paging_queue(first)?;
            let words = [queue, fence.handle].map(u32::to_le_bytes).concat();
            c.give([8; 2], &words)
                .and_then(|_| c.give_pointer([16; 2], fence.seen))
                .inspect_err(|_| _ = cards.destroy_paging_queue(queue))
        }
        Op::DestroyPagingQueue => cards.destroy_paging_queue(first),
        Op::MakeResident => {
            cards.resident(first, &c.handles([8; 2], [4; 2])?)?;
            c.give([32, 24], &[cards.paged(first)?, 0].map(u64::to_le_bytes).concat())
        }
        Op::Evict => {
            cards.evict(first, &c.handles([8; 2], [4; 2])?)?;
            c.give([24, 16], &[0; 8])
        }
        Op::MapGpuVirtualAddress => map(c, first, cards),
        Op::ReserveGpuVirtualAddress => {
            let view = View { bytes: c.long([32; 2]), ..place(c)? };
            if view.bytes == 0 || view.bytes % PAGE != 0 || c.word([40; 2]) > 2 {
                return Err(INVALID_PARAMETER);
            }
            let at = cards.reserve(first, view)?;
            c.give([56; 2], &at.to_le_bytes())
        }
        Op::FreeGpuVirtualAddress => {
            let (at, bytes) = (c.long([8; 2]), c.long([16; 2]));
            if at % PAGE != 0 || bytes == 0 || bytes % PAGE != 0 || at.checked_add(bytes).is_none() {
                return Err(INVALID_PARAMETER);
            }
            cards.free(first, at, bytes)
        }
        Op::SubmitCommand => {
            // D3DDDI_MAX_BROADCAST_CONTEXT and D3DDDI_MAX_WRITTEN_PRIMARIES
            const CONTEXTS: u32 = 64;
            const PICTURES: u32 = 16;
            const IDLE: u32 = 1;
            let (flags, count, pictures) = (c.word([12; 2]), c.word([24; 2]), c.word([300, 292]));
            // Presenting for the window manager, a flag without a description, and
            // lists that are kept for later
            if flags & !IDLE != 0 || c.word([368, 360]) != 0 {
                return Err(NOT_SUPPORTED);
            }
            if count == 0 || count > CONTEXTS || pictures > PICTURES {
                return Err(INVALID_PARAMETER);
            }
            let words = |at: At, count: u32| (0..count as usize).map(|i| c.word(at.map(|a| a + i * 4))).collect::<Vec<_>>();
            let work = Work {
                commands: c.long([0; 2]),
                bytes: c.word([8; 2]),
                private: c.private([288, 284], [296, 288])?,
                idle: flags & IDLE != 0,
                pictures: words([304, 296], pictures),
            };
            cards.submit(&words([28; 2], count), work)
        }
        // D3DDDI_MONITORED_FENCE, not shared. The others are in `objects.rs`.
        Op::CreateSynchronizationObject2 if c.word([8; 2]) == 5 && c.word([12; 2]) & 3 == 0 => {
            let fence = cards.create_fence(first, c.long([16; 2]))?;
            c.give_pointer([24; 2], fence.seen)
                .and_then(|_| c.give([32; 2], &fence.address.to_le_bytes()))
                .and_then(|_| c.give([88; 2], &fence.handle.to_le_bytes()))
                .inspect_err(|_| _ = cards.destroy_fence(fence.handle))
        }
        Op::SignalSynchronizationObjectFromCpu => {
            let how = How::new(c.word([24, 16]))?;
            cards.signal(first, &c.fences([16, 12])?, how.back)
        }
        Op::WaitForSynchronizationObjectFromCpu => {
            // With an event the library in the program waits with a thread, display_wait.h.
            if c.pointer([24, 16]) != 0 {
                return Err(NOT_SUPPORTED);
            }
            // Our library looks first, and waits with another thread. What happens before that
            // thread is here counts as well.
            const LOOK: u32 = 1 << 30;
            const SINCE: u32 = 1 << 31;
            let (list, flags) = (c.fences([16, 12])?, c.word([32, 20]));
            let values = c.pointer([16, 12]);
            if flags & LOOK != 0 {
                let times = cards.times(first, &list)?;
                return write(c.user, values, &times.iter().flat_map(|t| t.to_le_bytes()).collect::<Vec<_>>());
            }
            let since = if flags & SINCE != 0 {
                let after = values.checked_add(list.len() as u64 * 8).ok_or(INVALID_PARAMETER)?;
                let data = c.user.read(after, list.len() * 8).ok_or(ACCESS_VIOLATION)?;
                data.chunks_exact(8).map(|b| b.iter().rev().fold(0, |sum, b| sum << 8 | u64::from(*b))).collect()
            } else {
                Vec::new()
            };
            cards.wait(first, &list, flags & 1 != 0, since)
        }
        Op::UpdateGpuVirtualAddress => ranges::change(c, first, cards),
        Op::SignalSynchronizationObjectFromGpu2 => ranges::signal(c, cards),
        Op::SignalSynchronizationObjectFromGpu => cards.queue(first, &c.fences([16; 2])?, Some(How::default())),
        Op::WaitForSynchronizationObjectFromGpu => cards.queue(first, &c.fences([16; 2])?, None),
        Op::Lock2 => {
            let allocation = c.word([4; 2]);
            let at = cards.lock(first, allocation)?;
            c.give_pointer([16, 12], at).inspect_err(|_| _ = cards.unlock(first, allocation))
        }
        Op::Unlock2 => cards.unlock(first, c.word([4; 2])),
        Op::CreateSynchronizationObject
        | Op::CreateSynchronizationObject2
        | Op::DestroySynchronizationObject
        | Op::SignalSynchronizationObject
        | Op::SignalSynchronizationObject2
        | Op::WaitForSynchronizationObject
        | Op::WaitForSynchronizationObject2 => objects::run(op, c, cards),
        Op::QueryResourceInfo | Op::OpenResource => sharing::run(op, c, cards),
        _ => facts::run(op, c, cards),
    }
}

fn create_context<U: User>(c: &Call<U>, device: u32, cards: &impl Render) -> Result<()> {
    // InitialData and DisableGpuTimeout are hints. Contexts without work, only
    // for fences or for queues of the hardware are something else.
    if c.word([12; 2]) & !0b110 != 0 {
        return Err(NOT_SUPPORTED);
    }
    let mut data = c.private([16; 2], [24, 20])?;
    let context = cards.create_context(device, c.word([4; 2]), &mut data)?;
    let told = if data.is_empty() { Ok(()) } else { write(c.user, c.pointer([16; 2]), &data) };
    told.and_then(|_| c.give([32, 28], &context.to_le_bytes()))
        .inspect_err(|_| _ = cards.destroy_context(context))
}

fn create_allocations<U: User>(c: &Call<U>, device: u32, cards: &(impl Render + Sharing)) -> Result<()> {
    // CreateResource, NonSecure, ExistingSysMem and the hints for caches and
    // clearing. Memory that is protected needs more. What is shared only the same
    // program can open, see `sharing.rs`.
    const EXISTING: u32 = 1 << 5;
    const SHARED: u32 = 1 << 1;
    /// Only for D3DKMTShareObjects, and without a name here
    const BY_HANDLE: u32 = 1 << 6;
    /// SwapChainBackBuffer and NoImplicitSynchronization: nothing here waits by itself.
    const HINTS: u32 = 1 << 10 | 1 << 22;
    const KNOWN: u32 = 1 | SHARED | 1 << 2 | BY_HANDLE | EXISTING | 1 << 8 | 1 << 9 | 1 << 14 | 1 << 18 | HINTS;
    let flags = c.word([56, 36]);
    let resource = flags & 1 != 0;
    // Without the first flag a resource would get more allocations later.
    if flags & !KNOWN != 0 || (!resource && c.word([4; 2]) != 0) {
        return Err(NOT_SUPPORTED);
    }
    let (shared, by_handle) = (flags & SHARED != 0, flags & BY_HANDLE != 0);
    if (shared && !resource) || (by_handle && !shared) {
        return Err(INVALID_PARAMETER);
    }
    let named = shared && !by_handle;
    let common = c.private([32, 20], [40, 24])?;
    let runtime = if named { c.private([16, 12], [24, 16])? } else { Vec::new() };
    // D3DDDI_ALLOCATIONINFO: handle, memory, private data, its size, picture, flags
    let (stride, from) = (if c.narrow { 24 } else { 40 }, c.pointer([48, 32]));
    let list = c.list([48, 32], c.word([44, 28]), stride)?;
    let (mut made, mut places, mut sum) = (Vec::new(), Vec::new(), 0u64);
    for (i, entry) in list.chunks_exact(stride).enumerate() {
        let entry = Call { data: entry, at: from + (i * stride) as u64, narrow: c.narrow, user: c.user };
        let memory = entry.pointer([8, 4]);
        if memory % PAGE != 0 || (memory == 0 && flags & EXISTING != 0) {
            return Err(INVALID_PARAMETER);
        }
        // One at a time. It may be a resource, but not one for others: they would keep
        // pages of this program.
        if memory != 0 && (shared || list.len() != stride) {
            return Err(NOT_SUPPORTED);
        }
        // The limit is for the call, or many small numbers fill the kernel.
        sum += u64::from(entry.word([24, 12]));
        if sum > PRIVATE_LIMIT.into() {
            return Err(INVALID_PARAMETER);
        }
        places.push((entry.at, entry.pointer([16, 8])));
        made.push(Made { handle: 0, private: entry.private([16, 8], [24, 12])?, memory });
    }
    let for_all = if named { common.clone() } else { Vec::new() };
    let group = cards.create_allocations(device, common, &mut made, resource)?;
    let told = made.iter().zip(places).try_for_each(|(m, (at, data))| {
        if !m.private.is_empty() {
            write(c.user, data, &m.private)?;
        }
        write(c.user, at, &m.handle.to_le_bytes())
    });
    let told = told.and_then(|_| if resource { c.give([4; 2], &group.to_le_bytes()) } else { Ok(()) });
    let told = told.and_then(|_| {
        if !shared {
            return Ok(());
        }
        let private = || made.iter().map(|m| m.private.clone()).collect();
        let name = if named { cards.share(device, group, Shared { runtime, common: for_all, private: private() })? } else { 0 };
        c.give([8; 2], &name.to_le_bytes())
    });
    told.inspect_err(|_| {
        let all: Vec<u32> = made.iter().map(|m| m.handle).collect();
        _ = cards.destroy_allocations(device, &all);
    })
}

/// Where the program wants something: `BaseAddress` or a range
fn place<U: User>(c: &Call<U>) -> Result<View> {
    let [at, low, high] = [8, 16, 24].map(|a| c.long([a; 2]));
    if [at, low].iter().any(|a| a % PAGE != 0) || (high != 0 && high < low) {
        return Err(INVALID_PARAMETER);
    }
    Ok(View { allocation: 0, offset: 0, bytes: 0, at, low, high, write: false, execute: false, protection: 0 })
}

fn map<U: User>(c: &Call<U>, queue: u32, cards: &(impl Render + Ranges)) -> Result<()> {
    let (offset, pages, flags) = (c.long([40; 2]), c.long([48; 2]), c.long([56; 2]));
    let bytes = |pages: u64| pages.checked_mul(PAGE).ok_or(INVALID_PARAMETER);
    // Write and Execute, and the two kinds without memory
    let empty = flags & (ranges::ZERO | ranges::NO_ACCESS) != 0;
    if flags & !0xf != 0 {
        return Err(NOT_SUPPORTED);
    }
    if pages == 0 {
        return Err(INVALID_PARAMETER);
    }
    let view = View {
        allocation: c.word([32; 2]),
        offset: bytes(offset)?,
        bytes: bytes(pages)?,
        write: flags & 1 != 0,
        execute: flags & 2 != 0,
        protection: c.long([64; 2]),
        ..place(c)?
    };
    let at = if empty { ranges::set_aside(c, queue, flags, view, cards)? } else { cards.map(queue, view)? };
    c.give([88; 2], &[at, cards.paged(queue)?].map(u64::to_le_bytes).concat())
}
