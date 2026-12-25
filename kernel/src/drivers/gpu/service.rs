//! Vulkan for cards without a renderer outside of anyOS, see docs/graphics-api.md.
//!
//! One system process, the graphics service, runs the card's Vulkan driver or
//! the one for the processor. Programs hand in jobs here and wait. The service
//! collects them, does the work and answers, for memory with a descriptor whose
//! pages the program then sees as well. Commands themselves never pass through:
//! program and service exchange them in that memory.
//!
//! The service may stop at any time. Jobs then fail, and memory that programs
//! have mapped stays valid, because the mappings hold it.
use crate::{
    arch::hal,
    drivers::module::device::Held,
    fs::vfs::shm::Anonymous,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{collections::VecDeque, sync::Arc, vec::Vec};

/// Numbers of instances of the service. Renderers of cards never get this far.
pub const MARK: u32 = 1 << 31;
pub const CAPS_BYTES: usize = 256;
const INSTANCES: usize = 4;
const RESOURCES: usize = 256;
const CLIENTS: usize = 64;
/// How long a program waits for one answer.
const PATIENCE_MS: u32 = 5000;

/// What the service has to do.
#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
pub enum Op {
    Open = 1,
    Close = 2,
    /// `bytes` of memory, for the Vulkan object `memory` or, if zero, for commands.
    Memory = 3,
    Control = 4,
}

/// As the service reads it.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Job {
    id: u32,
    op: Op,
    instance: u32,
    resource: u32,
    bytes: u64,
    memory: u64,
    count: u32,
    words: [u32; 35],
}
pub const JOB_BYTES: usize = core::mem::size_of::<Job>();

impl Job {
    pub fn bytes(&self) -> &[u8] {
        // SAFETY: only integers and no padding: 4 * 4 + 2 * 8 + 36 * 4.
        unsafe { core::slice::from_raw_parts((self as *const Self).cast(), JOB_BYTES) }
    }
}
const _: () = assert!(JOB_BYTES == 176);

/// Pages of the service that a program may map.
pub enum Memory {
    File(Arc<Anonymous>),
    Device(Held),
}

struct Answer {
    ok: bool,
    memory: Option<Memory>,
}
struct Waiting {
    id: u32,
    tid: u32,
    answer: Option<Answer>,
}
struct Client {
    owner: u64,
    instances: Vec<u32>,
    resources: usize,
}
struct Service {
    owner: u64,
    caps: [u8; CAPS_BYTES],
    queue: VecDeque<Job>,
    waiting: Vec<Waiting>,
    idle: Vec<u32>,
    clients: Vec<Client>,
}

static SERVICE: Spinlock<Option<Service>> = Spinlock::new(None);
static NEXT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);

fn number() -> u32 {
    NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed) & !MARK
}
fn space() -> Option<u64> {
    scheduler::current_thread_page_directory().map(|pd| pd.as_u64()).filter(|&pd| pd != 0)
}

impl Service {
    fn add(&mut self, job: Job) -> Vec<u32> {
        self.queue.push_back(job);
        core::mem::take(&mut self.idle)
    }
    fn client(&mut self, owner: u64) -> Option<&mut Client> {
        self.clients.iter_mut().find(|c| c.owner == owner)
    }
    fn owns(&mut self, owner: u64, instance: u32) -> bool {
        self.client(owner).is_some_and(|c| c.instances.contains(&instance))
    }
}
fn wake(threads: Vec<u32>) {
    for tid in threads {
        scheduler::wake_thread(tid);
    }
}

// ── For programs ────────────────────────────────────────────────────────

pub fn caps() -> Option<[u8; CAPS_BYTES]> {
    SERVICE.lock().as_ref().map(|s| s.caps)
}

/// Hand in a job, wait for the answer. The lock is never held while waiting.
fn ask(job: Job) -> Option<Answer> {
    let tid = scheduler::current_tid();
    let idle = {
        let mut guard = SERVICE.lock();
        let service = guard.as_mut()?;
        service.waiting.push(Waiting { id: job.id, tid, answer: None });
        service.add(job)
    };
    wake(idle);
    let end = hal::timer_current_ticks().wrapping_add(PATIENCE_MS * hal::timer_frequency_hz() as u32 / 1000);
    loop {
        {
            let mut guard = SERVICE.lock();
            // Gone means that the service has ended or that another one works now.
            let service = guard.as_mut()?;
            let i = service.waiting.iter().position(|w| w.id == job.id)?;
            let late = end.wrapping_sub(hal::timer_current_ticks()) as i32 <= 0 || scheduler::user_retirement_requested();
            if service.waiting[i].answer.is_some() || late {
                service.queue.retain(|j| j.id != job.id);
                return service.waiting.swap_remove(i).answer;
            }
            // Under the lock, so that an answer cannot come in between.
            scheduler::prepare_to_block_until(end);
        }
        scheduler::schedule();
    }
}

fn job(op: Op, instance: u32) -> Job {
    Job { id: number(), op, instance, resource: 0, bytes: 0, memory: 0, count: 0, words: [0; 35] }
}

