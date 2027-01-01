// SPDX-License-Identifier: MIT
//! Video present networks (VidPN): which picture goes to which output, and in
//! which mode. The system creates one, the driver fills in the modes that it
//! can show, the system picks one of each and commits the network.
//!
//! The driver sees handles and tables of functions. Offsets come from
//! Microsoft's d3dkmdt.h (libdxg, MIT), the order of the functions from the
//! documentation of d3dkmddi.h. No call into the driver happens here, so the
//! lock is never held while the driver runs.
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};

const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const UNSUPPORTED: u32 = 0xc000_00bb;
const NO_MEMORY: u32 = 0xc000_009a;
const EMPTY: u32 = 0x401e_034b;
const NO_MORE: u32 = 0x401e_034c;
const NOT_PINNED: u32 = 0x401e_0307;
const BAD_NETWORK: u32 = 0xc01e_0303;
const BAD_SOURCE: u32 = 0xc01e_0304;
const BAD_TARGET: u32 = 0xc01e_0305;
const BAD_MODES: u32 = 0xc01e_0308;
const KNOWN_MODE: u32 = 0xc01e_0314;
const NO_PATH: u32 = 0xc01e_0327;
const NO_SOURCE: u32 = 0xc01e_0339;
const NO_TARGET: u32 = 0xc01e_0340;
const NO_MODE: u32 = 0xc01e_034a;

/// `D3DDDIFMT_A8R8G8B8`
const ARGB: u32 = 21;
/// Scaling and rotation: not decided, and none
const OPEN: u32 = 254;
const IDENTITY: u32 = 1;
/// More modes than any driver lists. A wrong loop in a driver ends here.
const MOST: usize = 4096;

/// `D3DKMDT_VIDPN_PRESENT_PATH`, 360 bytes
type Path = [u64; 45];
/// Room for a source mode (40 bytes) and for a target mode (72 bytes)
type Mode = [u64; 9];

fn word(data: &[u64], at: usize) -> u32 {
    (data[at / 8] >> (at % 8 * 8)) as u32
}
fn put(data: &mut [u64], at: usize, value: u32) {
    let shift = at % 8 * 8;
    data[at / 8] = data[at / 8] & !(0xffff_ffff << shift) | u64::from(value) << shift;
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Source,
    Target,
}
impl Side {
    fn bytes(self) -> usize {
        match self {
            Self::Source => 40,
            Self::Target => 72,
        }
    }
}

/// Modes for one source or one target. The driver keeps addresses of modes, so
/// each has a place of its own.
struct Modes {
    handle: u64,
    network: u64,
    side: Side,
    number: u32,
    /// Part of the network. Others are new ones that the driver is filling.
    assigned: bool,
    known: Vec<Box<Mode>>,
    /// Created, but not added yet
    fresh: Vec<Box<Mode>>,
    pinned: Option<usize>,
}
struct Network {
    handle: u64,
    path: Box<Path>,
    /// The path is taken out, and the network has none any more.
    empty: bool,
}
struct State {
    networks: Vec<Network>,
    modes: Vec<Modes>,
}
static STATE: Spinlock<State> = Spinlock::new(State { networks: Vec::new(), modes: Vec::new() });
/// Handles are never used twice, so an old one is always recognized.
static NEXT: AtomicU64 = AtomicU64::new(0x5650_0000);

fn number() -> u64 {
    NEXT.fetch_add(16, Ordering::Relaxed)
}
/// The topology of a network is a part of it.
const TOPOLOGY: u64 = 8;

