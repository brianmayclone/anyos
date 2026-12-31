// SPDX-License-Identifier: MIT
//! Connects the calls for 3D with the engine of a card. Programs only know the
//! handles of this file. All programs of a process share one address space on
//! a card, so it has one program of the engine, however many devices it makes.
use super::{
    adapter::{find, Adapter as Running},
    engine::{Engine, Error, Wish},
    ground::Kernel,
    memory,
    programs::{Program, GONE},
    render::{Fence, Made, Render, Result, View},
    schedule::{self, Item},
    user::{Luid, INVALID_PARAMETER, NOT_SUPPORTED},
};
use super::super::context;
use crate::{fs::vfs::shm::Object, memory::physmap, sync::spinlock::Spinlock, task::scheduler};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

const NO_MEMORY: u32 = 0xc000_0017;
/// STATUS_GRAPHICS_ALLOCATION_BUSY and others come from the driver itself.
const BUSY: u32 = 0xc01e_0102;
/// Things that one program may have
const LIMIT: usize = 1 << 16;
/// What a fence shows after its card is lost, as in Windows
const NEVER: u64 = u64::MAX;

/// One word that the program reads. Only the kernel writes it.
struct Board(Object);
impl Board {
    fn new(value: u64) -> Option<Self> {
        let board = Self(Object::zeroed(4096).ok()?);
        board.word()?.store(value, Ordering::Release);
        Some(board)
    }
    fn word(&self) -> Option<&AtomicU64> {
        let at = physmap::phys_to_virt(*self.0.frames().first()?)?;
        // SAFETY: the object owns this page, and everybody uses it atomically.
        Some(unsafe { &*(at as *const AtomicU64) })
    }
}

