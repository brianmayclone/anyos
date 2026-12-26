//! 3D for the guest over the graphics interface of anyOS, see
//! docs/graphics-api.md. One thread per machine does the work that
//! `virtio/gpu/renderer.rs` describes. The processors only exchange orders and
//! results with it and never wait.
use super::{
    crew,
    virtio::gpu::renderer::{Done, Host, Instance, Job, Order, Renderer},
    VmError, VmInstance,
};
use alloc::{format, vec::Vec};
use anyos_std::{ipc, process};
use core::{
    cell::UnsafeCell,
    ptr::read_volatile,
    sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*},
};
use libavm::{AvmUserspaceMemoryRegion, AvmVm};
use libgpu_abi::vulkan;
use libsyscall::gpu_vulkan;

const ABILITIES: usize = 256;
const STACK: usize = 256 * 1024;
/// A full channel drops events, so the thread also looks by itself.
const LOOK_MS: u32 = 10;
const REST_MS: u32 = 1000;

struct Mailbox {
    busy: AtomicBool,
    content: UnsafeCell<(Vec<Job>, Vec<Done>)>,
}
// Only the owner of `busy` reaches the content.
unsafe impl Sync for Mailbox {}

impl Mailbox {
    fn open<R>(&self, f: impl FnOnce(&mut Vec<Job>, &mut Vec<Done>) -> R) -> R {
        while self.busy.compare_exchange_weak(false, true, Acquire, Relaxed).is_err() {
            process::yield_cpu();
        }
        // SAFETY: this thread owns the mailbox, and `f` keeps no reference.
        let (jobs, done) = unsafe { &mut *self.content.get() };
        let result = f(jobs, done);
        self.busy.store(false, Release);
        result
    }
}

static BOX: Mailbox = Mailbox { busy: AtomicBool::new(false), content: UnsafeCell::new((Vec::new(), Vec::new())) };
static RUNS: AtomicBool = AtomicBool::new(false);
/// Results wait for the machine.
static NEWS: AtomicBool = AtomicBool::new(false);
/// Wakes the thread, also when the graphics reports progress.
static CHANNEL: AtomicU32 = AtomicU32::new(0);
static MACHINE: AtomicU64 = AtomicU64::new(0);

/// What the renderer can do. Starts the graphics service if there is no card,
/// which can take a second. `None` without Vulkan, or if the processor cannot
/// take memory away from a guest again.
pub fn abilities() -> Option<Vec<u8>> {
    if !libavm::Avm::new().check_extension(libavm::AVM_EXT_REMOVE_MEMORY).unwrap_or(false) {
        return None;
    }
    let mut data = alloc::vec![0; ABILITIES];
    let bytes = gpu_vulkan(vulkan::CAPS, 0, data.as_mut_ptr() as u64, ABILITIES as u64, 0);
    (bytes == ABILITIES as u64).then_some(data)
}

/// The thread, for as long as the machine exists.
pub struct Worker(process::Thread);

impl Worker {
    /// `None` for a machine without 3D.
    pub fn start(machine: &VmInstance) -> Result<Option<Self>, VmError> {
        if !machine.gpu.as_ref().is_some_and(|gpu| gpu.accelerated()) {
            return Ok(None);
        }
        let failed = VmError::BackendUnavailable("cannot start the thread for 3D");
        if RUNS.swap(true, AcqRel) {
            return Err(failed);
        }
        let channel = ipc::evt_chan_create(&format!("avm-graphics-{}", process::getpid()));
        if channel == 0 || channel == u32::MAX {
            RUNS.store(false, Release);
            return Err(failed);
        }
        CHANNEL.store(channel, Release);
        MACHINE.store(machine.vm_handle, Release);
        match process::Thread::spawn_with_stack(serve, STACK, "avm-graphics") {
            Ok(thread) => Ok(Some(Self(thread))),
            Err(_) => {
                RUNS.store(false, Release);
                close_channel();
                Err(failed)
            }
        }
    }

    /// Takes the memory away from the machine, so call it before its end.
    pub fn stop(self) {
        RUNS.store(false, Release);
        wake();
        self.0.join();
        close_channel();
        NEWS.store(false, Release);
        BOX.open(|jobs, done| {
            jobs.clear();
            done.clear();
        });
    }
}

fn close_channel() {
    ipc::evt_chan_destroy(CHANNEL.swap(0, AcqRel));
}

