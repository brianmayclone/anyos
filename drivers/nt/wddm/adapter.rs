// SPDX-License-Identifier: MIT
//! One card with its display driver. The control thread adds and starts the
//! device, then runs the requests of others. A second thread serves interrupts
//! and deferred calls. Both hold the gate of the driver while they are in it.
use super::{
    abi::{self, ddi},
    callbacks, desktop,
    engine::Engine,
    ground::{Kernel, Own, Reports},
    pcilist,
    port::{self, Table},
    present::{self, Picture, Screen},
    rendering, trial,
};
use super::super::{
    context::{self, Context},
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
    arch::x86::pad_host::DeviceMapping,
    drivers::pci,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{boxed::Box, collections::VecDeque, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

const DEVICE: u8 = 5;
const DISPATCH: u8 = 2;
/// More outputs than any card has
const MOST_CHILDREN: u32 = 64;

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
    /// Pictures that the card can show at the same time
    pictures: AtomicU32,
    /// Rounds of the control thread, which stand still when the driver hangs
    beat: AtomicU32,
    /// Interrupts that the driver reported to the system
    pub(super) notices: AtomicU32,
    pub(super) reports: Reports,
    /// Memory and work of a card with 3D
    pub(super) engine: Own,
    jobs: Spinlock<VecDeque<Job>>,
    screen: Spinlock<Option<Screen>>,
    _messages: Vec<Message>,
    _map: Option<DeviceMapping>,
}
unsafe impl Send for Adapter {}
unsafe impl Sync for Adapter {}

/// Work of another thread for the control thread
type Job = Box<dyn FnOnce(&Adapter) + Send>;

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

/// Cards whose driver runs
pub(super) fn running() -> Vec<&'static Adapter> {
    ALL.lock().iter().copied().filter(|a| a.ready.load(Ordering::Acquire) && !a.host.domain.dead()).collect()
}

/// How far the control thread of a card has come
pub(super) fn beat(at: (u8, u8, u8)) -> Option<u32> {
    running().into_iter().find(|a| a.at() == at).map(|a| a.beat.load(Ordering::Relaxed))
}

/// The running card with this number
pub(super) fn find(luid: [u32; 2]) -> Option<&'static Adapter> {
    running().into_iter().find(|a| a.luid() == luid)
}

