//! Which modules are loaded, what still points into them, and loading and
//! unloading while the system runs. The latter is for driver development: it
//! exists only in a virtual machine whose host asked for it.
use super::{host, services, window};
use crate::{
    drivers::pci,
    memory::address::PhysAddr,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

pub(super) const EIO: i32 = -5;
pub(super) const ENOENT: i32 = -2;
pub(super) const EBUSY: i32 = -16;
const EEXIST: i32 = -17;
pub(super) const EINVAL: i32 = -22;
const ENOSYS: i32 = -38;
pub(super) const EOPNOTSUPP: i32 = -95;

/// Who a driver came from.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Origin {
    /// anyOS, or the host of a virtual machine for driver development
    Shipped,
    /// Installed by the owner of this computer
    Own,
    /// Signed by the developer for one device, during a visit or to stay after it
    #[cfg(feature = "signed-drivers")]
    Signed,
}

/// Ways in which the kernel can still call a module.
#[derive(Clone, Copy)]
pub(super) enum Kind {
    File,
    Mapping,
    Thread,
    Device,
    Backlight,
    Power,
}
const KINDS: [&str; 6] = ["open files", "mappings", "threads", "devices", "brightness", "sleep"];

#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
enum State {
    Starting,
    Running,
    /// `anyos_module_init` returned an error.
    Failed,
    Stopping,
    /// Something was left after the module's exit, so it can never go.
    Defective,
}
const STATES: [(State, &str); 5] = [
    (State::Starting, "starting"),
    (State::Running, "running"),
    (State::Failed, "failed"),
    (State::Stopping, "stopping"),
    (State::Defective, "defective"),
];

pub(super) struct Image {
    pub base: u64,
    pub frames: Vec<PhysAddr>,
    pub init: u64,
    pub exit: Option<u64>,
    pub kernel: String,
    /// Addresses of the loaded sections, in the order of the file.
    pub sections: Vec<u64>,
}
struct Loaded {
    name: String,
    image: Image,
    state: AtomicU32,
    /// All uses. New ones come only from existing ones, so 0 is final.
    all: AtomicU32,
    /// The same by kind, to tell what is left.
    uses: [AtomicU32; KINDS.len()],
    detail: Spinlock<String>,
    before: Before,
    origin: Origin,
}
impl Loaded {
    fn state(&self) -> State {
        STATES[self.state.load(SeqCst) as usize].0
    }
    fn set(&self, state: State, detail: String) {
        *self.detail.lock() = detail;
        self.state.store(state as u32, SeqCst);
    }
    fn range(&self) -> core::ops::Range<u64> {
        self.image.base..self.image.base + (self.image.frames.len() * super::PAGE) as u64
    }
    fn enter(&self, kind: Kind) {
        self.all.fetch_add(1, SeqCst);
        self.uses[kind as usize].fetch_add(1, SeqCst);
    }
    fn leave(&self, kind: Kind) {
        self.uses[kind as usize].fetch_sub(1, SeqCst);
        self.all.fetch_sub(1, SeqCst);
    }
    fn count(&self, kind: Kind) -> u32 {
        self.uses[kind as usize].load(SeqCst)
    }
}

/// Entries are never freed, so uses can refer to them without counting. A
/// module that was unloaded costs a few hundred bytes.
static LOADED: Spinlock<Vec<&'static Loaded>> = Spinlock::new(Vec::new());
/// Outcome for modules that are not loaded any more or never were.
static PAST: Spinlock<Vec<(String, String)>> = Spinlock::new(Vec::new());
/// Every load and unload, to see whether a module was alone.
static CHANGES: AtomicU32 = AtomicU32::new(0);
static ENABLED: AtomicBool = AtomicBool::new(false);
/// Thread that loads a module now. It can be killed meanwhile.
static LOADING: AtomicU32 = AtomicU32::new(0);

