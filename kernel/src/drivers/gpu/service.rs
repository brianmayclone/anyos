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
use super::service_fences::{self as fences, Board, Event, Watch};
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
/// Of one program. A virtual machine opens one for each program of its guest.
const INSTANCES: usize = 32;
/// Pieces of memory of one program. Vulkan promises at least as many.
const RESOURCES: usize = 4096;
/// Memory without a Vulkan object, all pieces of one program together. On a
/// small computer it is a quarter of the memory.
const PLAIN_BYTES: u64 = 2 << 30;
const CLIENTS: usize = 128;
/// Of all programs. `service_start::room` sets the limit before that.
const WORKERS: usize = 256;
/// Programs and instances of one user. The rest stays free for other users and
/// for the system, which has no limit of its own.
const USER_CLIENTS: usize = 64;
const USER_INSTANCES: usize = 192;
const SYSTEM: u16 = 0;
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
    /// Commands of any length up to `COMMANDS` that follow the job.
    Commands = 6,
    /// Report `memory` for timeline `resource` when all work before is done.
    Fence = 7,
}
/// The longest packet of commands in bytes.
pub const COMMANDS: usize = 64 << 10;
/// Jobs and bytes that may wait for one worker before the program has to.
const WAITING: usize = 64;
const WAITING_BYTES: usize = 1 << 20;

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

/// A job and what follows it.
pub struct Order {
    pub job: Job,
    pub data: Vec<u8>,
}
impl From<Job> for Order {
    fn from(job: Job) -> Self {
        Self { job, data: Vec::new() }
    }
}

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
    /// No Vulkan object describes it.
    plain: bool,
    /// Where the program sees it, zero until then.
    at: u64,
}
struct Client {
    owner: u64,
    user: u16,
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
    /// Memory to share that a Windows program has asked for, by its address
    /// there. A Linux program has descriptors for it.
    shared: Vec<(u64, Arc<Anonymous>)>,
}
impl Worker {
    fn process(&self) -> Process {
        (self.tid, self.owner)
    }
}
/// First thread and address space
type Process = (u32, u64);
struct Service {
    generation: u64,
    owner: u64,
    /// The Windows program that it is, by its first thread. None for the one of Linux.
    program: Option<u32>,
    caps: [u8; CAPS_BYTES],
    queue: VecDeque<Order>,
    waiting: Vec<Waiting>,
    workers: Vec<Worker>,
    clients: Vec<Client>,
    /// At most one per instance.
    watches: Vec<Watch>,
}

/// One for each card that programs use, and one for the processor
static SERVICES: Spinlock<Services> = Spinlock::new(Services(Vec::new()));

/// Instances, spaces and numbers of jobs exist once, so each of them leads to the
/// service that it belongs to.
struct Services(Vec<Service>);
impl Services {
    fn find(&mut self, wanted: impl Fn(&Service) -> bool) -> Option<&mut Service> {
        self.0.iter_mut().find(|s| wanted(s))
    }
    fn take(&mut self, wanted: impl Fn(&Service) -> bool) -> Option<Service> {
        self.0.iter().position(wanted).map(|i| self.0.swap_remove(i))
    }
    /// The one that works for this program: `None` is the processor.
    fn running(&mut self, program: Option<u32>) -> Option<&mut Service> {
        self.find(|s| s.program == program)
    }
    fn of_worker(&mut self, owner: u64) -> Option<&mut Service> {
        self.find(|s| s.workers.iter().any(|w| w.owner == owner))
    }
    /// That of an instance of this program
    fn of(&mut self, owner: u64, instance: u32) -> Option<&mut Service> {
        self.find(|s| s.clients.iter().any(|c| c.owner == owner && c.instances.contains(&instance)))
    }
    fn with_worker(&mut self, instance: u32) -> Option<&mut Service> {
        self.find(|s| s.works(instance))
    }
}
static NEXT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);

fn number() -> u32 {
    NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed) & !MARK
}
fn space() -> Option<u64> {
    scheduler::current_thread_page_directory().map(|pd| pd.as_u64()).filter(|&pd| pd != 0)
}