impl State {
    fn network(&mut self, handle: u64) -> Option<&mut Network> {
        self.networks.iter_mut().find(|n| n.handle == handle)
    }
    fn topology(&mut self, handle: u64) -> Option<&mut Network> {
        self.network(handle.wrapping_sub(TOPOLOGY))
    }
    fn modes(&mut self, handle: u64) -> Option<&mut Modes> {
        self.modes.iter_mut().find(|m| m.handle == handle)
    }
    fn assigned(&mut self, network: u64, side: Side) -> Option<&mut Modes> {
        self.modes.iter_mut().find(|m| m.assigned && m.network == network && m.side == side)
    }
    /// The network has this source or target.
    fn check(&mut self, network: u64, side: Side, number: u32) -> u32 {
        let Some(n) = self.network(network) else { return BAD_NETWORK };
        let own = word(&n.path[..], if side == Side::Source { 0 } else { 4 });
        match side {
            _ if own == number => OK,
            Side::Source => BAD_SOURCE,
            Side::Target => BAD_TARGET,
        }
    }
    fn create(&mut self, network: u64, side: Side, number: u32, assigned: bool) -> u64 {
        let handle = self::number();
        let (known, fresh) = (Vec::new(), Vec::new());
        self.modes.push(Modes { handle, network, side, number, assigned, known, fresh, pinned: None });
        handle
    }
}

/// The next signal is the fastest one, to see whether the monitor shows it.
#[cfg(feature = "display-stages-test")]
pub static FASTEST: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// A picture size with the number of the mode
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Choice {
    pub width: u32,
    pub height: u32,
    index: usize,
}