/// Keeps the code of a module in place while something can call it.
pub(super) struct Use(Option<(&'static Loaded, Kind)>);

impl Use {
    /// The module that holds this function. Nothing for the kernel's own.
    pub fn of(address: u64, kind: Kind) -> Self {
        let list = LOADED.lock();
        let module = list.iter().copied().find(|m| m.range().contains(&address));
        if let Some(m) = module {
            m.enter(kind);
        }
        Self(module.map(|m| (m, kind)))
    }
    /// The module is about to go or did not work, so its data may be gone. Ask
    /// after `of`: unloading looks at the uses after it has announced itself, so
    /// one of both sees the other.
    pub fn closing(&self) -> bool {
        self.0.is_some_and(|(m, _)| !matches!(m.state(), State::Starting | State::Running))
    }
}
impl Clone for Use {
    fn clone(&self) -> Self {
        if let Some((m, kind)) = self.0 {
            m.enter(kind);
        }
        Self(self.0)
    }
}
impl Drop for Use {
    fn drop(&mut self) {
        if let Some((m, kind)) = self.0 {
            m.leave(kind);
        }
    }
}

/// What the system looked like before the module started.
struct Before {
    masters: Vec<(u8, u8, u8)>,
    touched: Vec<(u8, u8, u8)>,
    held: [i64; services::HELD.len()],
    changes: u32,
}
/// Devices set up by modules that can write to memory. The firmware leaves this
/// on for many others.
fn masters() -> Vec<(u8, u8, u8)> {
    pci::devices().iter().map(|d| (d.bus, d.device, d.function)).filter(|&at| services::power::touched(at) && master(at)).collect()
}
fn master((bus, device, function): (u8, u8, u8)) -> bool {
    pci::config_access(bus, device, function, 4, 2, None).is_some_and(|c| c != 0xffff && c & 4 != 0)
}
/// Devices that this module leaves switched on.
fn masters_left(module: &Loaded) -> usize {
    // Each of these has one device, which was switched off before. The others
    // may go on meanwhile.
    #[cfg(feature = "signed-drivers")]
    if module.origin == Origin::Signed {
        return super::signed::device_of(&module.name).is_some_and(master) as usize;
    }
    #[cfg(feature = "signed-drivers")]
    let other = |at: &(u8, u8, u8)| super::signed::holds(*at);
    #[cfg(not(feature = "signed-drivers"))]
    let other = |_: &(u8, u8, u8)| false;
    masters().iter().filter(|at| !module.before.masters.contains(at) && !other(at)).count()
}

pub(super) fn valid(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Enter the linked image into the list and run its init in a thread.
pub(super) fn start(name: &str, image: Image, origin: Origin) {
    let before = Before { masters: masters(), touched: services::power::all_touched(), held: services::held(), changes: CHANGES.fetch_add(1, SeqCst) + 1 };
    let module: &'static Loaded = Box::leak(Box::new(Loaded {
        name: name.into(),
        image,
        state: AtomicU32::new(State::Starting as u32),
        all: AtomicU32::new(0),
        uses: [const { AtomicU32::new(0) }; KINDS.len()],
        detail: Spinlock::new(String::new()),
        before,
        origin,
    }));
    if origin != Origin::Shipped {
        super::own::loaded_at(module.image.base);
    }
    PAST.lock().retain(|p| p.0 != name);
    LOADED.lock().push(module);
    host::loaded(name, &module.image.sections);
    if !services::thread(init, module) {
        crate::serial_println!("Module: no thread");
        module.set(State::Failed, "no thread".into());
    }
}
fn init(module: usize) {
    // SAFETY: entries are never freed.
    let module = unsafe { &*(module as *const Loaded) };
    let init: extern "C" fn() -> i32 = unsafe { core::mem::transmute(module.image.init) };
    if module.origin != Origin::Shipped {
        settle();
        let hidden = pci::devices().iter().filter(|d| occupied(d)).count();
        let hidden = if module.origin == Origin::Own { hidden } else { pci::devices().len() - 1 };
        crate::serial_println!("Module {}: cannot see {} devices that anyOS uses", module.name, hidden);
    }
    let result = init();
    crate::serial_println!("Module: started, result {}", result);
    match result {
        0 => module.set(State::Running, String::new()),
        code => module.set(State::Failed, format!("anyos_module_init returned {code}")),
    }
}

