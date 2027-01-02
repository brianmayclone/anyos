// SPDX-License-Identifier: MIT
//! One card with its display driver. The control thread adds and starts the
//! device, then runs the requests of others. A second thread serves interrupts
//! and deferred calls. Both hold the gate of the driver while they are in it.
use super::{
    abi::{self, ddi},
    abi_full::Place, callbacks, desktop, monitor_modes, monitors,
    engine::Engine,
    ground::{Kernel, Own, Reports},
    pcilist,
    port::{self, Table},
    output::Output,
    post,
    present::{self, Picture},
    rendering, trial,
};
use super::super::{
    context::{self, Context},
    delay,
    interrupt::{self, Message},
    kernel,
    memory::{self, Run},
    ndis,
    storport::{field, set},
    system,
    wdf::{call, Host},
    wdm,
};
use crate::{
    arch::x86::{pad_host::DeviceMapping, pit},
    drivers::pci,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{boxed::Box, collections::VecDeque, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

const DEVICE: u8 = 5;
/// How often a driver without a monitor is asked that reports changes meanwhile
const MOST_QUESTIONS: u32 = 5;
const DISPATCH: u8 = 2;
/// More outputs than any card has
const MOST_CHILDREN: u32 = 64;
/// RequiredDmaQueueEntry, for cards of AMD
const QUEUED: u32 = 16;
pub(super) const AMD: u16 = 0x1002;

pub(super) struct Adapter {
    pub(super) host: &'static Host,
    pub(super) table: Table,
    /// What the driver calls its device
    pub(super) context: AtomicU64,
    /// Device object of the bus
    pub(super) object: u64,
    /// `CM_RESOURCE_LIST`
    pub(super) resources: u64,
    pub(super) registry: Run,
    /// Read once, because the card does not answer meanwhile
    pub(super) bars: Vec<pci::Bar>,
    /// The driver asked for its deferred routine.
    pub(super) dpc: AtomicBool,
    /// Started, and open for requests
    ready: AtomicBool,
    /// A monitor came or went.
    pub(super) changed: AtomicBool,
    /// The size that fits the monitor: width above, height below. 0 if it is not known
    pub(super) natural: AtomicU64,
    /// Pictures that the card can show at the same time
    pictures: AtomicU32,
    /// Rounds of the control thread, which stand still when the driver hangs
    pub(super) beat: AtomicU32,
    /// Somebody wants the driver to end in an orderly way.
    leave: AtomicBool,
    /// It has done so.
    left: AtomicBool,
    /// How many outputs the started card has, and the one with a monitor plus one
    children: AtomicU32,
    target: AtomicU32,
    /// Which start of a driver this is, from 1 on
    turn: u32,
    /// Tick at which the reset of the card began that the driver is in now, or zero
    pub(super) reset_since: AtomicU32,
    /// `Engine::done` after the tests, as of the last round. Whoever asks does not
    /// wait for the driver.
    done: AtomicU64,
    /// Interrupts that the driver reported to the system
    pub(super) notices: AtomicU32,
    pub(super) reports: Reports,
    /// Memory and work of a card with 3D
    pub(super) engine: Own,
    jobs: Spinlock<VecDeque<Job>>,
    /// The control thread, while it has nothing to do
    pub(super) idle: context::Sleeper,
    screen: Spinlock<Option<Output>>,
    _messages: Vec<Message>,
    _map: Option<DeviceMapping>,
}
unsafe impl Send for Adapter {}
unsafe impl Sync for Adapter {}

/// Work of another thread for the control thread
type Job = Box<dyn FnOnce(&Adapter) + Send>;

static TURNS: AtomicU32 = AtomicU32::new(1);
static ALL: Spinlock<Vec<&'static Adapter>> = Spinlock::new(Vec::new());
static SERVICE: Spinlock<Vec<&'static Adapter>> = Spinlock::new(Vec::new());

/// The adapter of the driver on this thread, if `handle` names it
pub(super) fn own(handle: u64) -> Option<&'static Adapter> {
    let domain = context::domain()?;
    let all = ALL.lock();
    let found = all.iter().copied().find(|a| *a as *const Adapter as u64 == handle);
    found.filter(|a| core::ptr::eq(a.host.domain, domain))
}

/// The adapter of the driver on this thread
pub(super) fn current() -> Option<&'static Adapter> {
    let domain = context::domain()?;
    ALL.lock().iter().copied().find(|a| core::ptr::eq(a.host.domain, domain))
}

