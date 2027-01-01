// SPDX-License-Identifier: MIT
//! The calls of programs for 3D: devices, memory, addresses, work and fences.
//! Like `user.rs` this takes calls apart and checks them, knows no card, and
//! hands on only copies. Works on plain data, also in host tests.
//!
//! Offsets are those of d3dkmthk.h and d3dukmdt.h, `[64 bits, 32 bits]`.
use super::user::{Op, Status, User, ACCESS_VIOLATION, INVALID_PARAMETER, NOT_SUPPORTED, PRIVATE_LIMIT, SUCCESS};
use alloc::vec::Vec;

/// Allocations, fences or handles in one call
const MOST: u32 = 1024;
const PAGE: u64 = 4096;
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
    fn submit(&self, context: u32, commands: u64, bytes: u32, private: Vec<u8>) -> Result<()>;
    fn create_fence(&self, device: u32, value: u64) -> Result<Fence>;
    fn destroy_fence(&self, fence: u32) -> Result<()>;
    fn signal(&self, device: u32, list: &[(u32, u64)]) -> Result<()>;
    /// Until all have their value, or one if `any`
    fn wait(&self, device: u32, list: &[(u32, u64)], any: bool) -> Result<()>;
    /// `signal` or wait, when the context gets there
    fn queue(&self, context: u32, list: &[(u32, u64)], signal: bool) -> Result<()>;
    fn lock(&self, device: u32, allocation: u32) -> Result<u64>;
    fn unlock(&self, device: u32, allocation: u32) -> Result<()>;
}

