//! Vulkan for cards without a renderer outside of anyOS, see docs/graphics-api.md.
//!
//! A system process, the graphics service, keeps workers ready. Each worker is
//! a process that runs the card's Vulkan driver, or the one for the processor,
//! for one instance of one program. The kernel ends it with that instance,
//! without asking, so nothing a program does there outlasts it. Programs hand in jobs here
//! and wait. The worker collects them, does the work and answers, for memory
//! with a descriptor whose pages the program then sees as well. Commands
//! themselves never pass through: program and worker exchange them in that
//! memory.
//!
//! A worker only gets jobs of its own instance, and nobody else can answer
//! them. So a program that takes over its worker reaches no other program.
//!
//! Worker and service may stop at any time. Jobs then fail, and memory that
//! programs have mapped stays valid, because the mappings hold it.
use core::num::NonZeroU32;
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
/// Pieces of memory of one program. Vulkan promises at least as many.
const RESOURCES: usize = 4096;
const CLIENTS: usize = 64;
/// Workers without an instance.
const SPARE: usize = 4;
/// How long a program waits for one answer.
const PATIENCE_MS: u32 = 5000;

/// What the service has to do.
#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
pub enum Op {
    Open = 1,
    /// `bytes` of memory, for the Vulkan object `memory` or, if zero, for commands.
    Memory = 3,
    Control = 4,
    /// The program has given back `resource`. Nobody waits for an answer.
    Free = 5,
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
    instance: u32,
    answer: Option<Answer>,
}
struct Resource {
    id: u32,
    instance: u32,
    bytes: u64,
}
struct Client {
    owner: u64,
    instances: Vec<u32>,
    resources: Vec<Resource>,
}
struct Worker {
    owner: u64,
    /// Its first thread.
    tid: u32,
    /// Zero until it takes the first job of an instance, then fixed.
    instance: u32,
    /// The thread that waits for a job.
    idle: Option<u32>,
}
struct Service {
    owner: u64,
    caps: [u8; CAPS_BYTES],
    queue: VecDeque<Job>,
    waiting: Vec<Waiting>,
    workers: Vec<Worker>,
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
    /// Returns the thread to wake.
    fn add(&mut self, job: Job) -> Option<u32> {
        self.queue.push_back(job);
        let instance = if job.op == Op::Open { 0 } else { job.instance };
        self.workers.iter_mut().filter(|w| w.instance == instance).find_map(|w| w.idle.take())
    }
    /// The next job for this worker.
    fn take(&mut self, owner: u64) -> Option<Job> {
        let worker = self.workers.iter_mut().find(|w| w.owner == owner)?;
        let wanted = |j: &Job| match worker.instance {
            0 => j.op == Op::Open,
            instance => j.instance == instance,
        };
        let job = self.queue.remove(self.queue.iter().position(wanted)?)?;
        worker.instance = job.instance;
        Some(job)
    }
    /// Whether an instance has its worker. It lasts as long as the instance.
    fn works(&self, instance: u32) -> bool {
        self.workers.iter().any(|w| w.instance == instance)
    }
    /// From now on the worker of this instance gets and answers nothing. The
    /// caller ends the process returned once it has let go of the lock.
    fn dismiss(&mut self, instance: u32) -> Option<u32> {
        self.queue.retain(|j| j.instance != instance);
        let i = self.workers.iter().position(|w| w.instance == instance)?;
        Some(self.workers.swap_remove(i).tid)
    }
    fn client(&mut self, owner: u64) -> Option<&mut Client> {
        self.clients.iter_mut().find(|c| c.owner == owner)
    }
    fn owns(&mut self, owner: u64, instance: u32) -> bool {
        self.client(owner).is_some_and(|c| c.instances.contains(&instance))
    }
}
fn wake(threads: impl IntoIterator<Item = u32>) {
    for tid in threads {
        scheduler::wake_thread(tid);
    }
}