/// A network with one path. It ends with this value.
pub struct VidPn(u64);
impl VidPn {
    pub fn new(source: u32, target: u32) -> Self {
        let mut path = Box::new([0; 45]);
        // First path, everything about it open, graphics, no copy protection
        for (at, value) in [
            (0, source), (4, target), (8, 1), (12, OPEN), (20, OPEN), (64, 1), (68, 1), (332, 1), (336, 1),
        ] {
            put(&mut path[..], at, value);
        }
        let handle = number();
        let mut state = STATE.lock();
        state.networks.push(Network { handle, path, empty: false });
        state.create(handle, Side::Source, source, true);
        state.create(handle, Side::Target, target, true);
        Self(handle)
    }
    pub fn handle(&self) -> u64 {
        self.0
    }
    /// Take the path out, before the driver hears that it is removed.
    pub fn clear(&self) {
        if let Some(network) = STATE.lock().network(self.0) {
            network.empty = true;
        }
    }
    /// Pictures that the driver can take with 32 bits for each point
    pub fn pictures(&self) -> Vec<Choice> {
        let mut state = STATE.lock();
        let Some(modes) = state.assigned(self.0, Side::Source) else { return Vec::new() };
        let all = modes.known.iter().enumerate();
        all.filter(|(_, m)| word(&m[..], 4) == 1 && word(&m[..], 28) == ARGB)
            .map(|(index, m)| Choice { width: word(&m[..], 8), height: word(&m[..], 12), index })
            .filter(|c| c.width > 0 && c.height > 0)
            .collect()
    }
    /// What the driver has entered, for the log: how many signals and pictures, and of the
    /// first pictures kind, size and format
    pub fn offered(&self) -> String {
        let mut state = STATE.lock();
        let signals = state.assigned(self.0, Side::Target).map(|t| t.known.len());
        let Some(all) = state.assigned(self.0, Side::Source) else { return "no list of pictures".into() };
        let first: Vec<_> =
            all.known.iter().take(4).map(|m| [4, 8, 12, 28].map(|at| word(&m[..], at))).collect();
        format!("signals {signals:?}, pictures {}, first {first:?}", all.known.len())
    }
    /// Pictures in a second of the pinned signal. 60 if the driver names none.
    pub fn refresh(&self) -> (u32, u32) {
        let mut state = STATE.lock();
        let signal = state.assigned(self.0, Side::Target).and_then(|t| t.known.get(t.pinned?));
        let refresh = signal.map_or((0, 0), |m| (word(&m[..], 28), word(&m[..], 32)));
        if refresh.0 == 0 || refresh.1 == 0 { (60, 1) } else { refresh }
    }
    /// The pinned signal for the log: whole and visible size, pictures in a second as a
    /// fraction, clock of the points, order of the lines, and how many signals there were
    pub fn signal(&self) -> String {
        let mut state = STATE.lock();
        let Some(all) = state.assigned(self.0, Side::Target) else { return "none".into() };
        let Some(m) = all.pinned.and_then(|i| all.known.get(i)) else { return "none".into() };
        let at = |at: usize| word(&m[..], at);
        format!(
            "{}x{} in {}x{}, {}/{} in a second, {} kHz, order {}, one of {}",
            at(20), at(24), at(12), at(16), at(28), at(32), m[6] / 1000, at(56) & 7, all.known.len()
        )
    }
    /// All signals with the visible size of the pinned one: pictures in a second as a
    /// fraction, clock of the points, order of the lines, and whether the monitor prefers it
    pub fn others(&self) -> String {
        let mut state = STATE.lock();
        let Some(all) = state.assigned(self.0, Side::Target) else { return String::new() };
        let Some(chosen) = all.pinned.and_then(|i| all.known.get(i)) else { return String::new() };
        let size = |m: &Mode| (word(m, 20), word(m, 24));
        let same = all.known.iter().filter(|m| size(m) == size(chosen)).take(40);
        same.map(|m| {
            let at = |at: usize| word(&m[..], at);
            format!(" {}/{} {} kHz order {}{}", at(28), at(32), m[6] / 1000, at(56) & 7, if at(64) & 3 == 1 { " preferred" } else { "" })
        }).collect::<Vec<_>>().join(",")
    }
    /// Choose a picture. A driver may only then tell the signals for it.
    pub fn pin(&self, picture: Choice) -> bool {
        let mut state = STATE.lock();
        let Some(source) = state.assigned(self.0, Side::Source) else { return false };
        if picture.index >= source.known.len() {
            return false;
        }
        source.pinned = Some(picture.index);
        true
    }
    /// The driver has told signals.
    pub fn signals(&self) -> bool {
        STATE.lock().assigned(self.0, Side::Target).is_some_and(|t| !t.known.is_empty())
    }
    /// Choose a signal for the picture, and show it as it is: whole pictures, and as close to
    /// 60 in a second as there are. Every monitor shows that one. A driver also lists faster
    /// ones, and nobody would see that a monitor stays dark with them.
    pub fn pin_signal(&self, picture: Choice) -> bool {
        let mut state = STATE.lock();
        let Some(target) = state.assigned(self.0, Side::Target) else { return false };
        // The visible size counts. Some drivers give only the whole one.
        let size = |m: &Mode| match (word(m, 20), word(m, 24)) {
            (0, _) | (_, 0) => (word(m, 12), word(m, 16)),
            size => size,
        };
        let best = target.known.iter().enumerate().max_by_key(|(i, m)| {
            let same = size(m) == (picture.width, picture.height);
            // D3DDDI_VIDEO_SIGNAL_SCANLINE_ORDERING: 2 and 3 are half pictures.
            let whole = word(&m[..], 56) & 7 < 2;
            let speed = u64::from(word(&m[..], 28)) * 1000 / u64::from(word(&m[..], 32).max(1));
            #[cfg(feature = "display-stages-test")]
            let speed = if FASTEST.load(Ordering::Acquire) { 60_000 + u64::MAX / 2 - speed } else { speed };
            (same, whole, core::cmp::Reverse(speed.abs_diff(60_000)), word(&m[..], 64) & 3 == 1, core::cmp::Reverse(*i))
        });
        let Some((best, _)) = best else { return false };
        target.pinned = Some(best);
        let Some(network) = state.network(self.0) else { return false };
        put(&mut network.path[..], 12, IDENTITY);
        put(&mut network.path[..], 20, IDENTITY);
        true
    }
}
impl Drop for VidPn {
    fn drop(&mut self) {
        let mut state = STATE.lock();
        state.networks.retain(|n| n.handle != self.0);
        state.modes.retain(|m| m.network != self.0);
    }
}

