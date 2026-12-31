// SPDX-License-Identifier: MIT
//! Connects the calls for 3D with the engine of a card. Programs only know the
//! handles of this file. All programs of a process share one address space on
//! a card, so it has one program of the engine, however many devices it makes.
use super::{
    adapter::{find, Adapter as Running},
    engine::{Engine, Error, Foreign, Protect, Seen, Wish},
    ground::Kernel,
    memory,
    programs::{Program, GONE},
    render::{Fence, Made, Render, Result, View},
    schedule::{self, Item},
    user::{Luid, INVALID_PARAMETER, NOT_SUPPORTED},
};
use super::super::context;
use crate::{
    arch::x86::smp,
    memory::{address::PhysAddr, physmap, virtual_mem},
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{vec, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};

const NO_MEMORY: u32 = 0xc000_0017;
/// STATUS_GRAPHICS_ALLOCATION_BUSY and others come from the driver itself.
const BUSY: u32 = 0xc01e_0102;
/// Things that one program may have
const LIMIT: usize = 1 << 16;
/// What a fence shows after its card is lost, as in Windows
const NEVER: u64 = u64::MAX;

/// Memory that the program sees, where and what
#[derive(Clone)]
struct Window {
    at: u64,
    pieces: Vec<(u64, u64)>,
}
impl Window {
    fn bytes(&self) -> u64 {
        self.pieces.iter().map(|p| p.1).sum()
    }
    /// Out of a program that is not the caller, or has ended. The caller holds
    /// `STATE`, so its page tables are still there. True: flush.
    fn take(&self, owner: u64) -> bool {
        virtual_mem::clear_device_pages(PhysAddr::new(owner), self.at, self.at + self.bytes())
    }
}

enum Kind {
    Device,
    Context(u32),
    /// `locks`: how often the program has locked it, `seen` if at all
    Allocation { id: u32, seen: Option<Window>, locks: u32 },
    /// The handles of its allocations
    Resource(Vec<u32>),
    /// The handle of its fence. Paging ends before a call returns, so the
    /// fence only counts.
    Queue { fence: u32 },
    /// `page`: its value for the kernel, None after the card has gone.
    Fence { id: u32, page: Option<u64>, seen: Window, of_queue: bool },
}
struct Thing {
    number: u32,
    owner: u64,
    luid: Luid,
    /// The handle of the device
    device: u32,
    kind: Kind,
}
/// An address space on a card
struct Space {
    owner: u64,
    luid: Luid,
    program: u32,
    devices: u32,
}
struct State {
    things: Vec<Thing>,
    spaces: Vec<Space>,
    last: u32,
}
static STATE: Spinlock<State> = Spinlock::new(State { things: Vec::new(), spaces: Vec::new(), last: 0 });

impl State {
    fn add(&mut self, owner: u64, luid: Luid, device: u32, kind: Kind) -> Result<u32> {
        if self.things.iter().filter(|t| t.owner == owner).count() >= LIMIT || self.things.try_reserve(1).is_err() {
            return Err(NO_MEMORY);
        }
        // Bit 30 keeps them apart from the handles of cards.
        loop {
            self.last = (self.last + 0x40) & 0x3fff_ffff;
            let number = self.last | 0x4000_0000;
            if self.things.iter().all(|t| t.number != number) {
                let device = if matches!(kind, Kind::Device) { number } else { device };
                self.things.push(Thing { number, owner, luid, device, kind });
                return Ok(number);
            }
        }
    }
    fn get(&self, owner: u64, number: u32) -> Result<&Thing> {
        self.things.iter().find(|t| t.number == number && t.owner == owner).ok_or(INVALID_PARAMETER)
    }
    fn take(&mut self, owner: u64, number: u32, fits: impl Fn(&Kind) -> bool) -> Result<Thing> {
        let found = self.things.iter().position(|t| t.number == number && t.owner == owner && fits(&t.kind));
        found.map(|i| self.things.swap_remove(i)).ok_or(INVALID_PARAMETER)
    }
    fn space(&self, owner: u64, luid: Luid) -> Result<u32> {
        self.spaces.iter().find(|s| s.owner == owner && s.luid == luid).map(|s| s.program).ok_or(INVALID_PARAMETER)
    }
    /// The engine's number of an allocation, on this card
    fn allocation(&self, owner: u64, luid: Luid, number: u32) -> Result<u32> {
        match self.get(owner, number)? {
            Thing { luid: l, kind: Kind::Allocation { id, .. }, .. } if *l == luid => Ok(*id),
            _ => Err(INVALID_PARAMETER),
        }
    }
    fn fence(&self, owner: u64, luid: Luid, number: u32) -> Result<u32> {
        match self.get(owner, number)? {
            Thing { luid: l, kind: Kind::Fence { id, .. }, .. } if *l == luid => Ok(*id),
            _ => Err(INVALID_PARAMETER),
        }
    }
}

fn status(why: Error) -> u32 {
    match why {
        Error::Driver(status) => status,
        Error::Lost | Error::Off | Error::Schedule(schedule::Error::Lost) => GONE,
        Error::Memory(memory::Error::NoSpace) => NO_MEMORY,
        Error::Schedule(schedule::Error::Full) => BUSY,
        Error::Memory(_) | Error::Schedule(schedule::Error::Invalid) => INVALID_PARAMETER,
    }
}

type Own = Engine<Kernel>;
/// Does this on the control thread of the card.
fn on<T: Send + 'static>(luid: Luid, work: impl FnOnce(&mut Own) -> super::engine::Result<T> + Send + 'static) -> Result<T> {
    let card: &'static Running = find(luid).ok_or(GONE)?;
    // Without an answer the card has gone, or it has no 3D.
    let none = || if find(luid).is_some() { NOT_SUPPORTED } else { GONE };
    card.graphics(work).ok_or_else(none)?.map_err(status)
}
/// The same for a caller that must not wait. Nobody hears of an error.
fn later(luid: Luid, work: impl FnOnce(&mut Own) + Send + 'static) {
    if let Some(card) = find(luid) {
        card.later(move |a| drop(a.engine.with(work)));
    }
}