fn failed(what: &str, status: u64) -> Result<(), String> {
    match status as u32 as i32 {
        0.. => Ok(()),
        status => Err(alloc::format!("{} failed with {:#x}", what, status)),
    }
}

/// Only the device of the calling driver, after start and before stop.
pub(in crate::drivers::nt) fn active_display(device: u64) -> bool {
    current().is_some_and(|a| a.object == device && a.ready.load(Ordering::Acquire) && !a.host.domain.dead())
}

/// Cards whose driver runs
pub(super) fn running() -> Vec<&'static Adapter> {
    ALL.lock().iter().copied().filter(|a| a.ready.load(Ordering::Acquire) && !a.host.domain.dead()).collect()
}

/// How far the control thread of a card has come
pub(in crate::drivers::nt) fn beat(at: (u8, u8, u8)) -> Option<u32> {
    running().into_iter().find(|a| a.at() == at).map(|a| a.beat.load(Ordering::Relaxed))
}

/// Let the driver of a card stop it, leave it and unload itself. A card with a
/// processor of its own needs that before the next driver. False if the driver did
/// not come back from that in time, or if none runs. Then it has to be cut off.
pub(in crate::drivers::nt) fn leave(at: (u8, u8, u8), most_ms: u32) -> bool {
    let Some(a) = running().into_iter().find(|a| a.at() == at) else { return false };
    a.leave.store(true, Ordering::Release);
    context::within(most_ms, || a.host.domain.dead());
    a.left.load(Ordering::Acquire)
}

/// The computer goes off or restarts. Nobody starts a driver once more then.
static LEAVING: AtomicBool = AtomicBool::new(false);
pub(in crate::drivers::nt) fn leaving() -> bool {
    LEAVING.load(Ordering::Acquire)
}
/// Every driver that runs is told to stop its card. Gives these cards.
pub(in crate::drivers::nt) fn leave_all() -> Vec<pci::PciDevice> {
    LEAVING.store(true, Ordering::Release);
    let all = running();
    for a in &all {
        a.leave.store(true, Ordering::Release);
        a.idle.wake();
    }
    all.iter().map(|a| a.host.device.clone()).collect()
}

/// The driver has ended or is cut off, in whatever way. Programs wait for its card no
/// longer. Called before another driver can start on the card, and again later.
pub(in crate::drivers::nt) fn gone(domain: &'static context::Domain) {
    super::settings::end(domain);
    let mut ended = Vec::new();
    ALL.lock().retain(|a| {
        let stays = !core::ptr::eq(a.host.domain, domain);
        if !stays {
            ended.push((a.luid(), *a as *const Adapter as u64));
        }
        stays
    });
    for (luid, handle) in ended {
        rendering::gone(luid);
        super::services::gone(handle);
    }
}

/// Which of the routines for interrupts of a card runs now, also while its driver starts, or
/// zero
pub(in crate::drivers::nt) fn routine_of(at: (u8, u8, u8)) -> u32 {
    let all = ALL.lock();
    all.iter().find(|a| a.at() == at && !a.host.domain.dead()).map_or(0, |a| a.host.domain.routine_now())
}

/// When the present reset of a card began, also while its driver starts, or zero. The reset
/// of a driver that has ended does not count.
pub(in crate::drivers::nt) fn reset_of(at: (u8, u8, u8)) -> u32 {
    let all = ALL.lock();
    all.iter().find(|a| a.at() == at && !a.host.domain.dead()).map_or(0, |a| a.reset_since.load(Ordering::Relaxed))
}

/// Work of programs that a card with 3D has done since its driver started
pub(in crate::drivers::nt) fn done(at: (u8, u8, u8)) -> Option<u64> {
    running().into_iter().find(|a| a.at() == at && a.table.full()).map(|a| a.done.load(Ordering::Relaxed))
}

/// The running card with this number
pub(super) fn find(luid: [u32; 2]) -> Option<&'static Adapter> {
    running().into_iter().find(|a| a.luid() == luid)
}

/// PowerDeviceD3
const ASLEEP: u64 = 4;