/// The size that fits a monitor point for point: its first detailed timing with whole
/// pictures, from the first block that it says about itself (EDID)
pub fn natural(block: &[u8]) -> Option<(u32, u32)> {
    block.get(54..126)?.chunks_exact(18).find_map(|timing| {
        let long = |low: usize, high: usize| u32::from(timing[low]) | u32::from(timing[high] >> 4) << 8;
        let (width, height) = (long(2, 4), long(5, 7));
        // Without a clock this is a text and no timing.
        let clock = (timing[0], timing[1]) != (0, 0);
        (clock && timing[17] & 0x80 == 0 && width != 0 && height != 0).then_some((width, height))
    })
}

/// The picture closest to a wanted size: the same, else the largest that is
/// not larger, else the smallest.
pub fn choose(all: &[Choice], width: u32, height: u32) -> Option<Choice> {
    let area = |c: &Choice| u64::from(c.width) * u64::from(c.height);
    let fits = all.iter().filter(|c| c.width <= width && c.height <= height);
    fits.max_by_key(|c| area(c)).or_else(|| all.iter().min_by_key(|c| area(c))).copied()
}

// What the driver calls. A missing place for an answer is an error of the
// driver and must not stop the kernel.

unsafe fn answer<T>(out: *mut T, value: T) -> u32 {
    if out.is_null() {
        return INVALID;
    }
    out.write(value);
    OK
}

/// What the driver was refused since the last look, for the log: how often, and the last answer
static REFUSED: AtomicU64 = AtomicU64::new(0);
/// Lists of signals that drivers have begun and handed over since the last look
static BEGUN: AtomicU64 = AtomicU64::new(0);
static HANDED_OVER: AtomicU64 = AtomicU64::new(0);
pub fn lists() -> (u64, u64) {
    (BEGUN.swap(0, Ordering::Relaxed), HANDED_OVER.swap(0, Ordering::Relaxed))
}
pub fn refusals() -> (u64, u32) {
    let all = REFUSED.swap(0, Ordering::Relaxed);
    (all >> 32, all as u32)
}
fn refuse(status: u32) -> u32 {
    if (status as i32) < 0 {
        let count = (REFUSED.load(Ordering::Relaxed) >> 32) + 1;
        REFUSED.store(count << 32 | u64::from(status), Ordering::Relaxed);
    }
    status
}

/// `DxgkCbQueryVidPnInterface`
pub unsafe extern "win64" fn query(network: u64, version: u32, out: *mut *const Interface) -> u32 {
    if STATE.lock().network(network).is_none() {
        return BAD_NETWORK;
    }
    if version != 1 { refuse(UNSUPPORTED) } else { answer(out, &INTERFACE) }
}

/// `DXGK_VIDPN_INTERFACE`: a version, then ten functions
#[repr(C)]
pub struct Interface {
    version: u32,
    functions: [Function; 10],
}
#[derive(Clone, Copy)]
#[repr(transparent)]
struct Function(*const ());
unsafe impl Sync for Function {}
unsafe impl Send for Function {}
unsafe impl Sync for Interface {}

static INTERFACE: Interface = Interface {
    version: 1,
    functions: [
        Function(topology as *const ()),
        Function(acquire_source as *const ()),
        Function(release_modes as *const ()),
        Function(create_source as *const ()),
        Function(assign_source as *const ()),
        Function(assign_samples as *const ()),
        Function(acquire_target as *const ()),
        Function(release_modes as *const ()),
        Function(create_target as *const ()),
        Function(assign_target as *const ()),
    ],
};
static PATHS: [Function; 12] = [
    Function(count_paths as *const ()),
    Function(count_from_source as *const ()),
    Function(target_of_source as *const ()),
    Function(source_of_target as *const ()),
    Function(acquire_path as *const ()),
    Function(first_path as *const ()),
    Function(next_path as *const ()),
    Function(support as *const ()),
    Function(release_path as *const ()),
    // The system alone decides which outputs are used.
    Function(refused as *const ()),
    Function(refused as *const ()),
    Function(refused as *const ()),
];
/// The tables for source and target modes have the same order.
static MODES: [Function; 8] = [
    Function(count_modes as *const ()),
    Function(first_mode as *const ()),
    Function(next_mode as *const ()),
    Function(pinned_mode as *const ()),
    Function(release_mode as *const ()),
    Function(create_mode as *const ()),
    Function(add_mode as *const ()),
    Function(pin_mode as *const ()),
];