/// The value of a fence. Only under `STATE`, which keeps the page.
fn value(page: Option<u64>) -> u64 {
    let word = page.and_then(|p| physmap::phys_to_virt(PhysAddr::new(p)));
    // SAFETY: a page of the engine with an aligned number, which the card and
    // the engine change at any time.
    word.map_or(NEVER, |at| unsafe { &*(at as *const AtomicU64) }.load(Ordering::Acquire))
}

/// The card is gone. Nobody may wait for it or use its memory any longer.
pub(super) fn gone(luid: Luid) {
    let mut flush = false;
    for thing in STATE.lock().things.iter_mut().filter(|t| t.luid == luid) {
        match &mut thing.kind {
            Kind::Fence { page, seen, .. } => {
                *page = None;
                flush |= seen.take(thing.owner);
            }
            Kind::Allocation { seen: Some(seen), .. } => flush |= seen.take(thing.owner),
            _ => {}
        }
    }
    if flush {
        smp::flush_every_address_space();
    }
}

/// The program has ended. Its page tables are still there.
pub(super) fn ended(owner: u64) {
    let (mut spaces, mut flush) = (Vec::new(), false);
    {
        let mut state = STATE.lock();
        state.things.retain(|t| {
            if t.owner == owner {
                match &t.kind {
                    Kind::Fence { seen, .. } | Kind::Allocation { seen: Some(seen), .. } => flush |= seen.take(owner),
                    _ => {}
                }
            }
            t.owner != owner
        });
        state.spaces.retain(|s| {
            if s.owner == owner {
                spaces.push((s.luid, s.program));
            }
            s.owner != owner
        });
    }
    // No processor may know the memory any more when the engine gets it back.
    if flush {
        smp::flush_every_address_space();
    }
    spaces.into_iter().for_each(|(luid, program)| later(luid, move |e| e.remove_program(program)));
}