impl Service {
    /// Returns the thread to wake.
    fn add(&mut self, order: Order) -> Option<u32> {
        let job = order.job;
        self.queue.push_back(order);
        let instance = if job.op == Op::Open { 0 } else { job.instance };
        self.workers.iter_mut().filter(|w| w.instance == instance).find_map(|w| w.idle.take())
    }
    /// The same for a job whose answer the thread `tid` waits for.
    fn add_and_wait(&mut self, order: Order, tid: u32) -> Option<u32> {
        self.waiting.push(Waiting { id: order.job.id, tid, instance: order.job.instance, answer: None });
        self.add(order)
    }
    /// The next job for this worker.
    fn take(&mut self, owner: u64) -> Option<Order> {
        let worker = self.workers.iter_mut().find(|w| w.owner == owner)?;
        let wanted = |o: &Order| match worker.instance {
            0 => o.job.op == Op::Open,
            instance => o.job.instance == instance,
        };
        let order = self.queue.remove(self.queue.iter().position(wanted)?)?;
        worker.instance = order.job.instance;
        Some(order)
    }
    /// Whether an instance has its worker. It lasts as long as the instance.
    fn works(&self, instance: u32) -> bool {
        self.workers.iter().any(|w| w.instance == instance)
    }
    /// From now on the worker of this instance gets and answers nothing. The
    /// caller calls `finish` once it has let go of the lock.
    fn dismiss(&mut self, instance: u32) -> Dismissed {
        let worker = self.workers.iter().position(|w| w.instance == instance).map(|i| self.workers.swap_remove(i));
        Dismissed { worker, waiting: self.abandon(instance) }
    }
    /// Nobody will do the jobs of this instance any more. Returns the threads
    /// that wait for one, they find out when they wake.
    fn abandon(&mut self, instance: u32) -> Vec<u32> {
        self.queue.retain(|o| o.job.instance != instance);
        let mut waiting = Vec::new();
        self.waiting.retain(|w| {
            let lost = w.instance == instance && w.answer.is_none();
            if lost {
                waiting.push(w.tid);
            }
            !lost
        });
        waiting
    }
    /// Whether this user may open one more instance.
    fn has_place(&self, owner: u64, user: u16) -> bool {
        let new = !self.clients.iter().any(|c| c.owner == owner);
        if new && self.clients.len() >= CLIENTS {
            return false;
        }
        let of_user = || self.clients.iter().filter(|c| c.user == user);
        user == SYSTEM
            || (!new || of_user().count() < USER_CLIENTS)
                && of_user().map(|c| c.instances.len()).sum::<usize>() < USER_INSTANCES
    }
    fn client(&mut self, owner: u64) -> Option<&mut Client> {
        self.clients.iter_mut().find(|c| c.owner == owner)
    }
    /// A program without an instance and without memory makes room for others.
    fn leave_if_empty(&mut self, owner: u64) {
        self.clients.retain(|c| c.owner != owner || !c.instances.is_empty() || !c.resources.is_empty());
    }
    fn owns(&mut self, owner: u64, instance: u32) -> bool {
        self.client(owner).is_some_and(|c| c.instances.contains(&instance))
    }
    fn watch(&mut self, instance: u32) -> Option<&mut Watch> {
        self.watches.iter_mut().find(|w| w.instance() == instance)
    }
    /// The program has closed this instance. The caller drops the watch after
    /// the lock.
    fn unwatch(&mut self, instance: u32) -> Option<Watch> {
        let i = self.watches.iter().position(|w| w.instance() == instance)?;
        Some(self.watches.swap_remove(i))
    }
    /// Whether so much waits for the worker that the program should wait too.
    fn full(&self, instance: u32) -> bool {
        let (mut jobs, mut bytes) = (0, 0);
        for order in self.queue.iter().filter(|o| o.job.instance == instance) {
            jobs += 1;
            bytes += order.data.len();
        }
        jobs >= WAITING || bytes >= WAITING_BYTES
    }
}
#[must_use]
struct Dismissed {
    worker: Option<Worker>,
    waiting: Vec<u32>,
}
impl Dismissed {
    fn finish(self) {
        wake(self.waiting);
        // Its memory goes with it, outside the lock.
        end(self.worker.iter().map(Worker::process));
    }
}
fn wake(threads: impl IntoIterator<Item = u32>) {
    for tid in threads {
        scheduler::wake_thread(tid);
    }
}

fn end(workers: impl IntoIterator<Item = Process>) {
    for (tid, space) in workers {
        if !scheduler::kill_linux_process(tid) {
            #[cfg(target_arch = "x86_64")]
            scheduler::terminate_windows_process(tid, space, 1);
        }
    }
}

// ── For programs ────────────────────────────────────────────────────────

pub fn caps(program: Option<u32>) -> Option<[u8; CAPS_BYTES]> {
    SERVICES.lock().running(program).map(|s| s.caps)
}