impl Adapter {
    /// Work for the control thread that nobody waits for. It runs as the system, so it
    /// may only clean up and never carries data of a program.
    pub(super) fn later(&self, work: impl FnOnce(&Adapter) + Send + 'static) {
        self.jobs.lock().push_back(Box::new(work));
        self.idle.wake();
    }
    /// The only way into the driver for threads that are not its own. The work
    /// runs on the control thread, inside the gate, because a fault there ends
    /// the thread. `None` if the card is gone before the work is done.
    pub(super) fn request<T: Send + 'static>(
        &self, work: impl FnOnce(&Table, u64) -> T + Send + 'static,
    ) -> Option<T> {
        self.on_control(move |a| Some(work(&a.table, a.device())), || ())
    }
    /// The same for memory and work of a card with 3D. `None` also if it has none.
    pub(super) fn graphics<T: Send + 'static>(
        &self, work: impl FnOnce(&mut Engine<Kernel>) -> T + Send + 'static,
    ) -> Option<T> {
        self.on_control(move |a| a.engine.with(work), || ())
    }
    /// The same, and the driver sees the memory of the program that the current thread
    /// belongs to. `None` also if that ends before. Only for calls where Windows does so.
    pub(super) fn graphics_in<T: Send + 'static>(
        &self, program: &super::programs::Program, work: impl FnOnce(&mut Engine<Kernel>) -> T + Send + 'static,
    ) -> Option<T> {
        let caller = super::visit::Caller::current(program.owner, program.user.end());
        let host = caller.clone();
        self.on_control(
            move |a| host.with(|| a.engine.with(work)).flatten(),
            || caller.bring(&|page, write| program.user.bring(page, write)),
        )
    }
    /// `meanwhile`: what this thread does again and again until the answer is there
    fn on_control<T: Send + 'static>(
        &self, work: impl FnOnce(&Adapter) -> Option<T> + Send + 'static, meanwhile: impl Fn(),
    ) -> Option<T> {
        let answer = Arc::new((Spinlock::new(None), context::Sleeper::new()));
        let place = answer.clone();
        // Capture the process leader before handing off to the control thread.
        let (pid, owner) = scheduler::current_thread_page_directory()
            .map_or((4, 0), |pd| (scheduler::process_leader_tid(), pd.as_u64()));
        self.jobs.lock().push_back(Box::new(move |a: &Adapter| {
            let result = context::caller().and_then(|caller| {
                caller.request(pid, owner, || super::tokens::for_others(|| work(a)))
            });
            *place.0.lock() = Some(result);
            place.1.wake();
        }));
        self.idle.wake();
        loop {
            if let Some(result) = answer.0.lock().take() {
                return result;
            }
            meanwhile();
            if self.host.domain.dead() {
                return None;
            }
            answer.1.sleep(|| answer.0.lock().is_some());
        }
    }
    /// The number of the adapter for the driver and for programs, low part first. Each
    /// start has its own, so what a program got from the driver before stays invalid.
    pub(super) fn luid(&self) -> [u32; 2] {
        let p = &self.host.device;
        [self.turn << 16 | u32::from(p.bus) << 8 | u32::from(p.device) << 3 | u32::from(p.function), 0]
    }
    pub(super) fn sources(&self) -> u32 {
        self.pictures.load(Ordering::Acquire)
    }
    /// Bus and device
    pub(super) fn place(&self) -> (u8, u8) {
        (self.host.device.bus, self.host.device.device)
    }
    pub(super) fn vendor(&self) -> u16 {
        self.host.device.vendor_id
    }
    /// Bus, device and function
    pub(super) fn at(&self) -> (u8, u8, u8) {
        (self.host.device.bus, self.host.device.device, self.host.device.function)
    }
    /// Before each way into the driver on the control thread: once the driver is
    /// stopped, another one may have the card.
    fn check(&self) {
        if self.host.domain.dead() {
            context::end_if_dead();
        }
    }
    pub(super) fn device(&self) -> u64 {
        self.context.load(Ordering::Acquire)
    }
    unsafe fn new(host: &'static Host, table: Table) -> Result<&'static Self, String> {
        const MEMORY: &str = "not enough memory";
        let p = &host.device;
        let bars = (0..6).filter_map(|i| pci::bar(p, i)).collect();
        // Windows hands over every device awake.
        if !crate::drivers::pci::awake(p, context::pause) {
            return Err("the card does not wake up".into());
        }
        pci::bus_master(p, true);
        let wanted = interrupt::available(p);
        let enabled = if wanted == 0 { None } else { interrupt::enable(p, &host.domain.line, wanted) };
        let (messages, map) = enabled.ok_or("device offers no usable message interrupts")?;
        if let Some(cpu) = messages.first().and_then(interrupt::processor) {
            crate::serial_println!("NT display: interrupts of the card go to processor {}", cpu);
        }
        super::messages::begin(p, &messages);
        let page = Run::new(4096).ok_or(MEMORY)?;
        // One list for the bus, with the entries behind its head
        set(page.ptr, 0, 1u32);
        set(page.ptr, 4, 5u32);
        set(page.ptr, 8, u32::from(p.bus));
        ndis::resources(page.ptr.add(12), p, &messages);
        let resources = page.ptr as u64;
        core::mem::forget(page);
        let registry = Run::new(4096).ok_or(MEMORY)?;
        let (object, instance) = pcilist::of(p).ok_or(MEMORY)?;
        let path = super::keys::software_path(instance);
        let mut n = 0;
        for unit in path.encode_utf16() {
            set(registry.ptr, 16 + n, unit);
            n += 2;
        }
        set(registry.ptr, 0, n as u16);
        set(registry.ptr, 2, n as u16 + 2);
        set(registry.ptr, 8, registry.ptr as u64 + 16);
        Ok(Box::leak(Box::new(Self {
            host,
            table,
            context: AtomicU64::new(0),
            object,
            resources,
            registry,
            bars,
            dpc: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            changed: AtomicBool::new(false),
            natural: AtomicU64::new(0),
            pictures: AtomicU32::new(0),
            beat: AtomicU32::new(0),
            leave: AtomicBool::new(false),
            left: AtomicBool::new(false),
            children: AtomicU32::new(0),
            target: AtomicU32::new(0),
            turn: TURNS.fetch_add(1, Ordering::Relaxed),
            reset_since: AtomicU32::new(0),
            done: AtomicU64::new(0),
            notices: AtomicU32::new(0),
            reports: Reports::new(),
            engine: Own::new(),
            jobs: Spinlock::new(VecDeque::new()),
            idle: context::Sleeper::new(),
            screen: Spinlock::new(None),
            _messages: messages,
            _map: map,
        })))
    }

    unsafe fn start(&'static self) -> Result<(), String> {
        let mut device = 0u64;
        failed("adding the device", call!(self.table.at(ddi::ADD), self.object, &raw mut device))?;
        if device == 0 {
            return Err("driver created no device".into());
        }
        self.context.store(device, Ordering::Release);
        // Interrupts may come while the driver starts its card.
        if !self.host.domain.comes() {
            return Err("the driver has ended".into());
        }
        crate::arch::x86::stolen::measure();
        SERVICE.lock().push(self);
        if scheduler::spawn_worker(service, context::INTERRUPTS, "nt_display") == 0 {
            SERVICE.lock().retain(|a| !core::ptr::eq(*a, self));
            self.host.domain.came();
            self.remove();
            return Err("no thread for the device".into());
        }
        let page = Run::new(4096).ok_or("not enough memory")?;
        let (information, interface) = (page.ptr, page.ptr.add(0x100));
        let (sources, children) = (page.ptr.add(0x400).cast::<u32>(), page.ptr.add(0x404).cast::<u32>());
        // DXGK_START_INFO
        // So many jobs must fit into each queue of the card. With zero AMD's driver calls a
        // wrong address while it sets up its queues. An engine gets one job at a time and
        // now and then one that moves memory, so this is more than enough. NVIDIA's driver
        // runs with zero. What it does with another number is not known well enough yet.
        set(information, 0x00, if self.host.device.vendor_id == AMD { QUEUED } else { 0 });
        set(information, 0x14, self.luid());
        callbacks::fill(interface, self as *const Self as u64);
        self.host.domain.mark.works(true);
        super::progress::begins(self.host.domain, false);
        desktop::touch(self.at());
        let started = call!(
            self.table.at(ddi::START), device, information as u64, interface as u64, sources as u64, children as u64
        );
        super::progress::over();
        self.check();
        delay::tell("while starting");
        if let Err(why) = failed("starting the device", started) {
            self.remove();
            return Err(why);
        }
        let (sources, children) = (sources.read(), children.read());
        self.pictures.store(sources, Ordering::Release);
        crate::serial_println!("NT display: started, {} pictures, {} outputs", sources, children);
        #[cfg(feature = "display-head-test")]
        super::headstate::begins(self);
        self.children.store(children.min(MOST_CHILDREN), Ordering::Release);
        let result = if children > MOST_CHILDREN {
            Err("driver reported too many outputs".into())
        } else {
            let desktop = desktop::wanted(self.at());
            // The picture of before stays until the card has proven itself.
            // Only a desktop or an order for a test picture needs a monitor.
            let needed = desktop.is_some() || trial::needs(self.at());
            self.prove(device).and_then(|_| self.outputs(children, needed)).and_then(|output| match output {
                None if desktop.is_some() => Err("no monitor at this card".into()),
                Some(output) if desktop.is_some() => {
                    let screen = desktop::show(self, output, desktop.unwrap_or_default())?;
                    *self.screen.lock() = Some(screen);
                    Ok(())
                }
                // Only a test shows a picture on a second monitor.
                _ if !trial::tested(self.at()) && !trial::needs(self.at()) => Ok(()),
                Some(output) if !self.full() || !trial::looks() => match self.test_picture(output) {
                    // The card has proven that it draws, and nobody asked for a picture.
                    Err(why) if self.full() && !trial::needs(self.at()) => {
                        crate::serial_println!("NT display: no test picture, {}", why);
                        Ok(())
                    }
                    shown => shown,
                },
                _ => Ok(()),
            })
        };
        if let Err(why) = &result {
            // A driver may never come back from its stop.
            crate::serial_println!("NT display: the card is stopped again, {}", why);
            self.stop();
        } else if self.full() {
            // Only work of programs counts.
            self.engine.with(|e| e.done = 0);
        }
        result
    }
    /// A driver with 3D that does not work or draws wrong points ends here. Nobody
    /// gets its card.
    fn prove(&'static self, device: u64) -> Result<(), String> {
        if !self.full() {
            return Ok(());
        }
        self.engine.start(self, device);
        match self.engine.with(super::proof::run) {
            Some(true) => {}
            Some(false) => {
                crate::serial_println!("NT display: no 3D with this card, it failed the proof");
                return Err("the card failed the proof".into());
            }
            // Such a start only asks about the card.
            None if trial::looks() => {}
            None => return Err("no 3D with this card".into()),
        }
        #[cfg(feature = "display-engine-guest-test")]
        self.engine.with(super::trial_engine::run);
        Ok(())
    }
    pub(super) fn has_place(&self, place: Place) -> bool {
        self.table.has(place)
    }
    pub(super) fn function(&self, i: usize) -> u64 {
        self.table.at(i)
    }
    /// A call about outputs to a driver with 3D. It may ask for more meanwhile.
    pub(super) fn ask(&self, place: Place, argument: u64) -> u32 {
        self.engine.with(|e| e.ask_mode(place, argument)).unwrap_or(0xc000_00bb)
    }
    pub(super) fn full(&self) -> bool {
        self.table.full()
    }
    /// The first output with a monitor
    unsafe fn outputs(&self, count: u32, needed: bool) -> Result<Option<u32>, String> {
        // One empty entry more, as the documentation asks for
        let bytes = (count as usize + 1) * abi::CHILD;
        let list = Run::new(bytes).ok_or("not enough memory")?;
        let listed = call!(self.table.at(ddi::CHILD_RELATIONS), self.device(), list.ptr as u64, bytes as u32);
        // The second card of many notebooks only draws. Its driver has nothing to list and may
        // refuse, which is no reason to stop it.
        if count == 0 {
            crate::serial_println!("NT display: a card without outputs, {:#x}", listed as u32);
            return Ok(None);
        }
        failed("listing the outputs", listed)?;
        let status = Run::new(4096).ok_or("not enough memory")?;
        let reported = monitors::find(self);
        let found = |first: Option<u32>| {
            let output = first.or_else(|| reported.first().copied());
            if let (Some(output), true) = (output, self.full()) {
                monitors::describe(self, output);
            }
            if output.is_none() {
                monitor_modes::gone(self as *const Self as u64, None);
            }
            output
        };
        // While it is asked, a driver may find a monitor and still say that the output is
        // free. After a report it is asked again. If a monitor is needed, it is also asked
        // without a report: once more in the same way, and then so that it may disturb pictures.
        // An error is no reason to ask again.
        for turn in 1..=MOST_QUESTIONS {
            self.changed.store(false, Ordering::Release);
            let gently = !needed || turn != 3;
            let begun = pit::get_ticks();
            let (first, free) = self.connected(&list, count, &status, turn, gently);
            if !gently {
                crate::serial_println!("NT display: that question took {} ms", pit::get_ticks().wrapping_sub(begun));
            }
            let again = self.changed.load(Ordering::Acquire) || needed && turn < 3;
            self.target.store(first.map_or(0, |t| t.wrapping_add(1)), Ordering::Release);
            if first.is_some() || !free || !again {
                return Ok(found(first));
            }
            context::outside(|| context::pause(200));
        }
        Ok(found(None))
    }
    /// The driver's answer for each output: the first one with a monitor, and whether
    /// there are video outputs and the driver called all of them free
    unsafe fn connected(&self, list: &Run, count: u32, status: &Run, turn: u32, gently: bool) -> (Option<u32>, bool) {
        let (mut first, mut free, mut wrong) = (None, 0, 0);
        for i in 0..count as usize {
            let child = list.ptr.add(i * abi::CHILD);
            let (kind, number): (u32, u32) = (field(child, 0), field(child, 24));
            if kind != abi::VIDEO_OUTPUT {
                continue;
            }
            set(status.ptr, 0, abi::STATUS_CONNECTION);
            set(status.ptr, 4, number);
            set(status.ptr, 8, 0u32);
            let answer = call!(self.table.at(ddi::CHILD_STATUS), self.device(), status.ptr as u64, gently as u8) as u32;
            let answered = (answer as i32) >= 0;
            let connected = answered && field::<u8>(status.ptr, 8) != 0;
            free += u32::from(answered && !connected);
            wrong += u32::from(!answered);
            if connected && first.is_none() {
                first = Some(number);
            }
            crate::serial_println!(
                "NT display: output {} connector {:#x} {} ({:#x}), question {}{}",
                number, field::<u32>(child, 4), if connected { "connected" } else if answered { "free" } else { "without an answer" }, answer,
                turn, if gently { "" } else { ", pictures may be disturbed" }
            );
        }
        (first, free > 0 && wrong == 0)
    }
    /// A start on an order shows a picture whose every point is known, so that
    /// a test can compare what arrives at the monitor.
    fn test_picture(&self, output: u32) -> Result<(), String> {
        let screen = Output::start(self, 0, output, (1280, 800))?;
        let (width, height) = (screen.width, screen.height);
        let mut points = Vec::new();
        points.try_reserve_exact(width as usize * height as usize).map_err(|_| "not enough memory")?;
        let moved = if trial::second(self.at()) { abi::MOVED } else { 0 };
        points.extend((0..height).flat_map(|y| (0..width).map(move |x| abi::test_point(x + moved, y))));
        let picture = Picture { points: &points, width, height };
        let shown = screen.show(self, &picture, &[[0, 0, width as i32, height as i32]]);
        let mut back = Vec::new();
        if shown.is_ok() && self.full() && back.try_reserve_exact(points.len()).is_ok() {
            back.resize(points.len(), 0u32);
            if let Some(read) = screen.read(self, &mut back) {
                let wrong = back.iter().zip(&points).filter(|(a, b)| (*a ^ *b) & 0xff_ffff != 0).count();
                crate::serial_println!("NT display: the output shows memory with {} wrong points, {:?}", wrong, read);
            }
        }
        // Kept in any case: the driver may still use the mode.
        *self.screen.lock() = Some(screen);
        shown?;
        crate::serial_println!("NT display: test picture {}x{} handed over, moved by {}", width, height, moved);
        Ok(())
    }

    unsafe fn remove(&self) {
        self.check();
        let device = self.context.swap(0, Ordering::AcqRel);
        if device != 0 {
            call!(self.table.at(ddi::REMOVE), device);
        }
        call!(self.table.at(ddi::UNLOAD));
        self.host.domain.mark.loaded(false);
        monitor_modes::end(self as *const Self as u64);
    }
    /// Its ranges for registers and memory: start and length
    pub(super) fn memory(&self) -> Vec<(u64, u64)> {
        self.bars.iter().filter(|b| !b.io).map(|b| (b.base, b.bytes as u64)).collect()
    }
    /// Whether all of this is memory of the card, behind one BAR
    pub(super) fn has(&self, physical: u64, bytes: u64) -> bool {
        let Some(end) = physical.checked_add(bytes).filter(|_| bytes != 0) else { return false };
        self.bars.iter().any(|b| !b.io && physical >= b.base && end <= b.base + b.bytes as u64)
    }
    unsafe fn stop(&self) {
        // A failed desktop handover can stop us without going through retire.
        self.ready.store(false, Ordering::Release);
        #[cfg(feature = "display-head-test")]
        super::headstate::ends();
        self.check();
        let target = self.hands_over();
        let screen = self.screen.lock().take();
        let mode = screen.map(|screen| screen.end(self, target.is_some()));
        if target.is_none() {
            self.monitor_sleeps();
        }
        monitors::leave(self);
        self.engine.stop(self);
        delay::tell("while running");
        super::progress::begins(self.host.domain, true);
        let over = target.is_some_and(|target| self.hand_over(target));
        // To find out on a real card what else its driver waits for
        #[cfg(feature = "display-sleep-test")]
        if !over && self.full() && self.target.load(Ordering::Acquire) != 0 {
            let status = call!(self.function(Place::SetPowerState as usize), self.device(), u64::from(u32::MAX), ASLEEP, 0u64) as u32;
            crate::serial_println!("NT display: the card sleeps {:#x}", status);
        }
        let status = if over { 0 } else { call!(self.table.at(ddi::STOP), self.device()) as u32 };
        super::progress::over();
        drop(mode);
        crate::serial_println!("NT display: stopped with {:#x}", status);
        if status as i32 >= 0 {
            self.host.domain.mark.works(false);
        }
        delay::tell("while stopping");
        self.remove();
    }

    /// The output whose monitor the driver hands over when it stops: only on the card that
    /// showed the picture of the firmware, which does not come back by itself. Drivers refuse
    /// it on others. None: the output is switched off, and the plain stop follows.
    unsafe fn hands_over(&self) -> Option<u32> {
        if self.table.at(ddi::STOP_AND_RELEASE) == 0 || leaving() || !desktop::from_firmware() || desktop::wanted(self.at()).is_none() {
            return None;
        }
        if self.target.load(Ordering::Acquire) == 0 {
            // It failed before anybody looked for a monitor.
            let _ = self.outputs(self.children.load(Ordering::Acquire), true);
        }
        self.target.load(Ordering::Acquire).checked_sub(1)
    }
    /// The monitor goes to sleep, also one that never got a picture. Windows tells the driver
    /// so before it stops the card.
    unsafe fn monitor_sleeps(&self) {
        let (run, target) = (self.function(Place::SetPowerState as usize), self.target.load(Ordering::Acquire));
        if let (true, Some(target)) = (self.full() && run != 0, target.checked_sub(1)) {
            let begun = pit::get_ticks();
            let status = call!(run, self.device(), target, ASLEEP, 0u64) as u32;
            crate::serial_println!("NT display: the monitor sleeps {:#x}, {} ms", status, pit::get_ticks().wrapping_sub(begun));
        }
    }
    /// Stop the card like this. What the driver leaves is a plain picture in the memory of its
    /// card. False if the card still has to be stopped.
    unsafe fn hand_over(&self, target: u32) -> bool {
        let Some(page) = Run::new(4096) else { return false };
        let run = self.table.at(ddi::STOP_AND_RELEASE);
        let status = call!(run, self.device(), target, page.ptr as u64) as u32;
        let left = page.ptr.cast::<post::Information>().read();
        crate::serial_println!("NT display: the driver gives the picture back with {:#x}: {:?}", status, left);
        let done = status as i32 >= 0;
        if done {
            post::left(self.at(), &left, |at, bytes| self.has(at, bytes));
        }
        done
    }

    /// Take the card from the programs and stop it. Without success nothing is freed.
    fn retire(&self) {
        // New requests do not find the card. Those that are under way are still served,
        // because their threads may be about to show memory of the card to a program.
        self.ready.store(false, Ordering::Release);
        rendering::leaving(self.luid());
        for _ in 0..300 {
            loop {
                let job = self.jobs.lock().pop_front();
                let Some(job) = job else { break };
                job(self);
            }
            if rendering::quiet(self.luid()) {
                rendering::gone(self.luid());
                unsafe { self.stop() };
                self.left.store(true, Ordering::Release);
                return;
            }
            context::outside(|| context::pause(10));
        }
        crate::serial_println!("NT display: a program does not let go of the card");
    }
    /// Runs a routine for interrupts where the watch sees it.
    fn routine<T>(&self, what: &str, which: u64, run: impl FnOnce() -> T) -> T {
        self.host.domain.routine(|| context::timed(what, which, run))
    }
    /// One round of interrupts and deferred calls. True if there was work.
    unsafe fn serve(&self, context: &Context) -> bool {
        let domain = self.host.domain;
        let device = self.device();
        let mut busy = false;
        let since = domain.line.since.load(Ordering::Relaxed);
        let pending = domain.line.pending.swap(0, Ordering::AcqRel);
        if pending != 0 {
            delay::over(delay::What::Interrupt, since, domain);
        }
        if device != 0 {
            for i in (0..32u32).filter(|i| pending & 1 << i != 0) {
                self.routine("interrupt", i.into(), || context.at(DEVICE, || call!(self.table.at(ddi::INTERRUPT), device, i)));
                busy = true;
            }
            if self.dpc.swap(false, Ordering::AcqRel) {
                self.routine("DPC of the card", 0, || context.at(DISPATCH, || call!(self.table.at(ddi::DPC), device)));
                busy = true;
            }
        }
        for _ in 0..domain.queued() {
            let Some((dpc, a, b)) = domain.call() else { break };
            self.routine("DPC", dpc as u64, || context.at(DISPATCH, || kernel::run_dpc(dpc, a, b)));
            busy = true;
        }
        busy | context::timed("timers", 0, || wdm::run_timers(self.host) | system::run_timers(domain, context))
    }
}