extern "win64" fn refused() -> u32 {
    refuse(UNSUPPORTED)
}
unsafe extern "win64" fn topology(network: u64, out: *mut u64, table: *mut *const Function) -> u32 {
    if STATE.lock().network(network).is_none() {
        return BAD_NETWORK;
    }
    match answer(table, PATHS.as_ptr()) {
        OK => answer(out, network + TOPOLOGY),
        bad => bad,
    }
}

unsafe fn acquire(network: u64, side: Side, number: u32, out: *mut u64, table: *mut *const Function) -> u32 {
    let mut state = STATE.lock();
    let status = state.check(network, side, number);
    if status != OK {
        return status;
    }
    let Some(handle) = state.assigned(network, side).map(|m| m.handle) else { return BAD_MODES };
    match answer(table, MODES.as_ptr()) {
        OK => answer(out, handle),
        bad => bad,
    }
}
unsafe extern "win64" fn acquire_source(n: u64, number: u32, out: *mut u64, table: *mut *const Function) -> u32 {
    acquire(n, Side::Source, number, out, table)
}
unsafe extern "win64" fn acquire_target(n: u64, number: u32, out: *mut u64, table: *mut *const Function) -> u32 {
    acquire(n, Side::Target, number, out, table)
}
unsafe fn create(network: u64, side: Side, number: u32, out: *mut u64, table: *mut *const Function) -> u32 {
    let mut state = STATE.lock();
    let status = state.check(network, side, number);
    if status != OK {
        return status;
    }
    if out.is_null() || table.is_null() {
        return INVALID;
    }
    if state.modes.iter().filter(|m| m.network == network).count() >= 64 {
        return NO_MEMORY;
    }
    table.write(MODES.as_ptr());
    out.write(state.create(network, side, number, false));
    OK
}
unsafe extern "win64" fn create_source(n: u64, number: u32, out: *mut u64, table: *mut *const Function) -> u32 {
    create(n, Side::Source, number, out, table)
}
unsafe extern "win64" fn create_target(n: u64, number: u32, out: *mut u64, table: *mut *const Function) -> u32 {
    BEGUN.fetch_add(1, Ordering::Relaxed);
    create(n, Side::Target, number, out, table)
}
/// Modes of the network stay. New ones that were not assigned end.
extern "win64" fn release_modes(network: u64, handle: u64) -> u32 {
    let mut state = STATE.lock();
    let Some(i) = state.modes.iter().position(|m| m.handle == handle && m.network == network) else {
        return BAD_MODES;
    };
    if !state.modes[i].assigned {
        state.modes.swap_remove(i);
    }
    OK
}
fn assign(network: u64, side: Side, number: u32, handle: u64) -> u32 {
    let mut state = STATE.lock();
    let status = state.check(network, side, number);
    if status != OK {
        return status;
    }
    let new = |m: &&mut Modes| m.network == network && m.side == side && m.number == number && !m.assigned;
    if state.modes(handle).filter(new).is_none() {
        return BAD_MODES;
    }
    state.modes.retain(|m| !(m.assigned && m.network == network && m.side == side));
    if let Some(modes) = state.modes(handle) {
        modes.assigned = true;
        modes.fresh.clear();
    }
    OK
}
extern "win64" fn assign_source(network: u64, number: u32, handle: u64) -> u32 {
    refuse(assign(network, Side::Source, number, handle))
}
extern "win64" fn assign_target(network: u64, number: u32, handle: u64) -> u32 {
    HANDED_OVER.fetch_add(1, Ordering::Relaxed);
    refuse(assign(network, Side::Target, number, handle))
}
/// Smoothing by the output is not used.
extern "win64" fn assign_samples(network: u64, number: u32, _count: u64, _methods: u64) -> u32 {
    refuse(STATE.lock().check(network, Side::Source, number))
}