impl Program<'_> {
    /// Card and address space behind a handle of any kind
    fn space(&self, number: u32) -> Result<(Luid, u32)> {
        let state = STATE.lock();
        let luid = state.get(self.owner, number)?.luid;
        Ok((luid, state.space(self.owner, luid)?))
    }
    fn device(&self, number: u32) -> Result<(Luid, u32)> {
        match STATE.lock().get(self.owner, number)?.kind {
            Kind::Device => {}
            _ => return Err(INVALID_PARAMETER),
        }
        self.space(number)
    }
    fn context(&self, number: u32) -> Result<(Luid, u32, u32)> {
        let Kind::Context(id) = STATE.lock().get(self.owner, number)?.kind else { return Err(INVALID_PARAMETER) };
        self.space(number).map(|(luid, program)| (luid, program, id))
    }
    fn allocations(&self, luid: Luid, list: &[u32]) -> Result<Vec<u32>> {
        let state = STATE.lock();
        list.iter().map(|n| state.allocation(self.owner, luid, *n)).collect()
    }
    fn fences(&self, luid: Luid, list: &[(u32, u64)]) -> Result<Vec<(u32, u64)>> {
        let state = STATE.lock();
        list.iter().map(|(n, value)| Ok((state.fence(self.owner, luid, *n)?, *value))).collect()
    }
    /// A fence with its page in the program
    fn new_fence(&self, device: u32, value: u64, of_queue: bool) -> Result<Fence> {
        let (luid, program) = self.device(device)?;
        let (id, address, page) = on(luid, move |e| {
            let (id, address) = e.add_seen_fence(program, value)?;
            let page = e.fence_page(program, id).ok_or(Error::Lost)?;
            Ok((id, address, page))
        })?;
        let drop_it = || later(luid, move |e| e.remove_fence(id));
        let pieces = alloc::vec![(page, 4096)];
        let Some(at) = self.user.show(&pieces, false, false) else {
            drop_it();
            return Err(NO_MEMORY);
        };
        let seen = Window { at, pieces: pieces.clone() };
        let made = STATE.lock().add(self.owner, luid, device, Kind::Fence { id, page: Some(page), seen, of_queue });
        let handle = made.inspect_err(|_| {
            if self.user.hide(at, &pieces) {
                drop_it();
            }
        })?;
        Ok(Fence { handle, seen: at, address })
    }
    fn drop_fence(&self, fence: u32, of_queue: bool) -> Result<()> {
        let fits = |k: &Kind| matches!(k, Kind::Fence { of_queue: q, .. } if *q == of_queue);
        let thing = STATE.lock().take(self.owner, fence, fits)?;
        let Kind::Fence { id, seen, .. } = thing.kind else { return Err(INVALID_PARAMETER) };
        // If the program may still see it, the engine keeps it until the end.
        if !self.user.hide(seen.at, &seen.pieces) {
            return Ok(());
        }
        on(thing.luid, move |e| Ok(e.remove_fence(id)))
    }
    /// Takes allocations out of the books, and out of the program if it has
    /// locked them. Returns those that the engine may remove.
    fn give_up(&self, luid: Luid, program: u32, things: Vec<Thing>) -> Vec<u32> {
        let mut free = Vec::new();
        for thing in things {
            let Kind::Allocation { id, seen, .. } = thing.kind else { continue };
            if let Some(seen) = seen {
                if !self.user.hide(seen.at, &seen.pieces) {
                    continue;
                }
                later(luid, move |e| drop(e.unlock(program, id)));
            }
            free.push(id);
        }
        free
    }
}