/// One structure of the program
struct Call<'a, U> {
    data: &'a [u8],
    at: u64,
    narrow: bool,
    user: &'a U,
}
type At = [usize; 2];
impl<U: User> Call<'_, U> {
    fn word(&self, at: At) -> u32 {
        let at = at[self.narrow as usize];
        self.data.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn long(&self, at: At) -> u64 {
        u64::from(self.word(at)) | u64::from(self.word(at.map(|a| a + 4))) << 32
    }
    fn pointer(&self, at: At) -> u64 {
        if self.narrow { self.word(at).into() } else { self.long(at) }
    }
    fn give(&self, at: At, data: &[u8]) -> Result<()> {
        write(self.user, self.at + at[self.narrow as usize] as u64, data)
    }
    fn give_pointer(&self, at: At, value: u64) -> Result<()> {
        if self.narrow {
            return self.give(at, &u32::try_from(value).map_err(|_| INVALID_PARAMETER)?.to_le_bytes());
        }
        self.give(at, &value.to_le_bytes())
    }
    fn private(&self, at: At, size: At) -> Result<Vec<u8>> {
        private(self.user, self.pointer(at), self.word(size))
    }
    /// Handles in the memory of the program
    fn handles(&self, at: At, count: At) -> Result<Vec<u32>> {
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
    fn list(&self, at: At, count: u32, bytes: usize) -> Result<Vec<u8>> {
        let from = self.pointer(at);
        if count == 0 || count > MOST || from == 0 {
            return Err(INVALID_PARAMETER);
        }
        self.user.read(from, count as usize * bytes).ok_or(ACCESS_VIOLATION)
    }
}
fn write(user: &impl User, at: u64, data: &[u8]) -> Result<()> {
    if user.write(at, data) { Ok(()) } else { Err(ACCESS_VIOLATION) }
}
fn private(user: &impl User, from: u64, bytes: u32) -> Result<Vec<u8>> {
    if (from == 0) != (bytes == 0) || bytes > PRIVATE_LIMIT {
        return Err(INVALID_PARAMETER);
    }
    if bytes == 0 { Ok(Vec::new()) } else { user.read(from, bytes as usize).ok_or(ACCESS_VIOLATION) }
}

/// Serves a call for 3D. `data` is the structure at the address `at`.
pub fn serve(op: Op, data: &[u8], at: u64, narrow: bool, user: &impl User, cards: &impl Render) -> Status {
    let call = Call { data, at, narrow, user };
    match run(op, &call, cards) {
        Ok(()) => SUCCESS,
        Err(status) => status,
    }
}

fn run<U: User>(op: Op, c: &Call<U>, cards: &impl Render) -> Result<()> {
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
            // One context, no flags, no pictures of the screen
            if c.word([24; 2]) != 1 || c.word([12; 2]) != 0 || c.word([300, 292]) != 0 || c.word([368, 360]) != 0 {
                return Err(NOT_SUPPORTED);
            }
            cards.submit(c.word([28; 2]), c.long([0; 2]), c.word([8; 2]), c.private([288, 284], [296, 288])?)
        }
        Op::CreateSynchronizationObject2 => {
            const MONITORED: u32 = 5;
            // Shared ones, and those of other kinds, have to wait.
            if c.word([8; 2]) != MONITORED || c.word([12; 2]) & 3 != 0 {
                return Err(NOT_SUPPORTED);
            }
            let fence = cards.create_fence(first, c.long([16; 2]))?;
            c.give_pointer([24; 2], fence.seen)
                .and_then(|_| c.give([32; 2], &fence.address.to_le_bytes()))
                .and_then(|_| c.give([88; 2], &fence.handle.to_le_bytes()))
                .inspect_err(|_| _ = cards.destroy_fence(fence.handle))
        }
        Op::DestroySynchronizationObject => cards.destroy_fence(first),
        Op::SignalSynchronizationObjectFromCpu => cards.signal(first, &c.fences([16, 12])?),
        Op::WaitForSynchronizationObjectFromCpu => {
            // With an event the call would return at once.
            if c.pointer([24, 16]) != 0 {
                return Err(NOT_SUPPORTED);
            }
            cards.wait(first, &c.fences([16, 12])?, c.word([32, 20]) & 1 != 0)
        }
        Op::SignalSynchronizationObjectFromGpu => cards.queue(first, &c.fences([16; 2])?, true),
        Op::WaitForSynchronizationObjectFromGpu => cards.queue(first, &c.fences([16; 2])?, false),
        Op::Lock2 => {
            let allocation = c.word([4; 2]);
            let at = cards.lock(first, allocation)?;
            c.give_pointer([16, 12], at).inspect_err(|_| _ = cards.unlock(first, allocation))
        }
        Op::Unlock2 => cards.unlock(first, c.word([4; 2])),
        _ => Err(NOT_SUPPORTED),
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

fn create_allocations<U: User>(c: &Call<U>, device: u32, cards: &impl Render) -> Result<()> {
    // CreateResource, NonSecure, ExistingSysMem and the hints for caches and
    // clearing. Memory that is shared or protected needs more.
    const EXISTING: u32 = 1 << 5;
    const KNOWN: u32 = 1 | 1 << 2 | EXISTING | 1 << 8 | 1 << 9 | 1 << 14 | 1 << 18;
    let flags = c.word([56, 36]);
    let resource = flags & 1 != 0;
    // Without the first flag a resource would get more allocations later.
    if flags & !KNOWN != 0 || c.word([8; 2]) != 0 || (!resource && c.word([4; 2]) != 0) {
        return Err(NOT_SUPPORTED);
    }
    let common = c.private([32, 20], [40, 24])?;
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
        // One at a time, and not as a part of something
        if memory != 0 && (resource || list.len() != stride) {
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
    let group = cards.create_allocations(device, common, &mut made, resource)?;
    let told = made.iter().zip(places).try_for_each(|(m, (at, data))| {
        if !m.private.is_empty() {
            write(c.user, data, &m.private)?;
        }
        write(c.user, at, &m.handle.to_le_bytes())
    });
    let told = told.and_then(|_| if resource { c.give([4; 2], &group.to_le_bytes()) } else { Ok(()) });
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

fn map<U: User>(c: &Call<U>, queue: u32, cards: &impl Render) -> Result<()> {
    let (offset, pages, flags) = (c.long([40; 2]), c.long([48; 2]), c.long([56; 2]));
    let bytes = |pages: u64| pages.checked_mul(PAGE).ok_or(INVALID_PARAMETER);
    // Write and Execute. Ranges of zeros or without access wait for a need.
    if flags & !3 != 0 {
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
    let at = cards.map(queue, view)?;
    c.give([88; 2], &[at, cards.paged(queue)?].map(u64::to_le_bytes).concat())
}