/// The service in which this program has an instance or memory
pub fn used_by(owner: u64) -> Option<Option<u32>> {
    SERVICES.lock().find(|s| s.clients.iter().any(|c| c.owner == owner)).map(|s| s.program)
}

/// Boot-local serial of the registered service for a card. A worker replacement
/// does not change it. Never disclose the owner's address space.
pub fn card_generation(program: Option<u32>) -> u64 {
    program.and_then(|_| SERVICES.lock().running(program).map(|s| s.generation)).unwrap_or(0)
}

/// Hand in a job, wait for the answer.
fn ask(owner: u64, order: impl Into<Order>) -> Option<Answer> {
    let order = order.into();
    let job = order.job;
    let tid = scheduler::current_tid();
    let idle = {
        let mut guard = SERVICES.lock();
        // A new instance has no worker yet, but its program is known.
        let service = if job.op == Op::Open { guard.of(owner, job.instance)? } else { guard.with_worker(job.instance)? };
        service.add_and_wait(order, tid)
    };
    wake(idle);
    wait(job.id)
}

/// Wait for the answer to a job. The lock is never held while waiting.
fn wait(id: u32) -> Option<Answer> {
    let end = hal::timer_current_ticks().wrapping_add(PATIENCE_MS * hal::timer_frequency_hz() as u32 / 1000);
    loop {
        {
            let mut guard = SERVICES.lock();
            // Gone means that nobody will answer: the instance is closed, its
            // worker or the service has ended.
            let service = guard.find(|s| s.waiting.iter().any(|w| w.id == id))?;
            let i = service.waiting.iter().position(|w| w.id == id)?;
            let late = end.wrapping_sub(hal::timer_current_ticks()) as i32 <= 0 || scheduler::user_retirement_requested();
            if service.waiting[i].answer.is_some() || late {
                service.queue.retain(|o| o.job.id != id);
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

/// `program`: the service to use, see `Service::program`.
pub fn open(program: Option<u32>) -> Option<u32> {
    let owner = space()?;
    let user = scheduler::current_thread_uid();
    let instance = number() | MARK;
    {
        let mut guard = SERVICES.lock();
        // Services and their workers draw for others, also for those of another card.
        if guard.of_worker(owner).is_some() || guard.find(|s| s.owner == owner).is_some() {
            return None;
        }
        let service = guard.running(program)?;
        if !service.has_place(owner, user) {
            return None;
        }
        if service.client(owner).is_none() {
            service.clients.push(Client { owner, user, instances: Vec::new(), resources: Vec::new() });
        }
        let client = service.client(owner)?;
        if client.instances.len() >= INSTANCES {
            return None;
        }
        // Known before the service hears of it, so the end of the program closes it.
        client.instances.push(instance);
    }
    super::register_3d_owner(owner);
    if ask(owner, job(Op::Open, instance)).is_some_and(|a| a.ok) {
        return Some(instance);
    }
    close(instance);
    None
}

/// Needs no answer.
pub fn close(instance: u32) -> bool {
    let Some(owner) = space() else { return false };
    let (dismissed, _watch) = {
        let mut guard = SERVICES.lock();
        let Some(service) = guard.of(owner, instance) else { return false };
        if let Some(client) = service.client(owner) {
            client.instances.retain(|&i| i != instance);
        }
        service.leave_if_empty(owner);
        (service.dismiss(instance), service.unwatch(instance))
    };
    dismissed.finish();
    true
}

/// The pages, which the caller maps, and the number of the resource. The
/// program may ask for a number that it does not use yet.
pub fn memory(instance: u32, bytes: u64, object: u64, wanted: Option<NonZeroU32>) -> Option<(Memory, u32)> {
    let owner = space()?;
    if wanted.is_some_and(|n| n.get() & MARK != 0) {
        return None;
    }
    let limit = PLAIN_BYTES.min(crate::memory::physical::total_frames() as u64 * 4096 / 4);
    let resource = {
        let mut guard = SERVICES.lock();
        let service = guard.of(owner, instance)?;
        let client = service.client(owner)?;
        let plain = client.resources.iter().filter(|r| r.plain).map(|r| r.bytes);
        if client.resources.len() >= RESOURCES || object == 0 && !fits(plain, bytes, limit) {
            return None;
        }
        let used = |id| client.resources.iter().any(|r| r.id == id);
        let resource = match wanted {
            Some(n) if used(n.get()) => return None,
            Some(n) => n.get(),
            None => core::iter::repeat_with(number).find(|&id| id != 0 && !used(id))?,
        };
        client.resources.push(Resource { id: resource, instance, bytes, plain: object == 0, at: 0 });
        resource
    };
    let answer = ask(owner, Job { resource, bytes, memory: object, ..job(Op::Memory, instance) });
    let pages = answer.filter(|a| a.ok).and_then(|a| a.memory);
    if pages.is_none() {
        free(instance, resource, 0);
    }
    Some((pages?, resource))
}

/// Whether `bytes` more stay within the limit.
fn fits(mut used: impl Iterator<Item = u64>, bytes: u64, limit: u64) -> bool {
    used.try_fold(bytes, u64::checked_add).is_some_and(|all| all <= limit)
}

/// The program sees this memory at `at` now.
pub fn placed(instance: u32, resource: u32, at: u64) {
    let Some(owner) = space() else { return };
    let mut guard = SERVICES.lock();
    let mut all = guard.0.iter_mut().filter_map(|s| s.client(owner)).flat_map(|c| c.resources.iter_mut());
    if let Some(r) = all.find(|r| r.id == resource && r.instance == instance) {
        r.at = at;
    }
}

/// The worker lets go of this memory, which the program sees at `at`. Returns
/// its size, for the caller to take it out of the program's address space. A
/// wrong address is refused, or the memory would stay without being counted. So
/// memory that the program moves with `mremap` counts until its end.
/// Memory outlasts its instance, so that may be closed already.
pub fn free(instance: u32, resource: u32, at: u64) -> Option<u64> {
    let owner = space()?;
    let (bytes, idle) = {
        let mut guard = SERVICES.lock();
        let wanted = |r: &Resource| r.id == resource && r.instance == instance && r.at == at;
        let service = guard.find(|s| s.clients.iter().any(|c| c.owner == owner && c.resources.iter().any(wanted)))?;
        let resources = &mut service.client(owner)?.resources;
        let i = resources.iter().position(wanted)?;
        let bytes = resources.swap_remove(i).bytes;
        service.leave_if_empty(owner);
        let job = Job { resource, ..job(Op::Free, instance) };
        (bytes, if service.works(instance) { service.add(job.into()) } else { None })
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
    if SERVICES.lock().of(owner, instance).is_none() {
        return false;
    }
    let mut job = Job { count: words.len() as u32, ..job(Op::Control, instance) };
    job.words[..words.len()].copy_from_slice(words);
    if let Some(answer) = ask(owner, job) {
        return answer.ok;
    }
    give_up(instance);
    false
}

/// Control takes a worker no time. One that does not answer hangs, and the
/// program should not wait for it again with each of its next calls.
fn give_up(instance: u32) {
    let (dismissed, event) = {
        let mut guard = SERVICES.lock();
        // Its worker may be gone already, while somebody still watches.
        let Some(service) = guard.find(|s| s.works(instance) || s.watches.iter().any(|w| w.instance() == instance)) else { return };
        (service.dismiss(instance), service.watch(instance).and_then(Watch::lose))
    };
    dismissed.finish();
    event.map(Event::send);
}

/// Hand in a job without waiting for it. If it fails, the worker ends, and
/// with it the instance. Only a program that is far ahead of its worker waits.
fn post(allowed: impl FnOnce(&mut Service) -> bool, mut order: Order) -> bool {
    let Job { id, instance, .. } = order.job;
    let tid = scheduler::current_tid();
    let (idle, full) = {
        let mut guard = SERVICES.lock();
        let Some(all) = guard.with_worker(instance) else { return false };
        if !allowed(all) {
            return false;
        }
        // It gets its place now in any case. A fence that has its number may
        // not be overtaken by the next one.
        let full = all.full(instance);
        if full {
            order.job.count = 1;
            (all.add_and_wait(order, tid), full)
        } else {
            (all.add(order), full)
        }
    };
    wake(idle);
    if full && !wait(id).is_some_and(|a| a.ok) {
        give_up(instance);
        return false;
    }
    true
}

/// Commands as a guest has written them. The worker checks them. They are done
/// in the order of the calls, together with fences.
pub fn commands(instance: u32, data: Vec<u8>) -> bool {
    let Some(owner) = space() else { return false };
    if data.is_empty() || data.len() > COMMANDS || data.len() % 4 != 0 {
        return false;
    }
    let job = Job { bytes: data.len() as u64, ..job(Op::Commands, instance) };
    post(|s| s.owns(owner, instance), Order { job, data })
}

/// Report progress of this instance on `board` and in this event channel.
pub fn watch(instance: u32, channel: u32, board: Board) -> bool {
    let Some(owner) = space() else { return false };
    let mut watch = Some(Watch::new(instance, channel, board));
    let event = {
        let mut guard = SERVICES.lock();
        let Some(service) = guard.of(owner, instance) else { return false };
        if service.watch(instance).is_some() {
            return false;
        }
        let alive = service.works(instance);
        service.watches.extend(watch.take());
        if alive { None } else { service.watch(instance).and_then(Watch::lose) }
    };
    event.map(Event::send);
    true
}

/// Ask for a report once this timeline has done everything handed in so far.
pub fn fence(instance: u32, timeline: u32, number: u64) -> bool {
    let Some(owner) = space() else { return false };
    let job = Job { resource: timeline, memory: number, ..job(Op::Fence, instance) };
    let asked = |s: &mut Service| s.owns(owner, instance) && s.watch(instance).is_some_and(|w| w.ask(timeline, number));
    post(asked, job.into())
}

// ── For the service ─────────────────────────────────────────────────────

/// The calling process is the graphics service from now on. `program`: its first
/// thread if it is a Windows program.
pub fn register(caps: [u8; CAPS_BYTES], program: Option<u32>) -> bool {
    let Some(owner) = space() else { return false };
    {
        let mut guard = SERVICES.lock();
        // The watchdog may have cancelled this start during the user copy.
        if guard.running(program).is_some() || program.is_some_and(|tid| !super::service_start::is_ours(tid)) {
            return false;
        }
        static NEXT_GENERATION: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
        guard.0.push(Service {
            generation: NEXT_GENERATION.fetch_add(1, core::sync::atomic::Ordering::Relaxed),
            owner, program, caps, queue: VecDeque::new(), waiting: Vec::new(), workers: Vec::new(), clients: Vec::new(),
            watches: Vec::new(),
        });
    }
    super::register_3d_owner(owner);
    crate::serial_println!("[OK] Graphics service: Vulkan is ready");
    true
}

/// Only the watched service can become ready or extend its deadline.
pub fn in_use(program: Option<u32>) -> Option<bool> {
    SERVICES.lock().running(program).map(|s| !s.clients.is_empty())
}

/// Retire an idle service or cancel a Windows driver still loading. Once
/// registration wins the race, only the ordinary idle limit applies.
pub fn retire(tid: u32, mut windows: Option<u64>, starting: bool) -> bool {
    let unused = {
        let mut guard = SERVICES.lock();
        let program = windows.map(|_| tid);
        if guard.running(program).is_some_and(|s| starting || !s.clients.is_empty()) {
            return false;
        }
        super::service_start::stop_registration(tid);
        guard.take(|s| s.program == program)
    };
    if let Some(service) = unused {
        end(service.workers.iter().map(Worker::process));
        if service.program.is_some() {
            windows = Some(service.owner);
        }
    }
    #[cfg(target_arch = "x86_64")]
    if let Some(space) = windows {
        if scheduler::terminate_windows_process(tid, space, u32::from(starting)) {
            return true;
        }
    }
    scheduler::kill_linux_process(tid)
}

/// The calling process is one more worker from now on. `creator`: the Windows
/// program that has started it. It has to be a service that runs now, and a
/// worker of the one kind never joins a service of the other.
pub fn join(creator: Option<u32>) -> bool {
    let Some(owner) = space() else { return false };
    let mut guard = SERVICES.lock();
    if guard.of_worker(owner).is_some() {
        return false;
    }
    let Some(service) = guard.running(creator).filter(|s| s.owner != owner) else { return false };
    let spare = service.workers.iter().filter(|w| w.instance == 0).count();
    if spare >= SPARE || service.workers.len() >= WORKERS {
        return false;
    }
    service.workers.push(Worker { owner, tid: scheduler::current_tid(), instance: 0, idle: None, shared: Vec::new() });
    drop(guard);
    super::register_3d_owner(owner);
    true
}

pub fn is_worker() -> bool {
    worker().is_some()
}

/// The address space of this program if it is a worker.
pub fn worker() -> Option<u64> {
    let owner = space()?;
    SERVICES.lock().of_worker(owner).map(|_| owner)
}

/// Remember memory that this worker has mapped at `at` and may hand out.
pub fn share(at: u64, file: Arc<Anonymous>) -> bool {
    /// More than the memory of all resources of one program
    const MOST: usize = 2 * RESOURCES;
    let Some(owner) = space() else { return false };
    let mut guard = SERVICES.lock();
    let Some(worker) = guard.of_worker(owner).and_then(|s| s.workers.iter_mut().find(|w| w.owner == owner)) else { return false };
    if worker.shared.len() >= MOST {
        return false;
    }
    worker.shared.push((at, file));
    true
}

/// The memory at this address. `forget`: the worker does not need it any more.
pub fn shared(at: u64, forget: bool) -> Option<Arc<Anonymous>> {
    let owner = space()?;
    let mut guard = SERVICES.lock();
    let worker = guard.of_worker(owner)?.workers.iter_mut().find(|w| w.owner == owner)?;
    let i = worker.shared.iter().position(|s| s.0 == at)?;
    Some(if forget { worker.shared.swap_remove(i).1 } else { worker.shared[i].1.clone() })
}

/// The next job for this worker, or none if a signal needs handling or the
/// service has ended.
pub fn next() -> Option<Order> {
    let owner = space()?;
    let tid = scheduler::current_tid();
    loop {
        {
            let mut guard = SERVICES.lock();
            let service = guard.of_worker(owner)?;
            if let Some(order) = service.take(owner) {
                return Some(order);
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
        let mut guard = SERVICES.lock();
        let Some(service) = guard.of_worker(owner) else { return false };
        let Some(worker) = service.workers.iter().find(|w| w.owner == owner) else { return false };
        let instance = worker.instance;
        service.waiting.iter_mut().find(|w| w.id == id && w.instance == instance && w.answer.is_none()).map(|w| {
            w.answer = answer.take();
            w.tid
        })
    };
    tid.map(scheduler::wake_thread).is_some()
}

/// A worker reports how far a timeline of its instance has come.
pub fn reached(timeline: u32, number: u64) -> bool {
    let Some(owner) = space() else { return false };
    let event = {
        let mut guard = SERVICES.lock();
        let Some(service) = guard.of_worker(owner) else { return false };
        let Some(worker) = service.workers.iter().find(|w| w.owner == owner) else { return false };
        let instance = worker.instance;
        service.watch(instance).and_then(|w| w.reach(timeline, number))
    };
    event.map(Event::send).is_some()
}

/// The last thread has left this address space.
pub(super) fn release(owner: u64) {
    super::service_start::forget(owner);
    let mut guard = SERVICES.lock();
    if let Some(mut service) = guard.take(|s| s.owner == owner) {
        drop(guard);
        crate::serial_println!("[WARN] Graphics service: ended, its programs lose Vulkan");
        fences::send(service.watches.iter_mut().filter_map(Watch::lose).collect());
        wake(service.waiting.iter().map(|w| w.tid));
        end(service.workers.iter().map(Worker::process));
        return;
    }
    if let Some(service) = guard.of_worker(owner) {
        let Some(i) = service.workers.iter().position(|w| w.owner == owner) else { return };
        let worker = service.workers.swap_remove(i);
        let instance = worker.instance;
        // Without an instance nobody waits for this one.
        let waiting = if instance == 0 { Vec::new() } else { service.abandon(instance) };
        let event = service.watch(instance).and_then(Watch::lose);
        drop(guard);
        drop(worker);
        wake(waiting);
        event.map(Event::send);
        return;
    }
    let (mut dismissed, mut watches) = (Vec::new(), Vec::new());
    // A program with memory in one service may have gone on in another.
    for service in &mut guard.0 {
        let Some(i) = service.clients.iter().position(|c| c.owner == owner) else { continue };
        for instance in service.clients.swap_remove(i).instances {
            dismissed.push(service.dismiss(instance));
            watches.extend(service.unwatch(instance));
        }
    }
    drop(guard);
    dismissed.into_iter().for_each(Dismissed::finish);
}

#[cfg(feature = "kunit")]
pub(crate) fn test_plain_limit(ctx: &mut crate::kunit::TestContext) {
    let used = || [3 << 20, 1 << 20].into_iter();
    ctx.expect_true(fits(used(), 4 << 20, 8 << 20), "exactly up to the limit");
    ctx.expect_true(!fits(used(), (4 << 20) + 1, 8 << 20), "one byte more");
    ctx.expect_true(!fits(core::iter::empty(), 9 << 20, 8 << 20), "a single piece");
    ctx.expect_true(!fits(used(), u64::MAX, u64::MAX), "a sum beyond 64 bits");
    ctx.expect_true(!fits([u64::MAX, 2].into_iter(), 1, u64::MAX), "a sum beyond 64 bits of earlier pieces");
}