impl present::Driver for Adapter {
    unsafe fn call(&self, function: usize, argument: *mut u64) -> Option<u32> {
        self.check();
        let run = self.table.at(function);
        (run != 0).then(|| call!(run, self.device(), argument as u64) as u32)
    }
}

extern "C" fn service() {
    let adapter = SERVICE.lock().pop();
    // Keyboard, timer and output to a serial port can keep the first processor busy for
    // longer than a card may wait (#3169).
    if cfg!(feature = "display-first-processor-test") {
        scheduler::affinity::move_worker(1);
    } else {
        scheduler::affinity::avoid_first_cpu();
    }
    crate::serial_println!("NT display: the thread for interrupts of the card is on processor {}", crate::arch::hal::cpu_id());
    let ready = memory::leave_low_memory();
    if let Some(a) = adapter.filter(|_| !ready) {
        a.host.domain.came();
    }
    if let Some(a) = adapter.filter(|_| ready) {
        let domain = a.host.domain;
        domain.line.thread.store(scheduler::current_tid(), Ordering::Release);
        let context = Context::join(domain);
        domain.came();
        while !domain.dead() {
            let busy = unsafe { a.serve(context) };
            domain.exit();
            if !busy {
                context::pause(1);
            }
            domain.enter();
        }
        domain.exit();
        context::leave();
    }
    scheduler::exit_current(0);
}

