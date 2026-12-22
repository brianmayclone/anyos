//! Which modules are loaded, what still points into them, and loading and
//! unloading while the system runs. The latter is for driver development: it
//! exists only in a virtual machine whose host asked for it.
use super::{services, window};
use crate::{
    drivers::pci,
    memory::address::PhysAddr,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

const EIO: i32 = -5;
const ENOENT: i32 = -2;
const EBUSY: i32 = -16;
const EEXIST: i32 = -17;
const EINVAL: i32 = -22;
const ENOSYS: i32 = -38;
const EOPNOTSUPP: i32 = -95;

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
    let on = |d: &pci::PciDevice| {
        pci::config_access(d.bus, d.device, d.function, 4, 2, None).is_some_and(|c| c != 0xffff && c & 4 != 0)
    };
    pci::devices().iter().filter(|d| on(d)).map(|d| (d.bus, d.device, d.function)).filter(|&at| services::power::touched(at)).collect()
}

pub(super) fn valid(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Enter the linked image into the list and run its init in a thread.
pub(super) fn start(name: &str, image: Image) {
    let before = Before { masters: masters(), touched: services::power::all_touched(), held: services::held(), changes: CHANGES.fetch_add(1, SeqCst) + 1 };
    let module: &'static Loaded = Box::leak(Box::new(Loaded {
        name: name.into(),
        image,
        state: AtomicU32::new(State::Starting as u32),
        all: AtomicU32::new(0),
        uses: [const { AtomicU32::new(0) }; KINDS.len()],
        detail: Spinlock::new(String::new()),
        before,
    }));
    PAST.lock().retain(|p| p.0 != name);
    LOADED.lock().push(module);
    if !services::thread(init, module) {
        crate::serial_println!("Module: no thread");
        module.set(State::Failed, "no thread".into());
    }
}
fn init(module: usize) {
    // SAFETY: entries are never freed.
    let module = unsafe { &*(module as *const Loaded) };
    let init: extern "C" fn() -> i32 = unsafe { core::mem::transmute(module.image.init) };
    let result = init();
    crate::serial_println!("Module: started, result {}", result);
    match result {
        0 => module.set(State::Running, String::new()),
        code => module.set(State::Failed, format!("anyos_module_init returned {code}")),
    }
}

// ---- driver development ----

/// Runs before the first process exists.
pub(super) fn prepare() -> bool {
    let on = host_asked() && window::prepare();
    if on {
        crate::serial_println!("Module: driver development is on, drivers can be loaded at any time");
        ENABLED.store(true, SeqCst);
    }
    on
}

/// The host of a virtual machine passes the file `opt/org.anyos/driver-development`
/// with "1". Software in the guest cannot do that, and there is no such host on
/// real hardware.
fn host_asked() -> bool {
    use crate::arch::x86::port::{inb, outw};
    const NAME: &[u8] = b"opt/org.anyos/driver-development";
    const DIRECTORY: u16 = 0x19;
    if core::arch::x86_64::__cpuid(1).ecx >> 31 == 0 {
        return false;
    }
    fn read<const N: usize>() -> [u8; N] {
        core::array::from_fn(|_| unsafe { inb(0x511) })
    }
    let select = |item| unsafe { outw(0x510, item) };
    select(0);
    if &read::<4>() != b"QEMU" {
        return false;
    }
    select(DIRECTORY);
    let files = u32::from_be_bytes(read());
    for _ in 0..files.min(4096) {
        let entry: [u8; 64] = read();
        let name = entry[8..].split(|&b| b == 0).next().unwrap_or(&[]);
        if name == NAME && entry[..4] != [0; 4] {
            select(u16::from_be_bytes([entry[4], entry[5]]));
            return read::<1>() == *b"1";
        }
    }
    false
}

fn find(name: &str) -> Option<&'static Loaded> {
    LOADED.lock().iter().copied().find(|m| m.name == name)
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
    let reject = |code, why: &str| {
        crate::serial_println!("Module {}: {}", name, why);
        past(name, "rejected", why);
        code
    };
    // Read once, so that the bytes that were checked are the ones that run.
    let Ok(file) = super::read(name) else { return reject(ENOENT, "file not found") };
    let source = crate::boot::SOURCE;
    let check = |image: &Image| match image.kernel.as_str() {
        _ if source.is_empty() => Err("the sources of this kernel are unknown".into()),
        "" => Err("the driver does not name the kernel it was built for".into()),
        kernel if kernel != source => Err(format!("built for kernel {kernel}, this is {source}")),
        _ => Ok(()),
    };
    match super::link(&file, check) {
        Ok(image) => {
            start(name, image);
            0
        }
        Err(why) => reject(EINVAL, &why),
    }
}

/// Begin to unload. 0 when the module's exit was started, `status` tells what
/// became of it.
pub fn unload(name: &str) -> i32 {
    if !ENABLED.load(SeqCst) {
        return ENOSYS;
    }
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
    let masters = masters().into_iter().filter(|at| !module.before.masters.contains(at));
    let left = list(uses.chain([(lines, "interrupts"), (masters.count() as u64, "devices with DMA switched on")]));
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
    if let Some(module) = find(name) {
        let state = STATES[module.state() as usize].1;
        let detail = module.detail.lock().clone();
        return Some(format!("{state}\n{detail}"));
    }
    PAST.lock().iter().find(|p| p.0 == name).map(|p| p.1.clone())
}