/// Look at the one path of a topology
fn path<T>(topology: u64, f: impl FnOnce(&mut Path) -> T) -> Result<T, u32> {
    let mut state = STATE.lock();
    let network = state.topology(topology).ok_or(BAD_NETWORK)?;
    if network.empty { Err(NO_PATH) } else { Ok(f(&mut network.path)) }
}
unsafe fn give<T>(value: Result<T, u32>, out: *mut T) -> u32 {
    match value {
        Ok(value) => answer(out, value),
        Err(status) => refuse(status),
    }
}
unsafe extern "win64" fn count_paths(t: u64, out: *mut u64) -> u32 {
    give(path(t, |_| 1).or_else(|why| if why == NO_PATH { Ok(0) } else { Err(why) }), out)
}
unsafe extern "win64" fn count_from_source(t: u64, source: u32, out: *mut u64) -> u32 {
    let own = path(t, |p| word(p, 0));
    give(own.and_then(|n| if n == source { Ok(1) } else { Err(NO_SOURCE) }), out)
}
unsafe extern "win64" fn target_of_source(t: u64, source: u32, index: u64, out: *mut u32) -> u32 {
    let ends = path(t, |p| (word(p, 0), word(p, 4)));
    give(
        ends.and_then(|(from, to)| match index {
            _ if from != source => Err(NO_SOURCE),
            0 => Ok(to),
            _ => Err(INVALID),
        }),
        out,
    )
}
unsafe extern "win64" fn source_of_target(t: u64, target: u32, out: *mut u32) -> u32 {
    let ends = path(t, |p| (word(p, 0), word(p, 4)));
    give(ends.and_then(|(from, to)| if to == target { Ok(from) } else { Err(NO_TARGET) }), out)
}
unsafe extern "win64" fn acquire_path(t: u64, source: u32, target: u32, out: *mut *const Path) -> u32 {
    let own = path(t, |p| (word(p, 0) == source && word(p, 4) == target).then_some(p as *const Path));
    give(own.and_then(|p| p.ok_or(NO_PATH)), out)
}
unsafe extern "win64" fn first_path(t: u64, out: *mut *const Path) -> u32 {
    match path(t, |p| p as *const Path) {
        Err(NO_PATH) => if answer(out, core::ptr::null()) == OK { EMPTY } else { INVALID },
        first => give(first, out),
    }
}
unsafe extern "win64" fn next_path(t: u64, now: *const Path, out: *mut *const Path) -> u32 {
    let known = path(t, |p| p as *const Path == now);
    let status = give(known.and_then(|k| if k { Ok(core::ptr::null()) } else { Err(INVALID) }), out);
    if status == OK { NO_MORE } else { status }
}
/// The driver tells which scalings and rotations it can do.
unsafe extern "win64" fn support(t: u64, new: *const Path) -> u32 {
    if new.is_null() {
        return INVALID;
    }
    let new = new.read_unaligned();
    let known = path(t, |p| {
        let same = word(p, 0) == word(&new, 0) && word(p, 4) == word(&new, 4);
        if same {
            for at in [16, 24, 332] {
                put(p, at, word(&new, at));
            }
        }
        same
    });
    match known {
        Ok(true) => OK,
        Ok(false) => NO_PATH,
        Err(status) => status,
    }
}
extern "win64" fn release_path(t: u64, now: *const Path) -> u32 {
    match path(t, |p| p as *const Path == now) {
        Ok(true) => OK,
        Ok(false) => INVALID,
        Err(status) => status,
    }
}

