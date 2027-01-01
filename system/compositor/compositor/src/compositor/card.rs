//! One Vulkan context per process. Only its worker enters the driver, including
//! startup, texture updates, glass, readback and potentially blocking teardown.
#[path = "card/renderer.rs"]
mod renderer;
pub(super) use renderer::Renderer;
use renderer::{Context, Job};

use super::Compositor;
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use anyos_std::{ipc, process::Thread, sys::uptime_ms};
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use libgpu::{CompositionTarget, Device2d};

#[cfg(not(test))]
pub(super) const VERTEX: &[u32] = include!(concat!(env!("OUT_DIR"), "/surface.vert.rs"));
#[cfg(not(test))]
const SURFACE: &[u32] = include!(concat!(env!("OUT_DIR"), "/surface.frag.rs"));
#[cfg(test)]
const VERTEX: &[u32] = &[];
#[cfg(test)]
const SURFACE: &[u32] = &[];

// Shared by all regions and lenses of one frame. A timeout retires the
// entire connection. No later frame can take ownership of its late reply.
const FRAME_MS: u32 = 150;
static BUSY: AtomicBool = AtomicBool::new(false);
static START: AtomicPtr<Link> = AtomicPtr::new(core::ptr::null_mut());

struct Slot<T: Send>(AtomicPtr<T>);

impl<T: Send> Slot<T> {
    fn new() -> Self {
        Self(AtomicPtr::new(core::ptr::null_mut()))
    }
    fn put(&self, value: T) {
        // Exactly one request at a time, with a single producer on each side.
        self.0
            .store(Box::into_raw(Box::new(value)), Ordering::Release);
    }
    fn take(&self) -> Option<T> {
        let ptr = self.0.swap(core::ptr::null_mut(), Ordering::Acquire);
        // SAFETY: put transfers the Box. The swap gives exactly one reader
        // its pointer and removes it before that reader frees the allocation.
        (!ptr.is_null()).then(|| *unsafe { Box::from_raw(ptr) })
    }
}

impl<T: Send> Drop for Slot<T> {
    fn drop(&mut self) {
        self.take();
    }
}

struct Link {
    target: CompositionTarget,
    ready: AtomicBool,
    glass_ready: AtomicBool,
    stopped: AtomicBool,
    /// The worker has left the driver for good.
    over: AtomicBool,
    /// The desktop waits for the end of the thread now.
    released: AtomicBool,
    request: Slot<Job>,
    reply: Slot<Vec<u32>>,
    channel: u32,
    worker: u32,
    desktop: u32,
}

impl Link {
    fn new(target: CompositionTarget) -> Self {
        let channel = ipc::evt_chan_create("compositor.vulkan");
        Self {
            target,
            channel,
            worker: ipc::evt_chan_subscribe(channel, 0),
            desktop: ipc::evt_chan_subscribe(channel, 0),
            ready: AtomicBool::new(false),
            glass_ready: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            over: AtomicBool::new(false),
            released: AtomicBool::new(false),
            request: Slot::new(),
            reply: Slot::new(),
        }
    }

    fn wake(&self, sub: u32) {
        ipc::evt_chan_emit_to(self.channel, sub, &[1, 0, 0, 0, 0]);
    }

    fn wait(&self, sub: u32, ms: u32) {
        // Events are only hints. Only an owned packet is a valid reply.
        if !ipc::evt_chan_poll(self.channel, sub, &mut [0; 5]) {
            ipc::evt_chan_wait(self.channel, sub, ms);
        }
    }

    fn stop(&self) {
        if !self.stopped.swap(true, Ordering::AcqRel) {
            self.wake(self.desktop);
            self.wake(self.worker);
        }
    }

    fn run(&self) {
        let Some(device) = Device2d::open_vulkan_2d(self.target, VERTEX, SURFACE) else {
            return;
        };
        let mut context = Context::new(device);
        // Keep drawing on the CPU while the driver compiles and tests glass.
        // Publish the optional result together with the device.
        if matches!(self.target, CompositionTarget::Card(_)) {
            self.glass_ready
                .store(context.probe_glass(), Ordering::Relaxed);
        }
        self.ready.store(true, Ordering::Release);
        while !self.stopped.load(Ordering::Acquire) {
            let Some(job) = self.request.take() else {
                self.wait(self.worker, 1000);
                continue;
            };
            let Some(pixels) = context.execute(job) else {
                // Wake the desktop before destroying the graphics context.
                self.stop();
                break;
            };
            self.reply.put(pixels);
            self.wake(self.desktop);
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        ipc::evt_chan_unsubscribe(self.channel, self.worker);
        ipc::evt_chan_unsubscribe(self.channel, self.desktop);
    }
}

fn probe() {
    let ptr = START.swap(core::ptr::null_mut(), Ordering::Acquire);
    // SAFETY: spawn puts a single Arc into START and does not replace it
    // until this thread has exited. The worker takes that reference once.
    let link = unsafe { Arc::from_raw(ptr) };
    link.run();
    BUSY.store(false, Ordering::Release);
    // The system forgets an ended thread after five seconds, and then nobody can tell that
    // its stack is free. A desktop at rest asks much later, so stay until it does.
    link.over.store(true, Ordering::Release);
    while !link.released.load(Ordering::Acquire) {
        link.wait(link.worker, 1000);
    }
}

pub(super) struct Client {
    link: Arc<Link>,
    remaining: u32,
}

impl Client {
    fn begin(&mut self) {
        self.remaining = FRAME_MS;
    }