pub fn open() -> Option<u32> {
    let owner = space()?;
    let instance = number() | MARK;
    {
        let mut guard = SERVICE.lock();
        let service = guard.as_mut().filter(|s| s.owner != owner)?;
        if service.client(owner).is_none() {
            if service.clients.len() >= CLIENTS {
                return None;
            }
            service.clients.push(Client { owner, instances: Vec::new(), resources: 0 });
        }
        let client = service.client(owner)?;
        if client.instances.len() >= INSTANCES {
            return None;
        }
        // Known before the service hears of it, so the end of the program closes it.
        client.instances.push(instance);
    }
    super::register_3d_owner(owner);
    if ask(job(Op::Open, instance)).is_some_and(|a| a.ok) {
        return Some(instance);
    }
    close(instance);
    None
}

/// Needs no answer.
pub fn close(instance: u32) -> bool {
    let Some(owner) = space() else { return false };
    let idle = {
        let mut guard = SERVICE.lock();
        let Some(service) = guard.as_mut().filter(|s| s.clients.iter().any(|c| c.owner == owner)) else { return false };
        if !service.owns(owner, instance) {
            return false;
        }
        if let Some(client) = service.client(owner) {
            client.instances.retain(|&i| i != instance);
        }
        service.add(job(Op::Close, instance))
    };
    wake(idle);
    true
}

/// The pages, which the caller maps, and the number of the resource.
pub fn memory(instance: u32, bytes: u64, object: u64) -> Option<(Memory, u32)> {
    let owner = space()?;
    {
        let mut guard = SERVICE.lock();
        let service = guard.as_mut()?;
        if !service.owns(owner, instance) {
            return None;
        }
        let client = service.client(owner)?;
        if client.resources >= RESOURCES {
            return None;
        }
        client.resources += 1;
    }
    let resource = number();
    let answer = ask(Job { resource, bytes, memory: object, ..job(Op::Memory, instance) })?;
    Some((answer.memory.filter(|_| answer.ok)?, resource))
}

pub fn control(instance: u32, words: &[u32]) -> bool {
    let Some(owner) = space() else { return false };
    // Create, destroy, notify and write a ring. The service checks the rest
    // and may only touch memory of the same instance.
    if words.len() > 35 || !matches!(words.first(), Some(188..=190 | 251)) {
        return false;
    }
    if !SERVICE.lock().as_mut().is_some_and(|s| s.owns(owner, instance)) {
        return false;
    }
    let mut job = Job { count: words.len() as u32, ..job(Op::Control, instance) };
    job.words[..words.len()].copy_from_slice(words);
    ask(job).is_some_and(|a| a.ok)
}

// ── For the service ─────────────────────────────────────────────────────

/// The calling process is the graphics service from now on.
pub fn register(caps: [u8; CAPS_BYTES]) -> bool {
    let Some(owner) = space() else { return false };
    {
        let mut guard = SERVICE.lock();
        if guard.is_some() {
            return false;
        }
        *guard = Some(Service {
            owner, caps, queue: VecDeque::new(), waiting: Vec::new(), idle: Vec::new(), clients: Vec::new(),
        });
    }
    super::register_3d_owner(owner);
    crate::serial_println!("[OK] Graphics service: Vulkan is ready");
    true
}

/// The next job, or none if a signal needs handling.
pub fn next() -> Option<Job> {
    let owner = space()?;
    let tid = scheduler::current_tid();
    loop {
        {
            let mut guard = SERVICE.lock();
            let service = guard.as_mut().filter(|s| s.owner == owner)?;
            service.idle.retain(|&t| t != tid);
            if let Some(job) = service.queue.pop_front() {
                return Some(job);
            }
            let end = hal::timer_current_ticks().wrapping_add(10 * hal::timer_frequency_hz() as u32);
            if scheduler::arm_signal_sleep(Some(end)) {
                return None;
            }
            service.idle.push(tid);
        }
        scheduler::schedule();
        scheduler::arm_signal_sleep(None);
    }
}

pub fn answer(id: u32, ok: bool, memory: Option<Memory>) -> bool {
    let Some(owner) = space() else { return false };
    // Memory nobody waits for any more is dropped after the lock: a driver
    // may have to sleep for that.
    let mut answer = Some(Answer { ok, memory });
    let tid = {
        let mut guard = SERVICE.lock();
        let Some(service) = guard.as_mut().filter(|s| s.owner == owner) else { return false };
        service.waiting.iter_mut().find(|w| w.id == id && w.answer.is_none()).map(|w| {
            w.answer = answer.take();
            w.tid
        })
    };
    tid.map(scheduler::wake_thread).is_some()
}

/// The last thread has left this address space.
pub(super) fn release(owner: u64) {
    let mut guard = SERVICE.lock();
    let Some(service) = guard.as_mut() else { return };
    if service.owner == owner {
        let ended = guard.take();
        drop(guard);
        crate::serial_println!("[WARN] Graphics service: ended, Vulkan is unavailable");
        if let Some(mut service) = ended {
            wake(service.waiting.iter().map(|w| w.tid).collect());
            service.waiting.clear();
        }
        return;
    }
    let Some(i) = service.clients.iter().position(|c| c.owner == owner) else { return };
    let mut idle = Vec::new();
    for instance in service.clients.swap_remove(i).instances {
        idle.append(&mut service.add(job(Op::Close, instance)));
    }
    drop(guard);
    wake(idle);
}
