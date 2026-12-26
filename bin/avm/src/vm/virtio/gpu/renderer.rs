//! Carries out the 3D work of the guest, one order after the other, on a thread
//! of its own: opening an instance can take a second, and a driver may hang.
//! `Host` is the graphics interface of anyOS, see docs/graphics-api.md.
use super::{ERROR, OUT_OF_MEMORY, WINDOW_BYTES, WRONG_CONTEXT, WRONG_PARAMETER, WRONG_RESOURCE};
use alloc::{collections::BTreeMap, vec::Vec};
use core::ops::Range;

const PAGE: u64 = 4096;
/// Memory without a Vulkan object, and with one
const PLAIN_LIMIT: u64 = 64 << 20;
const OBJECT_LIMIT: u64 = 256 << 20;
/// What one machine can take together.
const MEMORY_LIMIT: u64 = 2 << 30;
const CONTEXTS: usize = 32;
const TIMELINES: usize = 64;
/// Places for memory in the machine that nothing else uses.
pub(in crate::vm) const SLOTS: Range<u32> = 32..512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::vm) enum Order {
    Open { context: u32 },
    Close { context: u32 },
    /// Empty commands are allowed, for their fence.
    Commands { context: u32, data: Vec<u8> },
    Create { context: u32, number: u32, bytes: u64, object: u64 },
    Free { number: u32 },
    Show { number: u32, offset: u64 },
    Hide { number: u32 },
    /// The guest placed the window here, or switched it off.
    Window(Option<u64>),
    /// The driver of the guest starts over.
    Reset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::vm) struct Job {
    /// Comes back with the result. Zero if nobody waits for it.
    pub ticket: u64,
    pub order: Order,
    /// The result waits until this timeline of the context has caught up.
    pub fence: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::vm) struct Done {
    pub ticket: u64,
    /// The address of new memory, otherwise zero.
    pub result: Result<u64, u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::vm) struct Instance {
    pub number: u32,
    /// Page with the progress of its timelines
    pub progress: u64,
}

pub(in crate::vm) trait Host {
    fn open(&mut self) -> Option<Instance>;
    fn close(&mut self, instance: Instance);
    /// False: the instance is lost.
    fn commands(&mut self, instance: Instance, data: &[u8]) -> bool;
    fn fence(&mut self, instance: Instance, timeline: u8, number: u64) -> bool;
    /// The last number that the timeline has reached, `None` once it is lost.
    fn reached(&self, instance: Instance, timeline: u8) -> Option<u64>;
    fn create(&mut self, instance: Instance, bytes: u64, number: u32, object: u64) -> Option<u64>;
    fn free(&mut self, instance: Instance, number: u32, address: u64);
    /// Put memory into the machine.
    fn show(&mut self, slot: u32, at: u64, address: u64, bytes: u64) -> bool;
    /// False: the guest may still use it.
    fn hide(&mut self, slot: u32) -> bool;
}

struct Context {
    instance: Instance,
    asked: [u64; TIMELINES],
    /// The number that the guest gave it. `None` once the guest closed it: the
    /// instance stays as long as its memory, which may still be on the screen.
    name: Option<u32>,
}

struct Memory {
    /// Number of the instance
    owner: u32,
    address: u64,
    bytes: u64,
    /// Place in the window
    offset: Option<u64>,
    /// Place in the machine, if the window is switched on
    slot: Option<u32>,
}

struct Waiting {
    /// Number of the instance
    owner: u32,
    timeline: u8,
    number: u64,
    ticket: u64,
}

pub(in crate::vm) struct Renderer<H: Host> {
    pub host: H,
    /// By the number of the instance
    contexts: BTreeMap<u32, Context>,
    memory: BTreeMap<u32, Memory>,
    window: Option<u64>,
    free_slots: Vec<u32>,
    waiting: Vec<Waiting>,
}