    fn call(&mut self, job: Job) -> Option<Vec<u32>> {
        let start = uptime_ms();
        let link = &self.link;
        if link.stopped.load(Ordering::Acquire) {
            return None;
        }
        if self.remaining > 0 {
            link.request.put(job);
            link.wake(link.worker);
            while !link.stopped.load(Ordering::Acquire) {
                let elapsed = uptime_ms().wrapping_sub(start);
                if elapsed >= self.remaining {
                    break;
                }
                if let Some(pixels) = link.reply.take() {
                    // Count only time spent in the driver round trips.
                    // Preemption between the clock check and take also counts.
                    self.remaining = self
                        .remaining
                        .saturating_sub(uptime_ms().wrapping_sub(start));
                    if self.remaining == 0 {
                        break;
                    }
                    return Some(pixels);
                }
                link.wait(link.desktop, self.remaining - elapsed);
            }
        }
        link.stop();
        None
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.link.stop();
    }
}

struct Worker {
    thread: Option<Thread>,
    link: Arc<Link>,
}

impl Worker {
    fn spawn(target: CompositionTarget) -> Option<Self> {
        // The plugin owns process-global context state. A new desktop
        // cannot open it while a previous worker still has a live device.
        if BUSY.swap(true, Ordering::AcqRel) {
            return None;
        }
        let link = Arc::new(Link::new(target));
        let ptr = Arc::into_raw(link.clone()).cast_mut();
        START.store(ptr, Ordering::Release);
        match Thread::spawn_with_stack(probe, 1024 * 1024, "compose-card") {
            Ok(thread) => Some(Self {
                thread: Some(thread),
                link,
            }),
            Err(_) => {
                START.store(core::ptr::null_mut(), Ordering::Release);
                // SAFETY: no thread was created to take this reference.
                drop(unsafe { Arc::from_raw(ptr) });
                BUSY.store(false, Ordering::Release);
                None
            }
        }
    }

    /// Whether it is out of the driver. Then its thread and stack are gone as well.
    fn ended(&mut self) -> bool {
        if self.link.over.load(Ordering::Acquire) {
            self.link.released.store(true, Ordering::Release);
            self.link.wake(self.link.worker);
            // Thread::drop waits, here only for its last few instructions.
            self.thread = None;
        }
        self.thread.is_none()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.link.stop();
        // Only process shutdown can discard a live worker here. Leave its
        // stack mapped until the process exits.
        if !self.ended() {
            core::mem::forget(self.thread.take());
        }
    }
}

#[derive(Default)]
pub(super) struct Discovery {
    worker: Option<Worker>,
    last: Option<u32>,
    target: Option<CompositionTarget>,
    failures: u8,
    attempted: Option<u32>,
    // A transient inventory gap must not re-enable a stalled device.
    failed_draws: Vec<CompositionTarget>,
}

impl Discovery {
    pub(super) fn active(&self) -> Option<CompositionTarget> {
        self.target
    }
    pub(super) fn draw_failed(&mut self) {
        if let Some(target) = self.target {
            if !self.failed_draws.contains(&target) {
                self.failed_draws.push(target);
            }
        }
    }

    fn poll(&mut self, current: Option<&Renderer>) -> Option<Option<Renderer>> {
        if current.is_some_and(|d| !d.uses_vulkan()) {
            return None;
        }
        if let Some(worker) = &mut self.worker {
            let ended = worker.ended();
            let link = &worker.link;
            let stopped = link.stopped.load(Ordering::Acquire);
            if current.is_some() && (stopped || ended) {
                self.draw_failed();
                return Some(None);
            }
            if ended {
                self.worker = None;
                self.failures = self.failures.saturating_add(1);
            } else if current.is_none() {
                if !stopped && link.ready.load(Ordering::Acquire) {
                    if self.failed_draws.contains(&link.target)
                        || Some(link.target) != CompositionTarget::current()
                    {
                        link.stop();
                    } else {
                        self.failures = 0;
                        anyos_std::println!("compositor: Vulkan 2D pixel test passed");
                        let client = Client {
                            link: link.clone(),
                            remaining: FRAME_MS,
                        };
                        return Some(Some(Renderer::worker(client)));
                    }
                }
                return None;
            }
        }
        let now = uptime_ms();
        // Try on the first frame. Also notice a service that starts after
        // login without waiting for the retry delay of an unsuccessful probe.
        if self.last.is_some_and(|t| now.wrapping_sub(t) < 500) {
            return None;
        }
        self.last = Some(now);
        let target = CompositionTarget::current();
        if self.target != target {
            self.target = target;
            self.failures = 0;
            self.attempted = None;
            if current.is_some() {
                return Some(None);
            }
        }
        let target = target?;
        let delay = 3000u32 << self.failures.min(5);
        if !self.failed_draws.contains(&target)
            && current.is_none()
            && self.worker.is_none()
            && self.attempted.is_none_or(|t| now.wrapping_sub(t) >= delay)
        {
            self.attempted = Some(now);
            self.worker = Worker::spawn(target);
            if self.worker.is_none() {
                self.failures = self.failures.saturating_add(1);
            }
        }
        None
    }
}

impl Compositor {
    pub(super) fn check_renderer(&mut self) {
        let scene = &mut self.gpu_scene;
        if let Some(device) = scene.discovery.poll(scene.device.as_ref()) {
            self.glass.reset_device(&mut self.layers);
            scene.reset(device);
            self.damage_all();
        }
    }
}