enum Kind {
    Device,
    Context(u32),
    Allocation(u32),
    /// The handle of its fence. Paging ends before a call returns, so the
    /// fence only counts.
    Queue { fence: u32 },
    /// `id`: none for the fence of a queue
    Fence { id: Option<u32>, board: Board, seen: u64 },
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
            Thing { luid: l, kind: Kind::Allocation(id), .. } if *l == luid => Ok(*id),
            _ => Err(INVALID_PARAMETER),
        }
    }
    fn fence(&self, owner: u64, luid: Luid, number: u32) -> Result<u32> {
        match self.get(owner, number)? {
            Thing { luid: l, kind: Kind::Fence { id: Some(id), .. }, .. } if *l == luid => Ok(*id),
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

/// Shows programs how far the fences of this card are. Called by its control
/// thread after every step of the engine.
pub(super) fn publish(card: &Running) {
    let (luid, state) = (card.luid(), STATE.lock());
    if !state.things.iter().any(|t| t.luid == luid) {
        return;
    }
    card.engine.with(|engine| {
        for thing in state.things.iter().filter(|t| t.luid == luid) {
            let Kind::Fence { id: Some(id), board, .. } = &thing.kind else { continue };
            let lost = state.space(thing.owner, luid).map_or(true, |p| engine.lost(p));
            let value = if lost { NEVER } else { engine.fence(*id).unwrap_or(NEVER) };
            if let Some(word) = board.word() {
                word.store(value, Ordering::Release);
            }
        }
    });
}
/// The card is gone. Nobody may wait for it any longer.
pub(super) fn gone(luid: Luid) {
    for thing in STATE.lock().things.iter().filter(|t| t.luid == luid) {
        if let Kind::Fence { board, .. } = &thing.kind {
            board.word().inspect(|w| w.store(NEVER, Ordering::Release));
        }
    }
}

/// The program has ended. Its views of the boards went with its memory.
pub(super) fn ended(owner: u64) {
    let (mut fences, mut spaces) = (Vec::new(), Vec::new());
    {
        let mut state = STATE.lock();
        state.things.retain(|t| {
            if let (true, Kind::Fence { id: Some(id), .. }) = (t.owner == owner, &t.kind) {
                fences.push((t.luid, *id));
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
    // First the work that may use them
    spaces.into_iter().for_each(|(luid, program)| later(luid, move |e| e.remove_program(program)));
    fences.into_iter().for_each(|(luid, id)| later(luid, move |e| e.remove_fence(id)));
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
    fn board(&self, luid: Luid, device: u32, id: Option<u32>, value: u64) -> Result<Fence> {
        let board = Board::new(value).ok_or(NO_MEMORY)?;
        let seen = self.user.show(&board.0).ok_or(NO_MEMORY)?;
        let made = STATE.lock().add(self.owner, luid, device, Kind::Fence { id, board, seen });
        let handle = made.inspect_err(|_| self.user.hide(seen))?;
        // The card has no address for it yet, only for work of the scheduler.
        Ok(Fence { handle, seen, address: 0 })
    }
    fn drop_fence(&self, fence: u32, of_queue: bool) -> Result<()> {
        let fits = |k: &Kind| matches!(k, Kind::Fence { id, .. } if id.is_none() == of_queue);
        let thing = STATE.lock().take(self.owner, fence, fits)?;
        let Kind::Fence { id, seen, .. } = thing.kind else { return Err(INVALID_PARAMETER) };
        self.user.hide(seen);
        id.map_or(Ok(()), |id| on(thing.luid, move |e| Ok(e.remove_fence(id))))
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
        let mut work = Vec::new();
        for thing in own {
            if let Kind::Fence { seen, .. } = &thing.kind {
                self.user.hide(*seen);
            }
            work.push(thing.kind);
        }
        let done = on(luid, move |e| {
            // Contexts first, because they use the rest.
            for kind in &work {
                if let Kind::Context(id) = kind {
                    e.remove_context(program, *id);
                }
            }
            for kind in &work {
                match kind {
                    Kind::Allocation(id) => drop(e.remove_allocation(program, *id)),
                    Kind::Fence { id: Some(id), .. } => e.remove_fence(*id),
                    _ => {}
                }
            }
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
    fn create_allocations(&self, device: u32, common: &[u8], list: &mut [Made]) -> Result<()> {
        let (luid, program) = self.device(device)?;
        let wishes: Vec<Wish> =
            list.iter().map(|m| Wish { private: m.private.clone(), common: common.to_vec() }).collect();
        let made = on(luid, move |e| {
            let mut made: Vec<(u32, Vec<u8>)> = Vec::new();
            for wish in wishes {
                match e.add_allocation(program, wish) {
                    Ok(one) => made.push(one),
                    Err(why) => {
                        made.iter().for_each(|(id, _)| drop(e.remove_allocation(program, *id)));
                        return Err(why);
                    }
                }
            }
            Ok(made)
        })?;
        let mut state = STATE.lock();
        for (i, (id, private)) in made.iter().enumerate() {
            match state.add(self.owner, luid, device, Kind::Allocation(*id)) {
                Ok(handle) => list[i] = Made { handle, private: private.clone() },
                Err(why) => {
                    let mine = |t: &Thing| list[..i].iter().any(|m| m.handle == t.number);
                    state.things.retain(|t| !mine(t));
                    drop(state);
                    later(luid, move |e| made.iter().for_each(|(id, _)| drop(e.remove_allocation(program, *id))));
                    return Err(why);
                }
            }
        }
        Ok(())
    }
    fn destroy_allocations(&self, device: u32, list: &[u32]) -> Result<()> {
        let (luid, program) = self.device(device)?;
        let ids = self.allocations(luid, list)?;
        STATE.lock().things.retain(|t| t.owner != self.owner || !list.contains(&t.number));
        on(luid, move |e| ids.into_iter().try_for_each(|id| e.remove_allocation(program, id)))
    }
    fn create_paging_queue(&self, device: u32) -> Result<(u32, Fence)> {
        let (luid, _) = self.device(device)?;
        let fence = self.board(luid, device, None, 0)?;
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
        let state = STATE.lock();
        let Kind::Queue { fence } = state.get(self.owner, queue)?.kind else { return Err(INVALID_PARAMETER) };
        let Kind::Fence { board, .. } = &state.get(self.owner, fence)?.kind else { return Err(INVALID_PARAMETER) };
        let word = board.word().ok_or(INVALID_PARAMETER)?;
        Ok(word.fetch_add(1, Ordering::AcqRel) + 1)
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
        // Bits of the driver for the page tables are not handed on yet.
        if v.protection != 0 {
            return Err(NOT_SUPPORTED);
        }
        let (luid, program) = self.space(queue)?;
        let id = self.allocations(luid, &[v.allocation])?[0];
        on(luid, move |e| {
            let at = e.map(program, id, v.offset, v.bytes, v.at, v.write)?;
            let fits = at >= v.low && (v.high == 0 || at + v.bytes <= v.high);
            if v.at == 0 && !fits {
                e.unmap(program, at, v.bytes)?;
                return Err(Error::Memory(memory::Error::NoSpace));
            }
            Ok(at)
        })
    }
    // The engine cannot keep a range free for later yet.
    fn reserve(&self, _: u32, _: View) -> Result<u64> {
        Err(NOT_SUPPORTED)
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
        let (luid, _) = self.device(device)?;
        let id = on(luid, move |e| e.add_fence(value))?;
        self.board(luid, device, Some(id), value).inspect_err(|_| later(luid, move |e| e.remove_fence(id)))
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
                for (number, value) in list {
                    let Kind::Fence { board, .. } = &state.get(self.owner, *number)?.kind else {
                        return Err(INVALID_PARAMETER);
                    };
                    match board.word().map_or(NEVER, |w| w.load(Ordering::Acquire)) {
                        NEVER if *value != NEVER => return Err(GONE),
                        now => reached += usize::from(now >= *value),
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
    // Needs the pages of an allocation wherever they are now, see #3105.
    fn lock(&self, _: u32, _: u32) -> Result<u64> {
        Err(NOT_SUPPORTED)
    }
    fn unlock(&self, _: u32, _: u32) -> Result<()> {
        Err(NOT_SUPPORTED)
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