impl Adapter {
    /// Work for the control thread that nobody waits for. It runs as the system, so it
    /// may only clean up and never carries data of a program.
    pub(super) fn later(&self, work: impl FnOnce(&Adapter) + Send + 'static) {
        self.jobs.lock().push_back(Box::new(work));
    }
    /// The only way into the driver for threads that are not its own. The work
    /// runs on the control thread, inside the gate, because a fault there ends
    /// the thread. `None` if the card is gone before the work is done.
    pub(super) fn request<T: Send + 'static>(
        &self, work: impl FnOnce(&Table, u64) -> T + Send + 'static,
    ) -> Option<T> {
        self.on_control(move |a| work(&a.table, a.device()))
    }
    /// The same for memory and work of a card with 3D. `None` also if it has none.
    pub(super) fn graphics<T: Send + 'static>(
        &self, work: impl FnOnce(&mut Engine<Kernel>) -> T + Send + 'static,
    ) -> Option<T> {
        self.on_control(move |a| a.engine.with(work))?
    }
    fn on_control<T: Send + 'static>(&self, work: impl FnOnce(&Adapter) -> T + Send + 'static) -> Option<T> {
        let answer = Arc::new(Spinlock::new(None));
        let place = answer.clone();
        self.jobs.lock().push_back(Box::new(move |a: &Adapter| {
            let result = super::tokens::for_others(|| work(a));
            *place.lock() = Some(result);
        }));
        loop {
            if let Some(result) = answer.lock().take() {
                return Some(result);
            }
            if self.host.domain.dead() {
                return None;
            }
            context::pause(1);
        }
    }
    /// The number of the adapter for the driver and for programs, unique since
    /// the start, low part first
    pub(super) fn luid(&self) -> [u32; 2] {
        let p = &self.host.device;
        [0x1_0000 + (u32::from(p.bus) << 8 | u32::from(p.device) << 3 | u32::from(p.function)), 0]
    }
    pub(super) fn sources(&self) -> u32 {
        self.pictures.load(Ordering::Acquire)
    }
    /// Bus and device
    pub(super) fn place(&self) -> (u8, u8) {
        (self.host.device.bus, self.host.device.device)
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
    fn device(&self) -> u64 {
        self.context.load(Ordering::Acquire)
    }
    unsafe fn new(host: &'static Host, table: Table) -> Result<&'static Self, String> {
        const MEMORY: &str = "not enough memory";
        let p = &host.device;
        let bars = (0..6).filter_map(|i| pci::bar(p, i)).collect();
        pci::bus_master(p, true);
        let wanted = interrupt::available(p);
        let enabled = if wanted == 0 { None } else { interrupt::enable(p, &host.domain.line, wanted) };
        let (messages, map) = enabled.ok_or("device offers no usable message interrupts")?;
        let page = Run::new(4096).ok_or(MEMORY)?;
        // One list for the bus, with the entries behind its head
        set(page.ptr, 0, 1u32);
        set(page.ptr, 4, 5u32);
        set(page.ptr, 8, u32::from(p.bus));
        ndis::resources(page.ptr.add(12), p, &messages);
        let resources = page.ptr as u64;
        core::mem::forget(page);
        let registry = Run::new(4096).ok_or(MEMORY)?;
        let path = "\\Registry\\Machine\\System\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}\\0000";
        let mut n = 0;
        for unit in path.encode_utf16() {
            set(registry.ptr, 16 + n, unit);
            n += 2;
        }
        set(registry.ptr, 0, n as u16);
        set(registry.ptr, 2, n as u16 + 2);
        set(registry.ptr, 8, registry.ptr as u64 + 16);
        let object = pcilist::of(p).ok_or(MEMORY)?;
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
            pictures: AtomicU32::new(0),
            beat: AtomicU32::new(0),
            notices: AtomicU32::new(0),
            reports: Reports::new(),
            engine: Own::new(),
            jobs: Spinlock::new(VecDeque::new()),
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
        SERVICE.lock().push(self);
        if scheduler::spawn_worker(service, 60, "nt_display") == 0 {
            SERVICE.lock().retain(|a| !core::ptr::eq(*a, self));
            self.remove();
            return Err("no thread for the device".into());
        }
        let page = Run::new(4096).ok_or("not enough memory")?;
        let (information, interface) = (page.ptr, page.ptr.add(0x100));
        let (sources, children) = (page.ptr.add(0x400).cast::<u32>(), page.ptr.add(0x404).cast::<u32>());
        // DXGK_START_INFO
        set(information, 0x14, self.luid());
        callbacks::fill(interface, self as *const Self as u64);
        let started = call!(
            self.table.at(ddi::START), device, information as u64, interface as u64, sources as u64, children as u64
        );
        self.check();
        if let Err(why) = failed("starting the device", started) {
            self.remove();
            return Err(why);
        }
        let (sources, children) = (sources.read(), children.read());
        self.pictures.store(sources, Ordering::Release);
        crate::serial_println!("NT display: started, {} pictures, {} outputs", sources, children);
        let result = if children > MOST_CHILDREN {
            Err("driver reported too many outputs".into())
        } else {
            let desktop = desktop::wanted(self.at());
            self.outputs(children).and_then(|output| match output {
                None if desktop.is_some() => Err("no monitor at this card".into()),
                Some(_) if desktop.is_some() && self.table.full() => {
                    Err("a driver with 3D cannot show the desktop yet".into())
                }
                Some(output) if desktop.is_some() => {
                    let screen = desktop::show(self, output, desktop.unwrap_or_default())?;
                    *self.screen.lock() = Some(screen);
                    Ok(())
                }
                // Only a test shows a picture on a second monitor.
                _ if !trial::tested(self.at()) => Ok(()),
                // A driver with 3D shows memory of its card, which is to come.
                Some(output) if !self.table.full() => self.test_picture(output),
                _ => Ok(()),
            })
        };
        if result.is_err() {
            self.stop();
        } else if self.table.full() {
            self.engine.start(self, device);
            // Programs never get a card that does not work or draws wrong points.
            if self.engine.with(super::proof::run) == Some(false) {
                crate::serial_println!("NT display: no 3D with this card, it failed the proof");
                self.engine.stop(self);
            }
            #[cfg(feature = "display-engine-guest-test")]
            self.engine.with(super::trial_engine::run);
        }
        result
    }
    /// The first output with a monitor
    unsafe fn outputs(&self, count: u32) -> Result<Option<u32>, String> {
        // One empty entry more, as the documentation asks for
        let bytes = (count as usize + 1) * abi::CHILD;
        let list = Run::new(bytes).ok_or("not enough memory")?;
        failed(
            "listing the outputs",
            call!(self.table.at(ddi::CHILD_RELATIONS), self.device(), list.ptr as u64, bytes as u32),
        )?;
        let mut first = None;
        let status = Run::new(4096).ok_or("not enough memory")?;
        for i in 0..count as usize {
            let child = list.ptr.add(i * abi::CHILD);
            let (kind, number): (u32, u32) = (field(child, 0), field(child, 24));
            if kind != abi::VIDEO_OUTPUT {
                continue;
            }
            set(status.ptr, 0, abi::STATUS_CONNECTION);
            set(status.ptr, 4, number);
            set(status.ptr, 8, 0u32);
            let answer = call!(self.table.at(ddi::CHILD_STATUS), self.device(), status.ptr as u64, 1u8) as u32;
            let connected = (answer as i32) >= 0 && field::<u8>(status.ptr, 8) != 0;
            if connected && first.is_none() {
                first = Some(number);
            }
            crate::serial_println!(
                "NT display: output {} connector {:#x} {} ({:#x})",
                number, field::<u32>(child, 4), if connected { "connected" } else { "free" }, answer
            );
        }
        Ok(first)
    }
    /// A start on an order shows a picture whose every point is known, so that
    /// a test can compare what arrives at the monitor.
    fn test_picture(&self, output: u32) -> Result<(), String> {
        let screen = Screen::start(self, 0, output, (1280, 800))?;
        let (width, height) = (screen.width, screen.height);
        let mut points = Vec::new();
        points.try_reserve_exact(width as usize * height as usize).map_err(|_| "not enough memory")?;
        points.extend((0..height).flat_map(|y| (0..width).map(move |x| abi::test_point(x, y))));
        let picture = Picture { points: &points, width, height };
        let shown = screen.show(self, &picture, &[[0, 0, width as i32, height as i32]]);
        // Kept in any case: the driver may still use the mode.
        *self.screen.lock() = Some(screen);
        shown?;
        crate::serial_println!("NT display: test picture {}x{} handed over", width, height);
        Ok(())
    }

    unsafe fn remove(&self) {
        self.check();
        let device = self.context.swap(0, Ordering::AcqRel);
        if device != 0 {
            call!(self.table.at(ddi::REMOVE), device);
        }
        call!(self.table.at(ddi::UNLOAD));
    }
    /// Whether all of this is memory of the card, behind one BAR
    pub(super) fn has(&self, physical: u64, bytes: u64) -> bool {
        let Some(end) = physical.checked_add(bytes).filter(|_| bytes != 0) else { return false };
        self.bars.iter().any(|b| !b.io && physical >= b.base && end <= b.base + b.bytes as u64)
    }
    unsafe fn stop(&self) {
        self.check();
        let screen = self.screen.lock().take();
        if let Some(screen) = &screen {
            let _ = screen.hide(self);
        }
        self.engine.stop(self);
        let status = call!(self.table.at(ddi::STOP), self.device()) as u32;
        crate::serial_println!("NT display: stopped with {:#x}", status);
        self.remove();
    }

    /// One round of interrupts and deferred calls. True if there was work.
    unsafe fn serve(&self, context: &Context) -> bool {
        let domain = self.host.domain;
        let device = self.device();
        let mut busy = false;
        let pending = domain.line.pending.swap(0, Ordering::AcqRel);
        if device != 0 {
            for i in (0..32u32).filter(|i| pending & 1 << i != 0) {
                context::timed("interrupt", i.into(), || context.at(DEVICE, || call!(self.table.at(ddi::INTERRUPT), device, i)));
                busy = true;
            }
            if self.dpc.swap(false, Ordering::AcqRel) {
                context::timed("DPC of the card", 0, || context.at(DISPATCH, || call!(self.table.at(ddi::DPC), device)));
                busy = true;
            }
        }
        for _ in 0..domain.queued() {
            let Some((dpc, a, b)) = domain.call() else { break };
            context::timed("DPC", dpc as u64, || context.at(DISPATCH, || kernel::run_dpc(dpc, a, b)));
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
    if let Some(a) = adapter.filter(|_| memory::leave_low_memory()) {
        let domain = a.host.domain;
        domain.line.thread.store(scheduler::current_tid(), Ordering::Release);
        let context = Context::join(domain);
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
            let p = &host.device;
            let tested = trial::tested((p.bus, p.device, p.function));
            if table.full() && !tested && !super::super::FULL_STARTS {
                return Err(super::super::ONLY_STORED.into());
            }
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
    while !host.domain.dead() {
        a.beat.fetch_add(1, Ordering::Relaxed);
        if desktop::wanted(a.at()).is_some() {
            // Out of its lock while the driver works
            let screen = a.screen.lock().take();
            let shows = screen.as_ref().is_none_or(|s| desktop::serve(a, s));
            *a.screen.lock() = screen;
            if !shows {
                unsafe { a.stop() };
                host.domain.stop();
                break;
            }
        }
        // The lock ends before the driver is called.
        let job = a.jobs.lock().pop_front();
        match job {
            Some(job) => job(a),
            None => {
                // Programs see the end of their work in their fences.
                a.engine.poll();
                context::outside(|| context::pause(1));
            }
        }
    }
    ALL.lock().retain(|other| !core::ptr::eq(*other, a));
    rendering::gone(a.luid());
    "device stopped".into()
}