/// Until the module has started or failed. The start of the system waits here,
/// before it runs threads itself, so other processors have to do the work.
pub(super) fn wait_started(name: &str) {
    const SECOND: u64 = 1_000_000_000;
    let start = services::ak_time_ns();
    // Once the module changes the screen, it is better to see that through.
    let coming = || services::display::STATE.load(core::sync::atomic::Ordering::SeqCst) == services::display::COMING;
    while services::ak_time_ns() - start < if coming() { 45 * SECOND } else { 30 * SECOND }
        && LOADED.lock().iter().any(|m| m.name == name && m.state() == State::Starting)
    {
        services::ak_spin_us(1000);
    }
}

/// The drivers of anyOS choose their devices first, also those that take long.
pub(super) fn settle() {
    for _ in 0..600 {
        if !LOADED.lock().iter().any(|m| m.origin == Origin::Shipped && m.state() == State::Starting) {
            return;
        }
        services::ak_sleep_us(50_000);
    }
}

/// Whether an own driver must not find this device. Not all drivers of anyOS
/// register theirs, so whole classes are left out. This prevents mistakes. It
/// cannot stop a driver on purpose, which may do everything.
pub(super) fn occupied(device: &pci::PciDevice) -> bool {
    use crate::drivers::{hal, input::i2c_hid, network::rtw89, nt, smbus};
    // Its driver may look again after it has set up the device.
    if services::power::touched_by_own((device.bus, device.device, device.function)) {
        return false;
    }
    let class = match (device.class_code, device.subclass) {
        // Disks, displays and bridges.
        (1 | 3 | 6, _) => true,
        // USB, with the keyboard and the mouse.
        (0x0c, 0x03) => true,
        _ => false,
    };
    class
        || hal::LiveClaim::taken(device)
        || services::power::touched((device.bus, device.device, device.function))
        || nt::claims(device)
        || i2c_hid::owns(device)
        || rtw89::owns(device)
        || smbus::owns(device)
}

/// The module whose code is at this address.
#[cfg(feature = "signed-drivers")]
pub(super) fn name_at(address: u64) -> Option<String> {
    LOADED.lock().iter().find(|m| m.range().contains(&address)).map(|m| m.name.clone())
}

/// Start a driver of the owner, which was checked before.
pub(super) fn start_own(name: &str, file: &[u8]) {
    link_and_start(name, file, Origin::Own);
}
/// Start one that stays after a visit. It was checked before, and may have been
/// built for another version of anyOS.
#[cfg(feature = "kept-drivers")]
pub(super) fn start_kept(name: &str, file: &[u8]) {
    match super::link(file, Origin::Signed, |_| Ok(())) {
        Ok(image) => start(name, image, Origin::Signed),
        Err(why) => {
            reject(name, EINVAL, &why);
        }
    }
}
/// State and details, also where loading is closed.
pub(super) fn outcome(name: &str) -> Option<(&'static str, String)> {
    find(name).map(|m| (STATES[m.state() as usize].1, m.detail.lock().clone()))
}

// ---- driver development ----

/// Runs before the first process exists.
pub(super) fn prepare() -> bool {
    let on = host::allows_development() && window::prepare();
    if on {
        crate::serial_println!("Module: driver development is on, drivers can be loaded at any time");
        // Otherwise a driver that writes there would seem to work.
        crate::memory::virtual_mem::guard_null();
        ENABLED.store(true, SeqCst);
    }
    on
}