fn end(workers: impl IntoIterator<Item = u32>) {
    for tid in workers {
        scheduler::kill_linux_process(tid);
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
        if job.op != Op::Open && !service.works(job.instance) {
            return None;
        }
        service.waiting.push(Waiting { id: job.id, tid, instance: job.instance, answer: None });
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
            service.clients.push(Client { owner, instances: Vec::new(), resources: Vec::new() });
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
    let worker = {
        let mut guard = SERVICE.lock();
        let Some(service) = guard.as_mut().filter(|s| s.clients.iter().any(|c| c.owner == owner)) else { return false };
        if !service.owns(owner, instance) {
            return false;
        }
        if let Some(client) = service.client(owner) {
            client.instances.retain(|&i| i != instance);
        }
        service.dismiss(instance)
    };
    end(worker);
    true
}

/// The pages, which the caller maps, and the number of the resource. The
/// program may ask for a number that it does not use yet.
pub fn memory(instance: u32, bytes: u64, object: u64, wanted: Option<NonZeroU32>) -> Option<(Memory, u32)> {
    let owner = space()?;
    if wanted.is_some_and(|n| n.get() & MARK != 0) {
        return None;
    }
    let resource = {
        let mut guard = SERVICE.lock();
        let service = guard.as_mut()?;
        if !service.owns(owner, instance) {
            return None;
        }
        let client = service.client(owner)?;
        if client.resources.len() >= RESOURCES {
            return None;
        }
        let used = |id| client.resources.iter().any(|r| r.id == id);
        let resource = match wanted {
            Some(n) if used(n.get()) => return None,
            Some(n) => n.get(),
            None => core::iter::repeat_with(number).find(|&id| id != 0 && !used(id))?,
        };
        client.resources.push(Resource { id: resource, instance, bytes });
        resource
    };
    let answer = ask(Job { resource, bytes, memory: object, ..job(Op::Memory, instance) });
    let pages = answer.filter(|a| a.ok).and_then(|a| a.memory);
    if pages.is_none() {
        free(instance, resource);
    }
    Some((pages?, resource))
}

/// The worker lets go of this memory. Returns its size, for the caller to take
/// it out of the program's address space.
pub fn free(instance: u32, resource: u32) -> Option<u64> {
    let owner = space()?;
    let (bytes, idle) = {
        let mut guard = SERVICE.lock();
        let service = guard.as_mut()?;
        if !service.owns(owner, instance) {
            return None;
        }
        let resources = &mut service.client(owner)?.resources;
        let i = resources.iter().position(|r| r.id == resource && r.instance == instance)?;
        let bytes = resources.swap_remove(i).bytes;
        let job = Job { resource, ..job(Op::Free, instance) };
        (bytes, if service.works(instance) { service.add(job) } else { None })
    };
    wake(idle);
    Some(bytes)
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
    if let Some(answer) = ask(job) {
        return answer.ok;
    }
    // Control takes a worker no time. One that does not answer hangs, and the
    // program should not wait for it again with each of its next calls.
    let worker = SERVICE.lock().as_mut().and_then(|s| s.dismiss(instance));
    end(worker);
    false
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
            owner, caps, queue: VecDeque::new(), waiting: Vec::new(), workers: Vec::new(), clients: Vec::new(),
        });
    }
    super::register_3d_owner(owner);
    crate::serial_println!("[OK] Graphics service: Vulkan is ready");
    true
}

pub fn in_use() -> bool {
    SERVICE.lock().as_ref().is_some_and(|s| !s.clients.is_empty())
}

/// Give up the service if no program uses it. The caller ends its process.
pub fn retire() -> bool {
    let unused = {
        let mut guard = SERVICE.lock();
        if guard.as_ref().is_some_and(|s| !s.clients.is_empty()) {
            return false;
        }
        guard.take()
    };
    if let Some(service) = unused {
        end(service.workers.iter().map(|w| w.tid));
    }
    true
}

/// The calling process is one more worker from now on.
pub fn join() -> bool {
    let Some(owner) = space() else { return false };
    let mut guard = SERVICE.lock();
    let Some(service) = guard.as_mut().filter(|s| s.owner != owner) else { return false };
    let spare = service.workers.iter().filter(|w| w.instance == 0).count();
    if spare >= SPARE || service.workers.len() >= CLIENTS * INSTANCES || service.workers.iter().any(|w| w.owner == owner) {
        return false;
    }
    service.workers.push(Worker { owner, tid: scheduler::current_tid(), instance: 0, idle: None });
    drop(guard);
    super::register_3d_owner(owner);
    true
}

pub fn is_worker() -> bool {
    let Some(owner) = space() else { return false };
    SERVICE.lock().as_ref().is_some_and(|s| s.workers.iter().any(|w| w.owner == owner))
}

/// The next job for this worker, or none if a signal needs handling or the
/// service has ended.
pub fn next() -> Option<Job> {
    let owner = space()?;
    let tid = scheduler::current_tid();
    loop {
        {
            let mut guard = SERVICE.lock();
            let service = guard.as_mut()?;
            if let Some(job) = service.take(owner) {
                return Some(job);
            }
            let worker = service.workers.iter_mut().find(|w| w.owner == owner)?;
            let end = hal::timer_current_ticks().wrapping_add(10 * hal::timer_frequency_hz() as u32);
            if scheduler::arm_signal_sleep(Some(end)) {
                worker.idle = None;
                return None;
            }
            worker.idle = Some(tid);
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
        let Some(service) = guard.as_mut() else { return false };
        let Some(worker) = service.workers.iter().find(|w| w.owner == owner) else { return false };
        let instance = worker.instance;
        service.waiting.iter_mut().find(|w| w.id == id && w.instance == instance && w.answer.is_none()).map(|w| {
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
        if let Some(service) = ended {
            wake(service.waiting.iter().map(|w| w.tid));
            end(service.workers.iter().map(|w| w.tid));
        }
        return;
    }
    if let Some(i) = service.workers.iter().position(|w| w.owner == owner) {
        let instance = service.workers.swap_remove(i).instance;
        service.queue.retain(|j| instance == 0 || j.instance != instance);
        // Whoever waits for this worker finds out that nobody will answer.
        let mut tids = Vec::new();
        service.waiting.retain(|w| {
            let lost = instance != 0 && w.instance == instance && w.answer.is_none();
            if lost {
                tids.push(w.tid);
            }
            !lost
        });
        drop(guard);
        wake(tids);
        return;
    }
    let Some(i) = service.clients.iter().position(|c| c.owner == owner) else { return };
    let instances = service.clients.swap_remove(i).instances;
    let workers: Vec<u32> = instances.iter().filter_map(|&i| service.dismiss(i)).collect();
    drop(guard);
    end(workers);
}