/// Runs on the control thread after DriverEntry, inside the gate.
pub(in crate::drivers::nt) fn control(host: &'static Host) -> String {
    let started = port::registered()
        .ok_or_else(|| String::from("driver registered no display functions"))
        .and_then(|table| {
            unsafe { Adapter::new(host, table) }
        })
        .and_then(|a| {
            ALL.lock().push(a);
            unsafe { a.start() }.map(|_| a)
        });
    let a = match started {
        Ok(a) => a,
        Err(why) => {
            host.domain.stop();
            return why;
        }
    };
    super::super::running();
    a.ready.store(true, Ordering::Release);
    #[cfg(feature = "display-endurance-test")]
    let mut steady = super::steady::Steady::new();
    let mut looked = pit::real_ms_since_boot();
    while !host.domain.dead() {
        a.beat.fetch_add(1, Ordering::Relaxed);
        if a.leave.load(Ordering::Acquire) {
            a.retire();
            host.domain.stop();
            break;
        }
        if desktop::wanted(a.at()).is_some() {
            // Out of its lock while the driver works
            let mut screen = a.screen.lock().take();
            let shows = screen.as_mut().is_none_or(|s| desktop::serve(a, s));
            *a.screen.lock() = screen;
            if !shows {
                unsafe { a.stop() };
                host.domain.stop();
                break;
            }
        }
        delay::so_far();
        if pit::real_ms_since_boot().wrapping_sub(looked) >= 2000 {
            looked = pit::real_ms_since_boot();
            unsafe { super::settings::look() };
            #[cfg(feature = "display-real-card-test")]
            a.engine.tell_memory();
        }
        // The lock ends before the driver is called.
        let job = a.jobs.lock().pop_front();
        match job {
            Some(job) => job(a),
            None => {
                // Programs see the end of their work in their fences.
                a.engine.poll();
                #[cfg(feature = "display-endurance-test")]
                if !trial::looks() && !host.domain.dead() && !a.leave.load(Ordering::Acquire) {
                    let result = a.engine.with(|e| steady.round(e));
                    if result.is_none() {
                        steady.lost();
                    }
                    if result != Some(true) {
                        a.leave.store(true, Ordering::Release);
                    }
                }
                if let Some(done) = a.engine.with(|e| e.done) {
                    a.done.store(done, Ordering::Relaxed);
                }
                context::outside(|| a.idle.sleep(|| !a.jobs.lock().is_empty() || a.reports.any()));
            }
        }
    }
    gone(host.domain);
    "device stopped".into()
}