impl<H: Host> Renderer<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            contexts: BTreeMap::new(),
            memory: BTreeMap::new(),
            window: None,
            free_slots: SLOTS.rev().collect(),
            waiting: Vec::new(),
        }
    }

    /// Results that wait for a fence come from `progress`.
    pub fn carry_out(&mut self, job: Job) -> Option<Done> {
        let context = match &job.order {
            Order::Commands { context, .. } => *context,
            _ => 0,
        };
        let result = self.execute(job.order);
        if let (Ok(_), Some(timeline)) = (result, job.fence) {
            match self.ask(context, timeline) {
                Ok((owner, number)) => {
                    self.waiting.push(Waiting { owner, timeline, number, ticket: job.ticket });
                    return None;
                }
                Err(error) => return Some(Done { ticket: job.ticket, result: Err(error) }),
            }
        }
        (job.ticket != 0).then_some(Done { ticket: job.ticket, result })
    }

    fn context(&mut self, name: u32) -> Result<&mut Context, u32> {
        self.contexts.values_mut().find(|c| c.name == Some(name)).ok_or(WRONG_CONTEXT)
    }

    /// The instance, and the number that its timeline has to reach.
    fn ask(&mut self, context: u32, timeline: u8) -> Result<(u32, u64), u32> {
        let context = self.context(context)?;
        let last = context.asked.get_mut(timeline as usize).ok_or(WRONG_PARAMETER)?;
        *last += 1;
        let (instance, number) = (context.instance, *last);
        if self.host.fence(instance, timeline, number) { Ok((instance.number, number)) } else { Err(ERROR) }
    }

    /// Fences that are done. Those of a lost context count as well, or the
    /// guest would wait for them forever.
    pub fn progress(&mut self) -> Vec<Done> {
        let (host, contexts) = (&self.host, &self.contexts);
        let mut done = Vec::new();
        self.waiting.retain(|wait| {
            let reached = contexts.get(&wait.owner).and_then(|c| host.reached(c.instance, wait.timeline));
            let result = match reached {
                Some(number) if number < wait.number => return true,
                Some(_) => Ok(0),
                None => Err(ERROR),
            };
            done.push(Done { ticket: wait.ticket, result });
            false
        });
        done
    }

    pub fn waits(&self) -> bool {
        !self.waiting.is_empty()
    }

    fn execute(&mut self, order: Order) -> Result<u64, u32> {
        match order {
            Order::Open { context } => {
                if context == 0 || self.context(context).is_ok() {
                    return Err(WRONG_CONTEXT);
                }
                if self.contexts.len() >= CONTEXTS {
                    return Err(OUT_OF_MEMORY);
                }
                let instance = self.host.open().ok_or(OUT_OF_MEMORY)?;
                self.contexts.insert(instance.number, Context { instance, asked: [0; TIMELINES], name: Some(context) });
                Ok(0)
            }
            Order::Close { context } => {
                let context = self.context(context)?;
                context.name = None;
                let owner = context.instance.number;
                self.tidy(owner);
                Ok(0)
            }
            Order::Commands { context, data } => {
                let instance = self.context(context)?.instance;
                if data.is_empty() || self.host.commands(instance, &data) { Ok(0) } else { Err(ERROR) }
            }
            Order::Create { context, number, bytes, object } => self.create(context, number, bytes, object),
            Order::Free { number } => self.release(number),
            Order::Show { number, offset } => self.show(number, offset),
            Order::Hide { number } => {
                let memory = self.memory.get(&number).ok_or(WRONG_RESOURCE)?;
                if memory.offset.is_none() {
                    return Err(WRONG_PARAMETER);
                }
                self.hide(number)
            }
            Order::Window(at) => self.place(at),
            Order::Reset => {
                self.waiting.clear();
                let memory: Vec<u32> = self.memory.keys().copied().collect();
                let result = memory.into_iter().fold(Ok(0), |result, number| self.release(number).and(result));
                let owners: Vec<u32> = self.contexts.keys().copied().collect();
                for owner in owners {
                    if let Some(context) = self.contexts.get_mut(&owner) {
                        context.name = None;
                    }
                    self.tidy(owner);
                }
                result
            }
        }
    }

    fn create(&mut self, context: u32, number: u32, bytes: u64, object: u64) -> Result<u64, u32> {
        let instance = self.context(context)?.instance;
        if number == 0 || number >= 1 << 31 || self.memory.contains_key(&number) {
            return Err(WRONG_RESOURCE);
        }
        let limit = if object == 0 { PLAIN_LIMIT } else { OBJECT_LIMIT };
        if !(1..=limit).contains(&bytes) {
            return Err(WRONG_PARAMETER);
        }
        let bytes = bytes.next_multiple_of(PAGE);
        if self.memory.values().map(|m| m.bytes).sum::<u64>() + bytes > MEMORY_LIMIT {
            return Err(OUT_OF_MEMORY);
        }
        let address = self.host.create(instance, bytes, number, object).ok_or(OUT_OF_MEMORY)?;
        self.memory.insert(number, Memory { owner: instance.number, address, bytes, offset: None, slot: None });
        Ok(address)
    }

    /// Memory that the guest may still reach stays, and so does its number.
    fn release(&mut self, number: u32) -> Result<u64, u32> {
        self.hide(number)?;
        let memory = self.memory.remove(&number).ok_or(WRONG_RESOURCE)?;
        if let Some(context) = self.contexts.get(&memory.owner) {
            self.host.free(context.instance, number, memory.address);
        }
        self.tidy(memory.owner);
        Ok(0)
    }

    /// Ends an instance that nobody needs any more. Its fences end with the
    /// next `progress`.
    fn tidy(&mut self, owner: u32) {
        let needed = self.contexts.get(&owner).is_none_or(|c| c.name.is_some())
            || self.memory.values().any(|m| m.owner == owner);
        if !needed {
            if let Some(context) = self.contexts.remove(&owner) {
                self.host.close(context.instance);
            }
        }
    }

    fn show(&mut self, number: u32, offset: u64) -> Result<u64, u32> {
        let memory = self.memory.get(&number).ok_or(WRONG_RESOURCE)?;
        let end = offset.checked_add(memory.bytes).filter(|end| *end <= WINDOW_BYTES).ok_or(WRONG_PARAMETER)?;
        let overlaps = self.memory.values().any(|m| m.offset.is_some_and(|at| at < end && offset < at + m.bytes));
        if memory.offset.is_some() || offset % PAGE != 0 || overlaps {
            return Err(WRONG_PARAMETER);
        }
        self.attach(number, offset)?;
        Ok(0)
    }

    /// Without a window the memory only remembers its place.
    fn attach(&mut self, number: u32, offset: u64) -> Result<(), u32> {
        let memory = self.memory.get_mut(&number).ok_or(WRONG_RESOURCE)?;
        if let Some(window) = self.window {
            let slot = self.free_slots.pop().ok_or(OUT_OF_MEMORY)?;
            let at = window.checked_add(offset);
            if !at.is_some_and(|at| self.host.show(slot, at, memory.address, memory.bytes)) {
                self.free_slots.push(slot);
                return Err(OUT_OF_MEMORY);
            }
            memory.slot = Some(slot);
        }
        memory.offset = Some(offset);
        Ok(())
    }

    fn hide(&mut self, number: u32) -> Result<u64, u32> {
        self.detach(number)?;
        self.memory.get_mut(&number).ok_or(WRONG_RESOURCE)?.offset = None;
        Ok(0)
    }

    fn detach(&mut self, number: u32) -> Result<(), u32> {
        let memory = self.memory.get_mut(&number).ok_or(WRONG_RESOURCE)?;
        if let Some(slot) = memory.slot {
            if !self.host.hide(slot) {
                return Err(ERROR);
            }
            memory.slot = None;
            self.free_slots.push(slot);
        }
        Ok(())
    }

    fn place(&mut self, at: Option<u64>) -> Result<u64, u32> {
        if at == self.window {
            return Ok(0);
        }
        let shown: Vec<(u32, u64)> = self.memory.iter().filter_map(|(n, m)| Some((*n, m.offset?))).collect();
        for (number, _) in &shown {
            self.detach(*number)?;
        }
        self.window = at;
        shown.into_iter().fold(Ok(0), |result, (number, offset)| self.attach(number, offset).and(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Remembers what it has, and refuses what would be wrong for anyOS.
    #[derive(Default)]
    struct Fake {
        opened: u32,
        open: Vec<Instance>,
        memory: BTreeMap<u32, (u32, u64)>,
        slots: BTreeMap<u32, (u64, u64, u64)>,
        fences: Vec<(u32, u8, u64)>,
        reached: u64,
        lost: bool,
        stuck: bool,
        full: bool,
    }

    impl Host for Fake {
        fn open(&mut self) -> Option<Instance> {
            if self.full {
                return None;
            }
            self.opened += 1;
            self.open.push(Instance { number: self.opened, progress: 0 });
            self.open.last().copied()
        }
        fn close(&mut self, instance: Instance) {
            assert!(self.memory.values().all(|(owner, _)| *owner != instance.number));
            let before = self.open.len();
            self.open.retain(|i| *i != instance);
            assert_eq!(self.open.len() + 1, before);
        }
        fn commands(&mut self, instance: Instance, data: &[u8]) -> bool {
            assert!(self.open.contains(&instance) && data.len() % 4 == 0);
            !self.lost
        }
        fn fence(&mut self, instance: Instance, timeline: u8, number: u64) -> bool {
            let last = self.fences.iter().rfind(|f| (f.0, f.1) == (instance.number, timeline)).map_or(0, |f| f.2);
            assert!(number > last);
            self.fences.push((instance.number, timeline, number));
            !self.lost
        }
        fn reached(&self, _: Instance, _: u8) -> Option<u64> {
            (!self.lost).then_some(self.reached)
        }
        fn create(&mut self, instance: Instance, bytes: u64, number: u32, _: u64) -> Option<u64> {
            assert_eq!(bytes % PAGE, 0);
            let address = 0x10_0000 * number as u64;
            assert_eq!(self.memory.insert(number, (instance.number, address)), None);
            Some(address)
        }
        fn free(&mut self, instance: Instance, number: u32, address: u64) {
            assert!(self.slots.values().all(|s| s.1 != address), "the guest still sees it");
            assert_eq!(self.memory.remove(&number), Some((instance.number, address)));
        }
        fn show(&mut self, slot: u32, at: u64, address: u64, bytes: u64) -> bool {
            assert_eq!(self.slots.insert(slot, (at, address, bytes)), None);
            true
        }
        fn hide(&mut self, slot: u32) -> bool {
            !self.stuck && self.slots.remove(&slot).is_some()
        }
    }

    fn renderer() -> Renderer<Fake> {
        let mut r = Renderer::new(Fake::default());
        assert_eq!(run(&mut r, Order::Window(Some(1 << 40))), Ok(0));
        assert_eq!(run(&mut r, Order::Open { context: 1 }), Ok(0));
        r
    }

    fn run(r: &mut Renderer<Fake>, order: Order) -> Result<u64, u32> {
        let done = r.carry_out(Job { ticket: 5, order, fence: None }).unwrap();
        assert_eq!(done.ticket, 5);
        done.result
    }

    fn create(context: u32, number: u32, bytes: u64, object: u64) -> Order {
        Order::Create { context, number, bytes, object }
    }

    fn submit(r: &mut Renderer<Fake>, ticket: u64, fence: Option<u8>) -> Option<Done> {
        r.carry_out(Job { ticket, order: Order::Commands { context: 1, data: vec![0; 8] }, fence })
    }

    #[test]
    fn memory_is_seen_until_it_is_hidden_or_freed() {
        let mut r = renderer();
        assert_eq!(run(&mut r, create(1, 7, 5000, 0)), Ok(0x70_0000));
        assert_eq!(run(&mut r, create(1, 8, 4096, 99)), Ok(0x80_0000));
        assert_eq!(run(&mut r, Order::Show { number: 7, offset: 0x1000 }), Ok(0));
        assert_eq!(run(&mut r, Order::Show { number: 8, offset: 0x3000 }), Ok(0));
        let seen = |r: &Renderer<Fake>| r.host.slots.values().copied().collect::<Vec<_>>();
        assert_eq!(seen(&r), [((1 << 40) + 0x1000, 0x70_0000, 0x2000), ((1 << 40) + 0x3000, 0x80_0000, 0x1000)]);
        // The guest moves the window, switches it off and on again.
        run(&mut r, Order::Window(None)).unwrap();
        assert_eq!(seen(&r), []);
        run(&mut r, Order::Window(Some(1 << 41))).unwrap();
        assert_eq!(seen(&r).len(), 2);
        assert!(seen(&r).iter().all(|s| s.0 >= 1 << 41));
        assert_eq!(run(&mut r, Order::Hide { number: 7 }), Ok(0));
        assert_eq!(run(&mut r, Order::Hide { number: 7 }), Err(WRONG_PARAMETER));
        // A window of a program that has ended is still on the screen.
        assert_eq!(run(&mut r, Order::Close { context: 1 }), Ok(0));
        assert_eq!(run(&mut r, create(1, 9, 4096, 0)), Err(WRONG_CONTEXT));
        assert_eq!((seen(&r).len(), r.host.memory.len(), r.host.open.len()), (1, 2, 1));
        assert_eq!(run(&mut r, Order::Open { context: 1 }), Ok(0));
        assert_eq!(run(&mut r, Order::Free { number: 8 }), Ok(0));
        assert_eq!(run(&mut r, Order::Free { number: 7 }), Ok(0));
        assert_eq!((seen(&r), r.host.open.len()), (vec![], 1));
        assert_eq!(r.free_slots.len(), SLOTS.len());
        assert_eq!(run(&mut r, Order::Close { context: 1 }), Ok(0));
        assert!(r.host.memory.is_empty() && r.host.open.is_empty() && r.memory.is_empty());
    }

    #[test]
    fn fences_answer_in_their_time() {
        let mut r = renderer();
        assert_eq!(submit(&mut r, 1, None), Some(Done { ticket: 1, result: Ok(0) }));
        assert_eq!(submit(&mut r, 2, Some(0)), None);
        assert_eq!(submit(&mut r, 3, Some(0)), None);
        assert_eq!(submit(&mut r, 4, Some(64)), Some(Done { ticket: 4, result: Err(WRONG_PARAMETER) }));
        assert!(r.progress().is_empty() && r.waits());
        r.host.reached = 1;
        assert_eq!(r.progress(), [Done { ticket: 2, result: Ok(0) }]);
        r.host.lost = true;
        assert_eq!(r.progress(), [Done { ticket: 3, result: Err(ERROR) }]);
        assert!(!r.waits());
        assert_eq!(submit(&mut r, 5, Some(0)), Some(Done { ticket: 5, result: Err(ERROR) }));
        // A closed context leaves nobody waiting.
        r.host.lost = false;
        submit(&mut r, 6, Some(1));
        run(&mut r, Order::Close { context: 1 }).unwrap();
        assert_eq!(r.progress(), [Done { ticket: 6, result: Err(ERROR) }]);
    }

    #[test]
    fn wrong_orders_change_nothing() {
        let mut r = renderer();
        run(&mut r, create(1, 7, 8192, 0)).unwrap();
        run(&mut r, Order::Show { number: 7, offset: 0x1000 }).unwrap();
        run(&mut r, create(1, 8, 4096, 0)).unwrap();
        for (order, error) in [
            (Order::Open { context: 0 }, WRONG_CONTEXT),
            (Order::Open { context: 1 }, WRONG_CONTEXT),
            (Order::Close { context: 2 }, WRONG_CONTEXT),
            (Order::Commands { context: 2, data: vec![] }, WRONG_CONTEXT),
            (create(2, 9, 4096, 0), WRONG_CONTEXT),
            (create(1, 7, 4096, 0), WRONG_RESOURCE),
            (create(1, 0, 4096, 0), WRONG_RESOURCE),
            (create(1, 1 << 31, 4096, 0), WRONG_RESOURCE),
            (create(1, 9, 0, 0), WRONG_PARAMETER),
            (create(1, 9, PLAIN_LIMIT + 1, 0), WRONG_PARAMETER),
            (create(1, 9, u64::MAX, 1), WRONG_PARAMETER),
            (Order::Free { number: 9 }, WRONG_RESOURCE),
            (Order::Hide { number: 8 }, WRONG_PARAMETER),
            (Order::Show { number: 9, offset: 0 }, WRONG_RESOURCE),
            (Order::Show { number: 7, offset: 0x8000 }, WRONG_PARAMETER),
            (Order::Show { number: 8, offset: 0x2000 }, WRONG_PARAMETER),
            (Order::Show { number: 8, offset: 0x800 }, WRONG_PARAMETER),
            (Order::Show { number: 8, offset: WINDOW_BYTES }, WRONG_PARAMETER),
            (Order::Show { number: 8, offset: u64::MAX - 4095 }, WRONG_PARAMETER),
        ] {
            assert_eq!(run(&mut r, order.clone()), Err(error), "{order:?}");
        }
        assert_eq!((r.host.slots.len(), r.host.memory.len(), r.host.open.len()), (1, 2, 1));
        r.host.full = true;
        assert_eq!(run(&mut r, Order::Open { context: 3 }), Err(OUT_OF_MEMORY));
    }

    #[test]
    fn a_guest_cannot_take_everything() {
        let mut r = renderer();
        let whole = (MEMORY_LIMIT / OBJECT_LIMIT) as u32;
        for number in 1..=whole {
            run(&mut r, create(1, number, OBJECT_LIMIT, 1)).unwrap();
        }
        assert_eq!(run(&mut r, create(1, 900, 1, 0)), Err(OUT_OF_MEMORY));
        run(&mut r, Order::Reset).unwrap();
        assert!(r.host.open.is_empty() && r.host.memory.is_empty());
        for context in 1..=CONTEXTS as u32 {
            run(&mut r, Order::Open { context }).unwrap();
        }
        assert_eq!(run(&mut r, Order::Open { context: 99 }), Err(OUT_OF_MEMORY));
        // More pieces than there are places
        for number in 0..SLOTS.len() as u32 {
            run(&mut r, create(1, number + 1, 1, 0)).unwrap();
            run(&mut r, Order::Show { number: number + 1, offset: number as u64 * PAGE }).unwrap();
        }
        run(&mut r, create(1, 5000, 1, 0)).unwrap();
        assert_eq!(run(&mut r, Order::Show { number: 5000, offset: 1 << 30 }), Err(OUT_OF_MEMORY));
        run(&mut r, Order::Hide { number: 3 }).unwrap();
        assert_eq!(run(&mut r, Order::Show { number: 5000, offset: 1 << 30 }), Ok(0));
    }

    /// The machine could not stop its processors in time.
    #[test]
    fn memory_stays_while_the_guest_may_reach_it() {
        let mut r = renderer();
        run(&mut r, create(1, 7, 4096, 0)).unwrap();
        run(&mut r, Order::Show { number: 7, offset: 0 }).unwrap();
        r.host.stuck = true;
        for order in [Order::Hide { number: 7 }, Order::Free { number: 7 }, Order::Reset, Order::Window(None)] {
            assert_eq!(run(&mut r, order), Err(ERROR));
            assert_eq!((r.host.slots.len(), r.host.memory.len(), r.host.open.len()), (1, 1, 1));
        }
        r.host.stuck = false;
        assert_eq!(run(&mut r, Order::Reset), Ok(0));
        assert_eq!((r.host.slots.len(), r.host.memory.len(), r.host.open.len()), (0, 0, 0));
    }
}
