//! One Vulkan context per process. Only its worker enters the driver, including
//! startup, texture updates, glass, readback and potentially blocking teardown.
#[path = "card/renderer.rs"]
mod renderer;
pub(super) use renderer::Renderer;
use renderer::{Context, Job};

use super::Compositor;
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use anyos_std::{ipc, process::Thread, sys::uptime_ms};
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use libgpu::{CompositionTarget, Device2d};

#[cfg(not(test))]
pub(super) const VERTEX: &[u32] = include!(concat!(env!("OUT_DIR"), "/surface.vert.rs"));
#[cfg(not(test))]
const SURFACE: &[u32] = include!(concat!(env!("OUT_DIR"), "/surface.frag.rs"));
#[cfg(test)]
const VERTEX: &[u32] = &[];
#[cfg(test)]
const SURFACE: &[u32] = &[];

// Shared by all regions and lenses of one frame. While a late card is
// draining its single request, the desktop never waits for it again.
const FRAME_MS: u32 = 150;
/// The first frame after a late one. All its textures are uploaded again, so it takes longer
/// still. With the usual time a card that is busy would never finish one.
const AFTER_LATE_MS: u32 = 600;
const STALL_MS: u32 = 2000;
const RECHECK_MS: u32 = 30_000;
const MAX_RECHECKS: u8 = 3;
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
    timed_out: AtomicBool,
    late: AtomicBool,
    sent_at: AtomicU32,
    reset_textures: AtomicBool,
    /// The worker has left the driver for good.
    over: AtomicBool,
    /// The desktop waits for the end of the thread now.
    released: AtomicBool,
    request: Slot<Job>,
    reply: Slot<(u32, Vec<u32>)>,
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
            timed_out: AtomicBool::new(false),
            late: AtomicBool::new(false),
            sent_at: AtomicU32::new(0),
            reset_textures: AtomicBool::new(false),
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

    fn stop(&self) -> bool {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return false;
        }
        self.wake(self.desktop);
        self.wake(self.worker);
        true
    }

    /// Called only by the desktop, after the old renderer has been dropped.
    /// No new client may post work until this reply has been consumed.
    fn drain(&self) -> bool {
        let start = self.sent_at.load(Ordering::Relaxed);
        // Sample before taking the reply. A preempted poll must not
        // retire a device that completed before the deadline.
        let now = uptime_ms();
        if let Some((completed, _)) = self.reply.take() {
            let elapsed = completed.wrapping_sub(start);
            anyos_std::println!("compositor: late GPU reply discarded after {} ms", elapsed);
            if elapsed < STALL_MS {
                // Both the scene and pending batch have been forgotten.
                // Drop the corresponding driver keys before the next job.
                self.reset_textures.store(true, Ordering::Release);
                self.late.store(false, Ordering::Release);
                return true;
            }
        } else if now.wrapping_sub(start) < STALL_MS {
            return false;
        }
        if self.stop() {
            self.timed_out.store(true, Ordering::Release);
        }
        false
    }

    fn run(&self) {
        let Some(device) = Device2d::open_vulkan_2d(self.target, VERTEX, SURFACE) else {
            return;
        };
        let mut context = Context::new(device);
        // Keep drawing on the CPU while the driver compiles and tests glass.
        // Publish the optional result together with the device.
        if matches!(self.target, CompositionTarget::Card(_)) {
            anyos_std::println!("compositor: Vulkan 2D checking glass");
            let glass = context.probe_glass();
            self.glass_ready.store(glass, Ordering::Relaxed);
            anyos_std::println!("compositor: Vulkan 2D glass ready={}", glass);
        }
        self.ready.store(true, Ordering::Release);
        while !self.stopped.load(Ordering::Acquire) {
            let Some(job) = self.request.take() else {
                self.wait(self.worker, 1000);
                continue;
            };
            if self.reset_textures.swap(false, Ordering::Acquire) {
                context.clear_textures();
            }
            let Some(pixels) = context.execute(job) else {
                // Wake the desktop before destroying the graphics context.
                self.stop();
                break;
            };
            self.reply.put((uptime_ms(), pixels));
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
    /// What this frame got, and what is left of it
    given: u32,
    remaining: u32,
    /// After a late reply, until a whole frame was in time: when the last picture has to go
    late_until: Option<u32>,
    /// Whether this frame had a reply in time
    answered: bool,
}

impl Client {
    fn begin(&mut self) {
        if core::mem::take(&mut self.answered) {
            self.late_until = None;
        }
        self.given = if self.late_until.is_some() { AFTER_LATE_MS } else { FRAME_MS };
        self.remaining = self.given;
    }

    fn call(&mut self, job: Job) -> Option<Vec<u32>> {
        let start = uptime_ms();
        let link = &self.link;
        if link.stopped.load(Ordering::Acquire) {
            return None;
        }
        let already_waited = self.given - self.remaining;
        if let Some(end) = self.late_until {
            self.remaining = self.remaining.min((end.wrapping_sub(start) as i32).max(0) as u32);
            if self.remaining == 0 {
                // Nothing was sent, so there is no reply to wait for.
                if link.stop() {
                    link.timed_out.store(true, Ordering::Release);
                }
                return None;
            }
        }
        if self.remaining > 0 {
            link.request.put(job);
            link.wake(link.worker);
            while !link.stopped.load(Ordering::Acquire) {
                let elapsed = uptime_ms().wrapping_sub(start);
                if elapsed >= self.remaining {
                    break;
                }
                if let Some((completed, pixels)) = link.reply.take() {
                    // Count only time spent in the driver round trips.
                    // Preemption between the clock check and take also counts.
                    self.remaining = self
                        .remaining
                        .saturating_sub(uptime_ms().wrapping_sub(start));
                    if self.remaining == 0 {
                        // This is the only outstanding request. Keep its
                        // completion time for the same drain path below.
                        link.reply.put((completed, pixels));
                        break;
                    }
                    self.answered = true;
                    return Some(pixels);
                }
                link.wait(link.desktop, self.remaining - elapsed);
            }
        }
        if matches!(link.target, CompositionTarget::Card(_))
            && !link.stopped.load(Ordering::Acquire)
        {
            link.sent_at.store(start, Ordering::Relaxed);
            link.late.store(true, Ordering::Release);
            anyos_std::println!(
                "compositor: GPU late, frame waited {} ms",
                already_waited.saturating_add(uptime_ms().wrapping_sub(start))
            );
        } else {
            link.stop();
        }
        None
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if !self.link.late.load(Ordering::Acquire) {
            self.link.stop();
        }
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

struct DrawFailure {
    target: CompositionTarget,
    retries: u8,
    // None while a recovered device is in use. Keep the retry count
    // across successful probes and changes to the adapter inventory.
    since: Option<u32>,
}

#[derive(Default)]
pub(super) struct Discovery {
    worker: Option<Worker>,
    last: Option<u32>,
    target: Option<CompositionTarget>,
    failures: u8,
    attempted: Option<u32>,
    // A transient inventory gap must not re-enable a stalled device.
    failed_draws: Vec<DrawFailure>,
    // Preserved across a late reply until a fresh frame really completes.
    held_since: Option<u32>,
}

impl Discovery {
    pub(super) fn active(&self) -> Option<CompositionTarget> {
        self.target
    }
    pub(super) fn draining(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|w| w.link.late.load(Ordering::Acquire))
    }

    /// Leave scanout alone while the worker is late. Repeated late jobs
    /// cannot extend the same hold indefinitely. Never delay lock screens.
    pub(super) fn hold(&mut self, allowed: bool) -> bool {
        let Some(worker) = &self.worker else { return false };
        let link = &worker.link;
        if !link.late.load(Ordering::Acquire) {
            return false;
        }
        let start = *self.held_since.get_or_insert_with(|| link.sent_at.load(Ordering::Relaxed));
        if allowed && uptime_ms().wrapping_sub(start) < STALL_MS
            && !link.stopped.load(Ordering::Acquire)
        {
            return true;
        }
        if link.stop() {
            link.timed_out.store(true, Ordering::Release);
        }
        link.late.store(false, Ordering::Release);
        anyos_std::println!("compositor: GPU fallback, cannot keep the last frame");
        self.draw_failed();
        false
    }

    pub(super) fn presented(&mut self) {
        self.held_since = None;
    }

    pub(super) fn draw_failed(&mut self) {
        let Some(worker) = &self.worker else { return };
        if worker.link.late.load(Ordering::Acquire) && !worker.link.stopped.load(Ordering::Acquire)
        {
            return;
        }
        let target = worker.link.target;
        let slow = matches!(target, CompositionTarget::Card(_))
            && worker.link.timed_out.load(Ordering::Acquire);
        let since = Some(uptime_ms());
        if let Some(failure) = self.failed_draws.iter_mut().find(|f| f.target == target) {
            failure.since = since;
            if !slow {
                failure.retries = MAX_RECHECKS;
            }
        } else {
            self.failed_draws.push(DrawFailure {
                target,
                retries: if slow { 0 } else { MAX_RECHECKS },
                since,
            });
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
            let late = link.late.load(Ordering::Acquire);
            if current.is_some() && (stopped || ended || late) {
                self.draw_failed();
                return Some(None);
            }
            if late && (stopped || !link.drain()) {
                if link.stopped.load(Ordering::Acquire) {
                    link.late.store(false, Ordering::Release);
                    anyos_std::println!("compositor: GPU fallback, outstanding job failed or stalled");
                    self.draw_failed();
                    return Some(None);
                }
                return None;
            }
            if ended {
                self.worker = None;
                self.failures = self.failures.saturating_add(1);
            } else if current.is_none() {
                if !stopped && link.ready.load(Ordering::Acquire) {
                    if Some(link.target) != CompositionTarget::current() {
                        anyos_std::println!("compositor: Vulkan 2D target changed during probe");
                        link.stop();
                    } else {
                        if let Some(failure) = self
                            .failed_draws
                            .iter_mut()
                            .find(|f| f.target == link.target)
                        {
                            failure.since = None;
                        }
                        self.failures = 0;
                        if late {
                            anyos_std::println!("compositor: GPU resumed after late reply");
                        } else {
                            anyos_std::println!("compositor: Vulkan 2D pixel test passed");
                        }
                        // The last picture stays for STALL_MS in all, however often a card is late.
                        let since = self.held_since.unwrap_or(link.sent_at.load(Ordering::Relaxed));
                        let late_until = late.then(|| since.wrapping_add(STALL_MS));
                        let mut client = Client { link: link.clone(), given: 0, remaining: 0, late_until, answered: false };
                        client.begin();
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
        if current.is_some() || self.worker.is_some() {
            return None;
        }
        let retry = self
            .failed_draws
            .iter_mut()
            .find(|f| f.target == target && f.since.is_some());
        if let Some(failure) = retry {
            if failure.retries >= MAX_RECHECKS
                || failure
                    .since
                    .is_some_and(|t| now.wrapping_sub(t) < RECHECK_MS)
            {
                return None;
            }
            // Even failure to allocate a thread consumes this attempt.
            failure.retries += 1;
            failure.since = Some(now);
        } else if self.attempted.is_some_and(|t| now.wrapping_sub(t) < delay) {
            return None;
        }
        self.attempted = Some(now);
        self.worker = Worker::spawn(target);
        if self.worker.is_none() {
            anyos_std::println!("compositor: Vulkan 2D worker busy or failed to start");
            self.failures = self.failures.saturating_add(1);
        }
        None
    }
}

impl Compositor {
    pub(super) fn check_renderer(&mut self) {
        let scene = &mut self.gpu_scene;
        if let Some(device) = scene.discovery.poll(scene.device.as_ref()) {
            if device.is_none() && scene.device.is_some() && !scene.discovery.draining() {
                anyos_std::println!("compositor: GPU fallback, renderer unavailable");
            }
            self.glass.reset_device(&mut self.layers);
            scene.reset(device);
            self.damage_all();
        }
    }
}