/// Start the driver that the host passed along with the machine.
pub(super) fn start_host_driver() {
    let Some((name, file)) = host::driver() else { return };
    if valid(&name) {
        link_and_start(&name, &file, Origin::Shipped);
    } else {
        crate::serial_println!("Module {}: has an invalid name", name);
    }
    host::follow(name);
}

/// It starts or runs, or it is being unloaded.
pub(super) fn alive(name: &str) -> bool {
    find(name).is_some_and(|m| m.state() != State::Failed)
}
pub(super) fn running(name: &str) -> bool {
    find(name).is_some_and(|m| m.state() == State::Running)
}
pub(super) fn stopping(name: &str) -> bool {
    find(name).is_some_and(|m| m.state() == State::Stopping)
}

pub fn enabled() -> bool {
    ENABLED.load(SeqCst)
}

fn find(name: &str) -> Option<&'static Loaded> {
    LOADED.lock().iter().copied().find(|m| m.name == name)
}
/// The module at an address and the offset in it. For the report of a crash,
/// so it never waits.
pub fn module_at(address: u64) -> Option<(&'static str, u64)> {
    let loaded = LOADED.try_lock()?;
    let inside = |m: &&&'static Loaded| {
        m.range().contains(&address)
    };
    let module: &'static Loaded = loaded.iter().find(inside)?;
    Some((&module.name, address - module.image.base))
}
fn past(name: &str, state: &str, detail: &str) {
    let mut past = PAST.lock();
    past.retain(|p| p.0 != name);
    if past.len() >= 32 {
        past.remove(0);
    }
    past.push((name.into(), format!("{state}\n{detail}")));
}

/// Load `/System/Drivers/modules/NAME.mod`. The result of its init follows
/// later in `status`.
pub fn load(name: &str) -> i32 {
    if !ENABLED.load(SeqCst) {
        return ENOSYS;
    }
    if !valid(name) {
        return EINVAL;
    }
    let before = LOADING.load(SeqCst);
    let busy = before != 0 && scheduler::thread_exists(before);
    if busy || LOADING.compare_exchange(before, scheduler::current_tid(), SeqCst, SeqCst).is_err() {
        return EBUSY;
    }
    let result = if find(name).is_some() { EEXIST } else { load_new(name) };
    LOADING.store(0, SeqCst);
    result
}
fn load_new(name: &str) -> i32 {
    // Read once, so that the bytes that were checked are the ones that run.
    match super::read(name) {
        Ok(file) => link_and_start(name, &file, Origin::Shipped),
        Err(_) => reject(name, ENOENT, "file not found"),
    }
}
fn reject(name: &str, code: i32, why: &str) -> i32 {
    crate::serial_println!("Module {}: {}", name, why);
    past(name, "rejected", why);
    code
}
pub(super) fn link_and_start(name: &str, file: &[u8], origin: Origin) -> i32 {
    let source = crate::boot::SOURCE;
    let check = |image: &Image| match image.kernel.as_str() {
        _ if source.is_empty() => Err("the sources of this kernel are unknown".into()),
        "" => Err("the driver does not name the kernel it was built for".into()),
        kernel if kernel != source => Err(format!("was built for kernel {kernel}, this is {source}")),
        _ => Ok(()),
    };
    match super::link(file, origin, check) {
        Ok(image) => {
            start(name, image, origin);
            0
        }
        Err(why) => reject(name, EINVAL, &why),
    }
}