fn modes<T>(handle: u64, f: impl FnOnce(&mut Modes) -> Result<T, u32>) -> Result<T, u32> {
    STATE.lock().modes(handle).ok_or(BAD_MODES).and_then(f)
}
unsafe extern "win64" fn count_modes(h: u64, out: *mut u64) -> u32 {
    give(modes(h, |m| Ok(m.known.len() as u64)), out)
}
/// An answer without a mode is no failure. The driver looks for a null.
unsafe fn mode(found: Result<*const Mode, u32>, none: u32, out: *mut *const Mode) -> u32 {
    let missing = found == Ok(core::ptr::null());
    match give(found, out) {
        OK if missing => none,
        status => status,
    }
}
fn place(modes: &Modes, i: usize) -> *const Mode {
    modes.known.get(i).map_or(core::ptr::null(), |m| &**m as *const Mode)
}
unsafe extern "win64" fn first_mode(h: u64, out: *mut *const Mode) -> u32 {
    mode(modes(h, |m| Ok(place(m, 0))), EMPTY, out)
}
unsafe extern "win64" fn next_mode(h: u64, now: *const Mode, out: *mut *const Mode) -> u32 {
    let next = modes(h, |m| {
        let i = m.known.iter().position(|k| core::ptr::eq(&**k, now)).ok_or(INVALID)?;
        Ok(place(m, i + 1))
    });
    mode(next, NO_MORE, out)
}
unsafe extern "win64" fn pinned_mode(h: u64, out: *mut *const Mode) -> u32 {
    mode(modes(h, |m| Ok(m.pinned.map_or(core::ptr::null(), |i| place(m, i)))), NOT_PINNED, out)
}
extern "win64" fn release_mode(h: u64, now: *const Mode) -> u32 {
    let done = modes(h, |m| {
        if let Some(i) = m.fresh.iter().position(|k| core::ptr::eq(&**k, now)) {
            m.fresh.swap_remove(i);
            return Ok(());
        }
        m.known.iter().any(|k| core::ptr::eq(&**k, now)).then_some(()).ok_or(INVALID)
    });
    done.err().unwrap_or(OK)
}
unsafe extern "win64" fn create_mode(h: u64, out: *mut *const Mode) -> u32 {
    if out.is_null() {
        return INVALID;
    }
    let new = modes(h, |m| {
        if m.assigned {
            return Err(INVALID);
        }
        if m.known.len() + m.fresh.len() >= MOST {
            return Err(NO_MEMORY);
        }
        let mut mode = Box::new([0; 9]);
        put(&mut mode[..], 0, (m.known.len() + m.fresh.len()) as u32);
        let place = &*mode as *const Mode;
        m.fresh.push(mode);
        Ok(place)
    });
    give(new, out)
}
extern "win64" fn add_mode(h: u64, new: *const Mode) -> u32 {
    let done = modes(h, |m| {
        let i = m.fresh.iter().position(|k| core::ptr::eq(&**k, new)).ok_or(INVALID)?;
        // The same but for its number. The driver keeps it and gives it back.
        let words = m.side.bytes() / 8;
        let same = |k: &Box<Mode>| k[0] >> 32 == m.fresh[i][0] >> 32 && k[1..words] == m.fresh[i][1..words];
        if m.known.iter().any(same) {
            return Err(KNOWN_MODE);
        }
        let mode = m.fresh.swap_remove(i);
        m.known.push(mode);
        Ok(())
    });
    done.err().unwrap_or(OK)
}
extern "win64" fn pin_mode(h: u64, id: u32) -> u32 {
    let done = modes(h, |m| {
        m.pinned = Some(m.known.iter().position(|k| word(&k[..], 0) == id).ok_or(NO_MODE)?);
        Ok(())
    });
    done.err().unwrap_or(OK)
}