impl Render for Program<'_> {
    fn create_device(&self, adapter: u32) -> Result<u32> {
        let luid = self.luid(adapter)?;
        let known = STATE.lock().space(self.owner, luid).ok();
        let program = match known {
            Some(program) => program,
            None => on(luid, |e| e.add_program())?,
        };
        let mut state = STATE.lock();
        // Another thread may have been faster, or the first device has gone.
        let i = state.spaces.iter().position(|s| s.owner == self.owner && s.luid == luid);
        let i = match i {
            Some(i) if known.is_some_and(|p| p != state.spaces[i].program) => return Err(BUSY),
            Some(i) => {
                if known.is_none() {
                    later(luid, move |e| e.remove_program(program));
                }
                i
            }
            None if known.is_some() => return Err(BUSY),
            None => {
                state.spaces.push(Space { owner: self.owner, luid, program, devices: 0 });
                state.spaces.len() - 1
            }
        };
        state.spaces[i].devices += 1;
        let made = state.add(self.owner, luid, 0, Kind::Device);
        drop(state);
        made.inspect_err(|_| self.leave(luid))
    }
    fn destroy_device(&self, device: u32) -> Result<()> {
        let (luid, program) = self.device(device)?;
        let mut state = STATE.lock();
        state.take(self.owner, device, |k| matches!(k, Kind::Device))?;
        let (mut own, mut i) = (Vec::new(), 0);
        while i < state.things.len() {
            if state.things[i].device == device && state.things[i].owner == self.owner {
                own.push(state.things.swap_remove(i));
            } else {
                i += 1;
            }
        }
        drop(state);
        let (mut contexts, mut fences, mut memory) = (Vec::new(), Vec::new(), Vec::new());
        for thing in own {
            match thing.kind {
                Kind::Context(id) => contexts.push(id),
                Kind::Fence { id, seen, .. } if self.user.hide(seen.at, &seen.pieces) => fences.push(id),
                Kind::Allocation { .. } => memory.push(thing),
                _ => {}
            }
        }
        let memory = self.give_up(luid, program, memory);
        let done = on(luid, move |e| {
            // Contexts first, because they use the rest.
            contexts.into_iter().for_each(|id| e.remove_context(program, id));
            memory.into_iter().for_each(|id| drop(e.remove_allocation(program, id)));
            fences.into_iter().for_each(|id| e.remove_fence(id));
            Ok(())
        });
        self.leave(luid);
        done
    }
    fn create_context(&self, device: u32, node: u32, private: &mut Vec<u8>) -> Result<u32> {
        let (luid, program) = self.device(device)?;
        let data = private.clone();
        let id = on(luid, move |e| e.add_context(program, node, &data))?;
        let made = STATE.lock().add(self.owner, luid, device, Kind::Context(id));
        made.inspect_err(|_| later(luid, move |e| e.remove_context(program, id)))
    }
    fn destroy_context(&self, context: u32) -> Result<()> {
        let (luid, program, id) = self.context(context)?;
        STATE.lock().take(self.owner, context, |k| matches!(k, Kind::Context(_)))?;
        on(luid, move |e| Ok(e.remove_context(program, id)))
    }
    fn create_allocations(&self, device: u32, common: Vec<u8>, list: &mut [Made], resource: bool) -> Result<u32> {
        let (luid, program) = self.device(device)?;
        let made = match list {
            [m] if m.memory != 0 => {
                // The program may write there, or the card could for it.
                let (pages, keeper) = self.user.hold(m.memory).ok_or(INVALID_PARAMETER)?;
                let wish = Wish { private: m.private.clone(), common };
                on(luid, move |e| Ok(vec![e.add_foreign(program, wish, Foreign { pages, keeper })?]))?
            }
            _ => {
                let private = list.iter().map(|m| m.private.clone()).collect();
                on(luid, move |e| e.add_allocations(program, private, common, resource))?
            }
        };
        let ids: Vec<u32> = made.iter().map(|m| m.0).collect();
        let mut state = STATE.lock();
        let mut handles = Vec::new();
        let mut add = |kind| -> Result<u32> {
            let handle = state.add(self.owner, luid, device, kind)?;
            handles.push(handle);
            Ok(handle)
        };
        let result = made.into_iter().zip(list).try_for_each(|((id, private), m)| {
            *m = Made { handle: add(Kind::Allocation { id, seen: None, locks: 0 })?, private, memory: m.memory };
            Ok(())
        });
        let group = result.and_then(|_| {
            if resource { state.add(self.owner, luid, device, Kind::Resource(handles.clone())) } else { Ok(0) }
        });
        group.inspect_err(|_| {
            state.things.retain(|t| t.owner != self.owner || !handles.contains(&t.number));
            later(luid, move |e| ids.into_iter().for_each(|id| drop(e.remove_allocation(program, id))));
        })
    }
    fn destroy_allocations(&self, device: u32, list: &[u32]) -> Result<()> {
        let (luid, program) = self.device(device)?;
        self.allocations(luid, list)?;
        let fits = |k: &Kind| matches!(k, Kind::Allocation { .. });
        let mut state = STATE.lock();
        // One that is named twice, or that another thread has just destroyed, is skipped.
        let things = list.iter().filter_map(|n| state.take(self.owner, *n, fits).ok()).collect();
        drop(state);
        let ids = self.give_up(luid, program, things);
        on(luid, move |e| ids.into_iter().try_for_each(|id| e.remove_allocation(program, id)))
    }
    fn destroy_resource(&self, device: u32, resource: u32) -> Result<()> {
        self.device(device)?;
        let thing = STATE.lock().take(self.owner, resource, |k| matches!(k, Kind::Resource(_)))?;
        let Kind::Resource(mut list) = thing.kind else { return Err(INVALID_PARAMETER) };
        // Some may have gone on their own.
        list.retain(|n| STATE.lock().allocation(self.owner, thing.luid, *n).is_ok());
        if list.is_empty() { Ok(()) } else { self.destroy_allocations(device, &list) }
    }
    fn create_paging_queue(&self, device: u32) -> Result<(u32, Fence)> {
        let (luid, _) = self.device(device)?;
        let fence = self.new_fence(device, 0, true)?;
        let made = STATE.lock().add(self.owner, luid, device, Kind::Queue { fence: fence.handle });
        let queue = made.inspect_err(|_| drop(self.drop_fence(fence.handle, true)))?;
        Ok((queue, fence))
    }
    fn destroy_paging_queue(&self, queue: u32) -> Result<()> {
        let thing = STATE.lock().take(self.owner, queue, |k| matches!(k, Kind::Queue { .. }))?;
        let Kind::Queue { fence } = thing.kind else { return Err(INVALID_PARAMETER) };
        self.drop_fence(fence, true)
    }
    fn paged(&self, queue: u32) -> Result<u64> {
        let (luid, id) = {
            let state = STATE.lock();
            let Kind::Queue { fence } = state.get(self.owner, queue)?.kind else { return Err(INVALID_PARAMETER) };
            let luid = state.get(self.owner, fence)?.luid;
            (luid, state.fence(self.owner, luid, fence)?)
        };
        on(luid, move |e| {
            let next = e.fence(id).ok_or(Error::Lost)?.checked_add(1).ok_or(Error::Lost)?;
            e.signal(id, next)?;
            Ok(next)
        })
    }
    fn resident(&self, queue: u32, list: &[u32]) -> Result<()> {
        let (luid, program) = self.space(queue)?;
        let ids = self.allocations(luid, list)?;
        on(luid, move |e| {
            for (i, id) in ids.iter().enumerate() {
                if let Err(why) = e.want(program, *id) {
                    ids[..i].iter().for_each(|id| drop(e.release(program, *id)));
                    return Err(why);
                }
            }
            Ok(())
        })
    }
    fn evict(&self, device: u32, list: &[u32]) -> Result<()> {
        let (luid, program) = self.device(device)?;
        let ids = self.allocations(luid, list)?;
        on(luid, move |e| ids.into_iter().try_for_each(|id| e.release(program, id)))
    }
    fn map(&self, queue: u32, v: View) -> Result<u64> {
        let (luid, program) = self.space(queue)?;
        let id = self.allocations(luid, &[v.allocation])?[0];
        let protect = Protect { write: v.write, execute: v.execute, driver: v.protection };
        on(luid, move |e| e.map_between(program, id, (v.offset, v.bytes), (v.at, v.low, v.high), protect))
    }
    /// `owner`: a queue for paging or a card
    fn reserve(&self, owner: u32, v: View) -> Result<u64> {
        let (luid, program) = match self.space(owner) {
            Ok(both) => both,
            Err(_) => {
                let luid = self.luid(owner)?;
                (luid, STATE.lock().space(self.owner, luid)?)
            }
        };
        on(luid, move |e| e.reserve(program, v.bytes, (v.at, v.low, v.high)))
    }
    fn free(&self, adapter: u32, at: u64, bytes: u64) -> Result<()> {
        let luid = self.luid(adapter)?;
        let program = STATE.lock().space(self.owner, luid)?;
        on(luid, move |e| e.unmap(program, at, bytes))
    }
    fn submit(&self, context: u32, commands: u64, bytes: u32, private: Vec<u8>) -> Result<()> {
        let (luid, program, id) = self.context(context)?;
        on(luid, move |e| e.submit(program, id, commands, bytes, private).map(|_| ()))
    }
    fn create_fence(&self, device: u32, value: u64) -> Result<Fence> {
        self.new_fence(device, value, false)
    }
    fn destroy_fence(&self, fence: u32) -> Result<()> {
        self.drop_fence(fence, false)
    }
    fn signal(&self, device: u32, list: &[(u32, u64)]) -> Result<()> {
        let (luid, _) = self.device(device)?;
        let list = self.fences(luid, list)?;
        on(luid, move |e| list.into_iter().try_for_each(|(id, value)| e.signal(id, value)))
    }
    fn wait(&self, device: u32, list: &[(u32, u64)], any: bool) -> Result<()> {
        self.device(device)?;
        loop {
            {
                let state = STATE.lock();
                let mut reached = 0;
                for (number, wanted) in list {
                    let Kind::Fence { page, .. } = &state.get(self.owner, *number)?.kind else {
                        return Err(INVALID_PARAMETER);
                    };
                    match value(*page) {
                        NEVER if *wanted != NEVER => return Err(GONE),
                        now => reached += usize::from(now >= *wanted),
                    }
                }
                if reached == list.len() || (any && reached != 0) {
                    return Ok(());
                }
            }
            // The program is to end, also when its card never gets there.
            if scheduler::user_retirement_requested() {
                return Err(GONE);
            }
            context::pause(1);
        }
    }
    fn queue(&self, context: u32, list: &[(u32, u64)], signal: bool) -> Result<()> {
        let (luid, program, id) = self.context(context)?;
        let list = self.fences(luid, list)?;
        on(luid, move |e| {
            list.into_iter().try_for_each(|(fence, value)| {
                let item = if signal { Item::Signal { fence, value } } else { Item::Wait { fence, value } };
                e.push(program, id, item)
            })
        })
    }
    fn lock(&self, device: u32, allocation: u32) -> Result<u64> {
        let (luid, program) = self.device(device)?;
        // Again: the same address
        let again = |state: &mut State| match state.things.iter_mut().find(|t| t.number == allocation && t.owner == self.owner) {
            Some(Thing { luid: l, kind: Kind::Allocation { id, seen, locks }, .. }) if *l == luid => {
                if let Some(seen) = seen {
                    *locks = locks.checked_add(1).ok_or(NO_MEMORY)?;
                    return Ok((*id, Some(seen.at)));
                }
                Ok((*id, None))
            }
            _ => Err(INVALID_PARAMETER),
        };
        let (id, known) = again(&mut *STATE.lock())?;
        if let Some(at) = known {
            return Ok(at);
        }
        let (pieces, combine) = match on(luid, move |e| e.lock(program, id))? {
            Seen::Card { physical, bytes } => (alloc::vec![(physical, bytes)], true),
            Seen::Pages(pages) => (join(&pages), false),
        };
        let unlock = || later(luid, move |e| drop(e.unlock(program, id)));
        let Some(at) = self.user.show(&pieces, true, combine) else {
            unlock();
            return Err(NO_MEMORY);
        };
        // Another thread may have locked or destroyed it meanwhile.
        let mut state = STATE.lock();
        let result = again(&mut *state);
        if let Ok((_, None)) = result {
            for t in state.things.iter_mut().filter(|t| t.number == allocation) {
                if let Kind::Allocation { seen, locks, .. } = &mut t.kind {
                    (*seen, *locks) = (Some(Window { at, pieces: pieces.clone() }), 1);
                }
            }
            return Ok(at);
        }
        drop(state);
        if self.user.hide(at, &pieces) {
            unlock();
        }
        result.and_then(|(_, at)| at.ok_or(INVALID_PARAMETER))
    }
    fn unlock(&self, device: u32, allocation: u32) -> Result<()> {
        let (luid, program) = self.device(device)?;
        let (id, seen) = {
            let mut state = STATE.lock();
            let thing = state.things.iter_mut().find(|t| t.number == allocation && t.owner == self.owner);
            let Some(Thing { kind: Kind::Allocation { id, seen, locks }, .. }) = thing else { return Err(INVALID_PARAMETER) };
            if *locks == 0 {
                return Err(INVALID_PARAMETER);
            }
            *locks -= 1;
            if *locks != 0 {
                return Ok(());
            }
            (*id, seen.take())
        };
        let Some(seen) = seen else { return Ok(()) };
        if !self.user.hide(seen.at, &seen.pieces) {
            return Ok(());
        }
        on(luid, move |e| e.unlock(program, id))
    }
}
#[cfg(feature = "display-escape-test")]
impl Program<'_> {
    /// Private data only for the driver of the card that the program has opened,
    /// with its own device and context on just this card.
    pub(super) fn hand_over(&self, escape: &super::user::Escape, data: &mut [u8]) -> Result<()> {
        let luid = self.luid(escape.adapter)?;
        let on_card = |other: Luid| if other == luid { Ok(()) } else { Err(INVALID_PARAMETER) };
        let has_device = escape.device != 0;
        if has_device {
            on_card(self.device(escape.device)?.0)?;
        }
        let context = match escape.context {
            0 => None,
            number => {
                let (other, _, id) = self.context(number)?;
                on_card(other)?;
                Some(id)
            }
        };
        let program = STATE.lock().space(self.owner, luid).ok();
        let (flags, mut copy) = (escape.flags, data.to_vec());
        let result = on(luid, move |e| e.escape(program, has_device, context, flags, &mut copy).map(|_| copy));
        // The contents stay private to the driver.
        crate::serial_println!("NT display: escape with {} bytes, flags {:#x}: {:#x}", data.len(), flags, result.as_ref().err().unwrap_or(&0));
        data.copy_from_slice(&result?);
        Ok(())
    }
}
impl Program<'_> {
    /// One device less on this card
    fn leave(&self, luid: Luid) {
        let mut state = STATE.lock();
        let Some(i) = state.spaces.iter().position(|s| s.owner == self.owner && s.luid == luid) else { return };
        state.spaces[i].devices -= 1;
        if state.spaces[i].devices == 0 {
            let program = state.spaces.swap_remove(i).program;
            drop(state);
            later(luid, move |e| e.remove_program(program));
        }
    }
}

/// Pages one after the other become one piece.
fn join(pages: &[u64]) -> Vec<(u64, u64)> {
    let mut pieces: Vec<(u64, u64)> = Vec::new();
    for &page in pages {
        match pieces.last_mut() {
            Some((start, bytes)) if *start + *bytes == page => *bytes += 4096,
            _ => pieces.push((page, 4096)),
        }
    }
    pieces
}