/// Begin to unload. 0 when the module's exit was started, `status` tells what
/// became of it.
pub fn unload(name: &str) -> i32 {
    if !ENABLED.load(SeqCst) {
        return ENOSYS;
    }
    unload_any(name)
}
pub(super) fn unload_any(name: &str) -> i32 {
    let Some(module) = find(name) else { return ENOENT };
    let state = module.state();
    let failed = state == State::Failed;
    if !failed && state != State::Running {
        return EBUSY;
    }
    if !failed && module.image.exit.is_none() {
        return EOPNOTSUPP;
    }
    let swap = module.state.compare_exchange(state as u32, State::Stopping as u32, SeqCst, SeqCst);
    if swap.is_err() {
        return EBUSY;
    }
    // Programs still use it. Nothing has happened yet, so it just goes on.
    let used = module.count(Kind::File) + module.count(Kind::Mapping) != 0;
    if used || !services::thread(if failed { remove_failed } else { exit }, module) {
        module.state.store(state as u32, SeqCst);
        return if used { EBUSY } else { EIO };
    }
    0
}
fn exit(module: usize) {
    let module = unsafe { &*(module as *const Loaded) };
    if let Some(exit) = module.image.exit {
        let exit: extern "C" fn() -> i32 = unsafe { core::mem::transmute(exit) };
        let code = exit();
        if code != 0 {
            return defective(module, format!("anyos_module_exit returned {code}"));
        }
    }
    remove(module);
}
/// It had to release everything before it returned the error.
fn remove_failed(module: usize) {
    remove(unsafe { &*(module as *const Loaded) });
}
fn defective(module: &Loaded, why: String) {
    crate::serial_println!("Module {}: stays loaded, {}", module.name, why);
    module.set(State::Defective, why);
}

fn remove(module: &'static Loaded) {
    // Threads may need a moment to return, and handlers to finish.
    let mut left = String::new();
    for _ in 0..200 {
        left = remains(module);
        if left.is_empty() {
            break;
        }
        services::ak_sleep_us(10_000);
    }
    if !left.is_empty() {
        return defective(module, format!("still in use: {left}"));
    }
    let alone = LOADED.lock().len() == 1 && CHANGES.load(SeqCst) == module.before.changes;
    let leaks = if alone { leaks(module) } else { String::new() };
    if alone {
        // Its devices are quiet again and do not keep the computer awake.
        services::power::forget(&module.before.touched);
    }
    LOADED.lock().retain(|m| !core::ptr::eq(*m, module));
    super::unmap(module.image.base, &module.image.frames);
    host::unloaded(&module.name);
    CHANGES.fetch_add(1, SeqCst);
    let detail = if leaks.is_empty() { leaks } else { format!("not released: {leaks}") };
    crate::serial_println!("Module {}: unloaded{}{}", module.name, if detail.is_empty() { "" } else { ", " }, detail);
    past(&module.name, "unloaded", &detail);
}
fn list(items: impl Iterator<Item = (u64, &'static str)>) -> String {
    let items: Vec<String> = items.filter(|i| i.0 != 0).map(|(n, what)| format!("{n} {what}")).collect();
    items.join(", ")
}
fn remains(module: &Loaded) -> String {
    let used = module.all.load(SeqCst) != 0;
    let uses = module.uses.iter().zip(KINDS).map(|(n, what)| (n.load(SeqCst).into(), what));
    let lines = services::lines_in(module.range());
    // A device that goes on writing to memory would hit pages of others.
    let left = list(uses.chain([(lines, "interrupts"), (masters_left(module) as u64, "devices with DMA switched on")]));
    if used && left.is_empty() { "callbacks".into() } else { left }
}
/// Only known if no other module was there in the meantime.
fn leaks(module: &Loaded) -> String {
    let now = services::held();
    let more = |i: usize| (now[i] - module.before.held[i]).max(0) as u64;
    list(services::HELD.iter().enumerate().map(|(i, &what)| (more(i), what)))
}

/// State, line break, details. None for a name that was never used.
pub fn status(name: &str) -> Option<String> {
    if !ENABLED.load(SeqCst) {
        return None;
    }
    status_any(name)
}
pub(super) fn status_any(name: &str) -> Option<String> {
    if let Some(module) = find(name) {
        let state = STATES[module.state() as usize].1;
        let detail = module.detail.lock().clone();
        return Some(format!("{state}\n{detail}"));
    }
    PAST.lock().iter().find(|p| p.0 == name).map(|p| p.1.clone())
}