fn wake() {
    ipc::evt_chan_emit(CHANNEL.load(Acquire), &[1, 0, 0, 0, 0]);
}

pub(super) fn send(orders: Vec<Job>) {
    if !orders.is_empty() {
        BOX.open(|jobs, _| jobs.extend(orders));
        wake();
    }
}

pub(super) fn results() -> Vec<Done> {
    if !NEWS.load(Acquire) {
        return Vec::new();
    }
    BOX.open(|_, done| {
        NEWS.store(false, Release);
        core::mem::take(done)
    })
}

fn serve() {
    let channel = CHANNEL.load(Acquire);
    let events = ipc::evt_chan_subscribe(channel, 0);
    let mut renderer = Renderer::new(Anyos { machine: AvmVm::from_raw_handle(MACHINE.load(Acquire)), channel });
    while RUNS.load(Acquire) {
        for job in BOX.open(|jobs, _| core::mem::take(jobs)) {
            let done = renderer.carry_out(job);
            tell(done);
        }
        tell(renderer.progress());
        // An event that came meanwhile ends the wait at once.
        let time = if renderer.waits() { LOOK_MS } else { REST_MS };
        ipc::evt_chan_wait(channel, events, time);
        while ipc::evt_chan_poll(channel, events, &mut [0; 5]) {}
    }
    renderer.carry_out(Job { ticket: 0, order: Order::Reset, fence: None });
    ipc::evt_chan_unsubscribe(channel, events);
}

fn tell(results: impl IntoIterator<Item = Done>) {
    let results: Vec<Done> = results.into_iter().collect();
    if results.is_empty() {
        return;
    }
    BOX.open(|_, done| {
        done.extend(results);
        NEWS.store(true, Release);
    });
    crew::ring(|| NEWS.load(Acquire));
}

struct Anyos {
    machine: AvmVm,
    channel: u32,
}

impl Host for Anyos {
    fn open(&mut self) -> Option<Instance> {
        let number = gpu_vulkan(vulkan::OPEN, 0, 0, 0, 0) as u32;
        if number == 0 {
            return None;
        }
        let progress = gpu_vulkan(vulkan::WATCH, number, self.channel as u64, 0, 0);
        if progress == 0 {
            gpu_vulkan(vulkan::CLOSE, number, 0, 0, 0);
            return None;
        }
        Some(Instance { number, progress })
    }

    fn close(&mut self, instance: Instance) {
        gpu_vulkan(vulkan::CLOSE, instance.number, 0, 0, 0);
        gpu_vulkan(vulkan::FREE, instance.number, instance.progress, 0, 0);
    }

    fn commands(&mut self, instance: Instance, data: &[u8]) -> bool {
        gpu_vulkan(vulkan::COMMANDS, instance.number, data.as_ptr() as u64, data.len() as u64, 0) == 1
    }

    fn fence(&mut self, instance: Instance, timeline: u8, number: u64) -> bool {
        gpu_vulkan(vulkan::FENCE, instance.number, timeline as u64, number, 0) == 1
    }

    fn reached(&self, instance: Instance, timeline: u8) -> Option<u64> {
        let page = instance.progress as *const u64;
        // SAFETY: the page has these words and stays until `close`.
        unsafe {
            let lost = read_volatile(page.add(vulkan::LOST)) != 0;
            (!lost && (timeline as usize) < vulkan::TIMELINES).then(|| read_volatile(page.add(timeline as usize)))
        }
    }

    fn create(&mut self, instance: Instance, bytes: u64, number: u32, object: u64) -> Option<u64> {
        let address = gpu_vulkan(vulkan::NUMBERED, instance.number, bytes, number as u64, object);
        (address != 0).then_some(address)
    }

    fn free(&mut self, instance: Instance, number: u32, address: u64) {
        gpu_vulkan(vulkan::FREE, instance.number, address, number as u64, 0);
    }

    fn show(&mut self, slot: u32, at: u64, address: u64, bytes: u64) -> bool {
        let region =
            AvmUserspaceMemoryRegion { slot, flags: 0, guest_phys_addr: at, memory_size: bytes, userspace_addr: address };
        self.machine.set_user_memory_region(&region).is_ok()
    }

    fn hide(&mut self, slot: u32) -> bool {
        self.machine.remove_user_memory_region(slot).is_ok()
    }
}
