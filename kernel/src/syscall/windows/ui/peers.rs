//! Windows of other processes.
//!
//! Every process keeps its own windows and message queues. This module lets
//! the programs of one user in one session see each other's windows and send
//! messages to them. A message crosses as numbers plus at most one copied
//! buffer. No pointer of one process is ever used in another.

use super::*;
use core::sync::atomic::{AtomicU32, AtomicU64};

pub(in crate::syscall::windows) const PEERS: u32 = 0x0317;
const QUERY: u32 = 0;
const SEND: u32 = 1;
const TAKE: u32 = 2;
const REPLY: u32 = 3;
const RESULT: u32 = 4;
const CANCEL: u32 = 5;
const EMBED: u32 = 6;
const CONTAINER: u32 = 7;
const LENT: u32 = 8;

/// Messages waiting for one thread, as USER32 limits its posted messages.
const THREAD_LIMIT: usize = 1024;
/// Largest buffer that travels with WM_COPYDATA or a window text.
const DATA_LIMIT: usize = 4 << 20;
/// Bytes of all buffers in transit.
const TOTAL_LIMIT: usize = 32 << 20;

const POSTED: u32 = 1;

#[derive(Clone, Copy, PartialEq)]
enum State {
    Waiting,
    Running,
    Done,
}

struct Mail {
    ticket: u64,
    /// Zero for a posted message and for a sender that stopped waiting.
    sender: u32,
    target: u32,
    /// Address spaces of the sender and the receiver.
    processes: [u64; 2],
    header: Header,
    data: Vec<u8>,
    state: State,
}

/// Shared with `win32/peers.h`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Header {
    ticket: u64,
    hwnd: u64,
    w: u64,
    l: u64,
    result: u64,
    message: u32,
    wide: u32,
    flags: u32,
    size: u32,
}
crate::syscall::record::record!(Header, 56;
    ticket, hwnd, w, l, result, message, wide, flags, size);
const HEADER: usize = core::mem::size_of::<Header>();

/// Shared with `win32/peers.h`. Rectangles are x, y, width and height.
#[repr(C)]
struct Info {
    parent: u64,
    pid: u32,
    tid: u32,
    style: u32,
    extended: u32,
    window: [i32; 4],
    client: [i32; 4],
    visible: u32,
    child: u32,
    dpi_context: u64,
    class: [u16; 256],
}
crate::syscall::record::record!(Info, 584;
    parent, pid, tid, style, extended, window, client, visible, child, dpi_context, class);

static MAIL: Spinlock<Vec<Mail>> = Spinlock::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);
/// Lets the message loop skip the lock while no mail is in transit.
static IN_TRANSIT: AtomicU32 = AtomicU32::new(0);

fn bytes_of<T: crate::syscall::record::Record>(value: &T) -> &[u8] {
    crate::syscall::record::bytes(core::slice::from_ref(value))
}

/// JOB_OBJECT_UILIMIT_HANDLES. Other members of the job are refused too.
/// Asks the scheduler, so it must run before the process table is locked.
fn confined() -> bool {
    restrict::job_forbids(crate::task::restriction::JOB_HANDLES)
}

/// The process that owns a window, if the caller may address it.
fn owner<'a>(table: &'a [WxeProcessState], pd: u64, hwnd: u64) -> Option<&'a WxeProcessState> {
    other(table, pd, 0, |p| root(&p.ui, hwnd).is_some())
}

/// The same for looking at a window and for messages to it, which includes
/// windows without a surface. An approved installation also reaches the windows
/// of the account that has asked for it: setup programs ask the one that started
/// them to open the program without their rights. Never the other way.
/// `asker` is `scheduler::current_asker`, taken before the table is locked.
fn reached<'a>(table: &'a [WxeProcessState], pd: u64, hwnd: u64, asker: u16) -> Option<&'a WxeProcessState> {
    other(table, pd, asker, |p| root(&p.ui, hwnd).is_some() || helper(&p.helper_windows, hwnd).is_some())
}

fn other<'a>(
    table: &'a [WxeProcessState], pd: u64, asker: u16, holds: impl Fn(&WxeProcessState) -> bool,
) -> Option<&'a WxeProcessState> {
    let caller = table.iter().find(|p| p.pd == pd)?;
    let (_, uid) = caller.identity?;
    table.iter().find(|p| {
        p.pd != pd && p.session == caller.session && p.identity.is_some_and(|(_, user)| same_side(user, uid, asker))
            && holds(p)
    })
}

pub(crate) fn same_side(user: u16, uid: u16, asker: u16) -> bool {
    user == uid || asker != 0 && user == asker
}

/// True for a live window of another process of the same user and session.
pub(super) fn is_foreign(pd: u64, hwnd: u64) -> bool {
    hwnd != 0 && !confined() && owner(&WXE_PROCESSES.lock(), pd, hwnd).is_some()
}

/// Live top-level window that is `hwnd` or contains it. Helper windows have
/// no surface and are not among them.
pub(super) fn root(d: &Desktop, hwnd: u64) -> Option<&WindowState> {
    d.windows.iter().find(|w| {
        !w.close_sent && w.quit.is_none() && w.host != 0
            && (w.shm as u64 == hwnd
                || hwnd.wrapping_sub(w.control_base as u64) < CONTROL_LIMIT as u64)
    })
}

fn peek<const N: usize>(shm: u32, offset: usize) -> Option<[u8; N]> {
    let mut out = [0; N];
    shm::peek(shm, offset, &mut out).then_some(out)
}

fn word(shm: u32, offset: usize) -> Option<u32> {
    peek(shm, offset).map(u32::from_le_bytes)
}

fn child_info(process: &WxeProcessState, hwnd: u64) -> Option<ChildClass> {
    process.ui.children.iter().find(|c| c.hwnd as u64 == hwnd).copied()
}

/// Rectangle of a child relative to the client area of its top-level window.
fn child_rect(window: &WindowState, child: Option<&ChildClass>, hwnd: u64) -> Option<[i32; 4]> {
    let index = (hwnd as u32).checked_sub(window.control_base)?;
    let packed = peek(window.shm, Surface::child_rect_offset(index)).map(u64::from_le_bytes)?;
    // An unpublished rectangle still has the size of a registered child.
    Surface::unpack_rect(packed)
        .or_else(|| child.map(|c| [0, 0, c.bounds[2] as u32, c.bounds[3] as u32]))
        .map(|r| r.map(|v| v as i32))
}

fn position(window: &WindowState) -> Option<(i32, i32)> {
    let value = peek(window.shm, core::mem::offset_of!(Surface, window_position)).map(u64::from_le_bytes)?;
    Some(if window.fullscreen { (0, 0) } else { (value as i32, (value >> 32) as i32) })
}

/// Whether a child is visible and enabled. The desktop draws its own controls,
/// so only the window host knows that about them. Call outside the lock of the
/// process table.
fn child_state(window: &WindowState, child: Option<&ChildClass>, hwnd: u64) -> Option<(bool, bool)> {
    if let Some(child) = child {
        return Some((child.visible, child.creation[6] as u32 & WS_DISABLED == 0));
    }
    let index = (hwnd as u32).checked_sub(window.control_base).filter(|i| *i < CONTROL_LIMIT)?;
    let [state] = peek(window.shm, Surface::child_state_offset(index))?;
    Surface::unpack_state(state)
}

/// True for a lent child and the windows inside it, see `embed`.
fn on_loan(process: &WxeProcessState, window: &WindowState, hwnd: u64) -> bool {
    let mut up = hwnd;
    for _ in 0..CONTROL_LIMIT {
        if window.lent == 0 || up == window.lent {
            return window.lent != 0;
        }
        let Some(child) = child_info(process, up) else { break };
        up = child.creation[3];
    }
    false
}

/// Any live window by handle, for relations that were checked before. The
/// last value is the window of another process that contains it.
fn find(hwnd: u64) -> Option<(WindowState, Option<ChildClass>, u64)> {
    let table = WXE_PROCESSES.lock();
    table.iter().find_map(|p| {
        let window = *root(&p.ui, hwnd)?;
        let inside = window.lent == 0 || on_loan(p, &window, hwnd);
        Some((window, child_info(p, hwnd), if inside { window.embedded } else { 0 }))
    })
}

/// Whether the top-level window behind a handle is shown, its native host and
/// its own owner.
pub(super) fn owner_step(hwnd: u64) -> Option<(bool, u32, u64)> {
    let (window, ..) = if hwnd == 0 { return None } else { find(hwnd)? };
    let style = word(window.shm, core::mem::offset_of!(Surface, window_style))?;
    Some((style & WS_VISIBLE != 0, window.host, window.creation[3]))
}

/// Native host of the top-level window behind a handle, or zero.
pub(super) fn host(hwnd: u64) -> u32 {
    if hwnd == 0 { 0 } else { find(hwnd).map_or(0, |(window, ..)| window.host) }
}

/// Screen position of a window's client area. Embedded windows add up.
pub(super) fn client_origin(mut hwnd: u64) -> (i32, i32) {
    let mut sum = (0i32, 0i32);
    for _ in 0..NESTING {
        if hwnd == 0 {
            break;
        }
        let Some((window, child, outside)) = find(hwnd) else { break };
        // A lent child is placed in the containing window directly.
        let loan = window.lent != 0 && outside != 0;
        let Some((x, y)) = (if loan { Some((0, 0)) } else { position(&window) }) else { break };
        let frame = if window.fullscreen || loan { Frame::default() } else { window.frame };
        sum.0 = sum.0.wrapping_add(x).wrapping_add(frame.side as i32);
        sum.1 = sum.1.wrapping_add(y).wrapping_add(frame.top as i32);
        if hwnd != window.shm as u64 {
            if let Some([left, top, ..]) = child_rect(&window, child.as_ref(), hwnd) {
                sum.0 = sum.0.wrapping_add(left);
                sum.1 = sum.1.wrapping_add(top);
            }
        }
        hwnd = outside;
    }
    sum
}

/// Longest chain of windows of different processes inside each other.
const NESTING: usize = 8;
const WS_DISABLED: u32 = 0x0800_0000;

/// Place a top-level window inside a window of another process, or release it
/// with a zero parent. A child of a hidden window can also move into another
/// top-level window of its own process. Either side may ask: a program can also take in the
/// window of a process it started. Returns the previous parent or the desktop.
fn embed(pd: u64, hwnd: u64, parent: u64) -> Result<u64, u32> {
    let tid = scheduler::current_tid();
    let found = find(hwnd);
    let shown = found.as_ref().and_then(|(w, ..)| word(w.shm, core::mem::offset_of!(Surface, window_style)))
        .is_some_and(|style| style & WS_VISIBLE != 0);
    // A control drawn by the desktop, such as a drop-down list.
    let native = found.as_ref().is_some_and(|(w, child, _)| {
        hwnd != w.shm as u64 && child.is_none() && child_state(w, None, hwnd).is_some()
    });
    let mut table = WXE_PROCESSES.lock();
    // The process that holds a window, as far as the caller may address it.
    let holder = |h: u64| {
        let own = table.iter().find(|p| p.pd == pd && root(&p.ui, h).is_some());
        own.or_else(|| owner(&table, pd, h)).map(|p| p.pd)
    };
    let target = holder(hwnd).ok_or(1400u32)?;
    let own = table.iter().find(|p| p.pd == target).and_then(|p| root(&p.ui, hwnd)).ok_or(1400u32)?.shm;
    if parent != 0 {
        if holder(parent).ok_or(1400u32)? == target && hwnd == own as u64 {
            return Err(50); // Relations inside a process stay with the process.
        }
        let mut above = parent;
        for depth in 0.. {
            let Some(window) = table.iter().find_map(|p| root(&p.ui, above)) else { break };
            if window.shm == own || depth == NESTING {
                return Err(87);
            }
            above = window.embedded;
        }
    }
    let process = table.iter_mut().find(|p| p.pd == target).ok_or(1400u32)?;
    let child = child_info(process, hwnd);
    if hwnd != own as u64 && child.is_none() && (!native || target != pd) {
        return Err(50); // Only its own program moves a control of the desktop.
    }
    let window = process.ui.windows.iter_mut()
        .find(|w| w.shm == own && (target != pd || w.owner == tid) && !w.close_sent && w.quit.is_none())
        .ok_or(1400u32)?;
    if hwnd != own as u64 {
        // All children share the native host of their top-level window. While
        // that window is hidden, its host can show one child elsewhere. The
        // child may come back at any time, also after the window was shown.
        if (shown && parent != 0) || (window.embedded != 0 && window.lent != hwnd) || (parent == 0 && target != pd) {
            return Err(50);
        }
        let before = if window.lent == 0 { child.map_or(own as u64, |c| c.creation[3]) } else { window.embedded };
        window.lent = if parent != 0 { hwnd } else { 0 };
        window.embedded = parent;
        let lent = window.lent as u32;
        drop(table);
        shm::poke(own, core::mem::offset_of!(Surface, lent), lent);
        shm::poke(own, core::mem::offset_of!(Surface, embedded), (parent != 0) as u32);
        return Ok(before);
    }
    if window.lent != 0 {
        return Err(50);
    }
    let before = core::mem::replace(&mut window.embedded, parent);
    if parent != 0 {
        // A child has no system frame. Its client area fills the window.
        window.frame = Frame::default();
    }
    drop(table);
    shm::poke(hwnd as u32, core::mem::offset_of!(Surface, embedded), (parent != 0) as u32);
    Ok(if before == 0 { 1 } else { before })
}

/// Foreign containing window of one of the caller's own windows.
fn container(pd: u64, hwnd: u64) -> u64 {
    let table = WXE_PROCESSES.lock();
    table.iter().find(|p| p.pd == pd)
        .and_then(|p| p.ui.windows.iter().find(|w| if w.lent != 0 { w.lent } else { w.shm as u64 } == hwnd))
        .map_or(0, |w| w.embedded)
}

/// The child that the caller's hidden top-level window shows elsewhere.
fn lent(pd: u64, hwnd: u64) -> u64 {
    let table = WXE_PROCESSES.lock();
    table.iter().find(|p| p.pd == pd)
        .and_then(|p| p.ui.windows.iter().find(|w| w.shm as u64 == hwnd))
        .map_or(0, |w| w.lent)
}

/// What the compositor needs to place an embedded window.
#[repr(C)]
#[derive(Default)]
struct Placement {
    /// Native host of the containing window. Zero hides the embedded one.
    parent_host: u32,
    /// The containing area relative to that host's client area.
    area: [i32; 4],
    area_scale: u32,
    /// Position inside the containing area.
    at: [i32; 2],
    scale: u32,
    /// Zero for a disabled window: the mouse reaches the one below.
    input: u32,
}
crate::syscall::record::record!(Placement, 40;
    parent_host, area, area_scale, at, scale, input);

/// Whether a child of a top-level window and all windows around it are shown.
fn child_on_page(window: &WindowState, child: Option<&ChildClass>, hwnd: u64) -> bool {
    let index = (hwnd as u32).wrapping_sub(window.control_base);
    child.is_none_or(|c| c.visible)
        && peek(window.shm, Surface::child_state_offset(index)).is_some_and(|[state]| Surface::unpack_shown(state))
}

/// Placement and paint delivery must agree on the destination of a loan.
/// Call outside the process table lock.
pub(super) fn visible_container(hwnd: u64) -> Option<(WindowState, Option<ChildClass>)> {
    let (window, child, _) = find(hwnd)?;
    let shown = word(window.shm, core::mem::offset_of!(Surface, window_style))? & WS_VISIBLE != 0;
    if !shown || word(window.shm, core::mem::offset_of!(Surface, closed))? != 0
        || (hwnd != window.shm as u64 && !child_on_page(&window, child.as_ref(), hwnd))
    {
        return None;
    }
    Some((window, child))
}

/// Only for the compositor. False if the host's window is not embedded.
pub(crate) fn placement(host: u32, out: u64) -> bool {
    let own = {
        let table = WXE_PROCESSES.lock();
        table.iter().find_map(|p| {
            let window = *p.ui.windows.iter().find(|w| w.host == host && host != 0 && w.embedded != 0)?;
            Some((window, child_info(p, window.lent)))
        })
    };
    let Some((own, lent)) = own else { return false };
    let place = (|| {
        let (window, child) = visible_container(own.embedded)?;
        let scale = |shm| word(shm, core::mem::offset_of!(Surface, coordinate_scale)).map(|v| v.max(100));
        let mut area = if own.embedded == window.shm as u64 {
            [0, 0, window.width as i32, window.height as i32]
        } else {
            child_rect(&window, child.as_ref(), own.embedded)?
        };
        let (area_scale, own_scale) = (scale(window.shm)?, scale(own.shm)?);
        let mut at = position(&own)?;
        let mut style = word(own.shm, core::mem::offset_of!(Surface, window_style))?;
        if own.lent != 0 {
            // The host covers the containing area. Only the child is seen.
            let (_, enabled) = child_state(&own, lent.as_ref(), own.lent).filter(|(visible, _)| *visible)?;
            style = if enabled { 0 } else { WS_DISABLED };
            let [x, y, w, h] = child_rect(&own, lent.as_ref(), own.lent)?;
            let fit = |v: i32| (v as i64 * area_scale as i64 / own_scale as i64) as i32;
            let (left, top) = (fit(x).max(0), fit(y).max(0));
            area = [area[0] + left, area[1] + top,
                fit(x + w).min(area[2]) - left, fit(y + h).min(area[3]) - top];
            at = (x.min(0) - x, y.min(0) - y);
        }
        Some(Placement {
            parent_host: window.host,
            area,
            area_scale,
            at: [at.0, at.1],
            scale: own_scale,
            input: (style & WS_DISABLED == 0) as u32,
        })
    })().unwrap_or_default();
    helpers::copy_to_user_bytes(out, bytes_of(&place), core::mem::size_of::<Placement>())
}

fn class_name(process: &WxeProcessState, atom: u64) -> [u16; 256] {
    let name = atom.checked_sub(0xc000)
        .and_then(|i| process.classes.get(i as usize))
        .map_or("Static", |c| c.name.as_str());
    let mut class = [0; 256];
    for (unit, value) in class[..255].iter_mut().zip(name.encode_utf16()) {
        *unit = value;
    }
    class
}

/// A window without a surface: message-only or a hidden popup of no size.
fn inspect_helper(process: &WxeProcessState, window: &HelperWindow) -> Info {
    let (size, at) = (helper_extent(window.creation[4]), helper_extent(window.creation[5]));
    let area = |at: u64| [at as i32, (at >> 32) as i32, size as i32, (size >> 32) as i32];
    Info {
        // HWND_MESSAGE is no window.
        parent: if (window.creation[3] as i32) < 0 { 0 } else { window.creation[3] },
        pid: process.identity.map_or(0, |(pid, _)| pid),
        tid: window.owner,
        style: window.creation[6] as u32,
        extended: window.creation[9] as u32,
        window: area(at),
        client: area(at),
        visible: 0,
        child: 0,
        dpi_context: window.dpi_context,
        class: class_name(process, window.class_atom),
    }
}

fn inspect(pd: u64, hwnd: u64) -> Result<Info, u32> {
    let asker = scheduler::current_asker();
    let (window, child, pid, class) = {
        let table = WXE_PROCESSES.lock();
        let process = reached(&table, pd, hwnd, asker).ok_or(1400u32)?;
        if let Some(window) = helper(&process.helper_windows, hwnd) {
            return Ok(inspect_helper(process, window));
        }
        let window = *root(&process.ui, hwnd).ok_or(1400u32)?;
        let child = child_info(process, hwnd);
        let atom = child.map_or(window.class_atom, |c| c.atom);
        (window, child, process.identity.map_or(0, |(pid, _)| pid), class_name(process, atom))
    };
    let field = |offset| word(window.shm, offset).ok_or(1400u32);
    if field(core::mem::offset_of!(Surface, closed))? != 0 {
        return Err(1400);
    }
    let style = field(core::mem::offset_of!(Surface, window_style))?;
    let frame = if window.fullscreen { Frame::default() } else { window.frame };
    let origin = client_origin(window.shm as u64);
    let shown = style & WS_VISIBLE != 0;
    let embedded = window.embedded != 0 && window.lent == 0;
    let mut info = Info {
        parent: if embedded { window.embedded } else { window.creation[3] },
        pid,
        tid: window.owner,
        style,
        extended: field(core::mem::offset_of!(Surface, window_ex_style))?,
        window: [origin.0.wrapping_sub(frame.side as i32), origin.1.wrapping_sub(frame.top as i32),
            (window.width + 2 * frame.side) as i32,
            (window.height + frame.top + frame.bottom) as i32],
        client: [origin.0, origin.1, window.width as i32, window.height as i32],
        visible: shown as u32,
        child: embedded as u32,
        dpi_context: awareness_context(window.dpi_policy),
        class,
    };
    if hwnd != window.shm as u64 {
        let [.., w, h] = child_rect(&window, child.as_ref(), hwnd).ok_or(1400u32)?;
        let origin = client_origin(hwnd);
        info.window = [origin.0, origin.1, w, h];
        info.client = info.window;
        info.child = 1;
        match child {
            Some(c) => {
                let lent = window.lent == hwnd;
                info.parent = if lent { window.embedded } else { c.creation[3] };
                info.style = c.creation[6] as u32;
                info.visible = ((shown || lent) && c.visible) as u32;
            }
            None => {
                let lent = window.lent == hwnd;
                let visible = child_state(&window, None, hwnd).is_some_and(|(visible, _)| visible);
                info.parent = if lent { window.embedded } else { window.shm as u64 };
                info.style = 0x4000_0000 | if lent && visible { WS_VISIBLE } else { style & WS_VISIBLE };
                info.visible = if lent { visible as u32 } else { info.visible };
                info.extended = 0;
            }
        }
    }
    Ok(info)
}

fn query(pd: u64, hwnd: u64, out: u64) -> Result<(), u32> {
    let info = inspect(pd, hwnd)?;
    if helpers::copy_to_user_bytes(out, bytes_of(&info), core::mem::size_of::<Info>()) {
        Ok(())
    } else {
        Err(998)
    }
}

/// Geometry calls for a window of another process. None leaves the call to
/// the regular path, which also reports invalid handles.
pub(super) fn geometry(pd: u64, nr: u32, hwnd: u64, ptr: u64) -> Option<u64> {
    if hwnd == 0 || hwnd >= HELPER_BASE
        || desktop(pd, |d| root(d, hwnd).is_some())?
    {
        return None;
    }
    if confined() {
        return None;
    }
    let info = inspect(pd, hwnd).ok()?;
    let [x, y, w, h] = info.window.map(|v| v as u32);
    let origin = info.client[0] as u32 as u64 | (info.client[1] as u32 as u64) << 32;
    Some(match nr {
        GET_WINDOW_RECT => copy_rect(ptr, x, y, w, h),
        GET_RECT => copy_rect(ptr, 0, 0, info.client[2] as u32, info.client[3] as u32),
        IS_VISIBLE => info.visible as u64,
        CLIENT_TO_SCREEN | SCREEN_TO_CLIENT => client_point(ptr, origin, nr == CLIENT_TO_SCREEN),
        _ => return None,
    })
}

fn read_header(ptr: u64) -> Result<Header, u32> {
    let raw = helpers::copy_user_bytes(ptr, HEADER, HEADER).ok_or(998u32)?;
    Ok(unsafe { core::ptr::read_unaligned(raw.as_ptr() as *const Header) })
}

fn send(pd: u64, ptr: u64, data: u64) -> Result<u64, u32> {
    let mut header = read_header(ptr)?;
    let size = header.size as usize;
    if size > DATA_LIMIT {
        return Err(8);
    }
    let data = if size == 0 {
        Vec::new()
    } else {
        helpers::copy_user_bytes(data, size, DATA_LIMIT).ok_or(998u32)?
    };
    let asker = scheduler::current_asker();
    let (target, receiver) = {
        let table = WXE_PROCESSES.lock();
        let process = reached(&table, pd, header.hwnd, asker).ok_or(1400u32)?;
        let thread = root(&process.ui, header.hwnd).map(|w| w.owner)
            .or_else(|| helper(&process.helper_windows, header.hwnd).map(|w| w.owner));
        (thread.ok_or(1400u32)?, process.pd)
    };
    let ticket = NEXT.fetch_add(1, Ordering::Relaxed);
    header.ticket = ticket;
    header.result = 0;
    let sender = if header.flags & POSTED != 0 { 0 } else { scheduler::current_tid() };
    let mut mail = MAIL.lock();
    if mail.iter().filter(|m| m.target == target).count() >= THREAD_LIMIT
        || mail.iter().map(|m| m.data.len()).sum::<usize>() + data.len() > TOTAL_LIMIT
    {
        return Err(1816);
    }
    mail.try_reserve(1).map_err(|_| 8u32)?;
    mail.push(Mail { ticket, sender, target, processes: [pd, receiver], header, data, state: State::Waiting });
    IN_TRANSIT.store(mail.len() as u32, Ordering::Release);
    drop(mail);
    waits::tell_thread(target);
    Ok(ticket)
}

/// Oldest message for this thread. A buffer larger than `capacity` stays
/// queued. The header then tells the size that is needed.
fn take(ptr: u64, buffer: u64, capacity: usize) -> Result<u64, u32> {
    if IN_TRANSIT.load(Ordering::Acquire) == 0 {
        return Ok(0);
    }
    let tid = scheduler::current_tid();
    let (header, data) = {
        let mut mail = MAIL.lock();
        let Some(i) = mail.iter().position(|m| m.target == tid && m.state == State::Waiting) else {
            return Ok(0);
        };
        let header = mail[i].header;
        if header.size as usize > capacity {
            (header, None)
        } else if mail[i].sender == 0 {
            let data = mail.remove(i).data;
            IN_TRANSIT.store(mail.len() as u32, Ordering::Release);
            (header, Some(data))
        } else {
            mail[i].state = State::Running;
            (header, Some(core::mem::take(&mut mail[i].data)))
        }
    };
    if !helpers::copy_to_user_bytes(ptr, bytes_of(&header), HEADER) {
        return Err(998);
    }
    match data {
        None => Ok(2),
        Some(data) if data.is_empty() || helpers::copy_to_user_bytes(buffer, &data, data.len()) => Ok(1),
        Some(_) => Err(998),
    }
}

fn reply(ptr: u64, data: u64) -> Result<u64, u32> {
    let header = read_header(ptr)?;
    let size = header.size as usize;
    let data = if size == 0 {
        Vec::new()
    } else {
        helpers::copy_user_bytes(data, size, DATA_LIMIT).ok_or(998u32)?
    };
    let tid = scheduler::current_tid();
    let mut mail = MAIL.lock();
    let Some(i) = mail.iter().position(|m| {
        m.ticket == header.ticket && m.target == tid && m.state == State::Running
    }) else {
        return Ok(0);
    };
    if mail[i].sender == 0 {
        mail.remove(i);
        IN_TRANSIT.store(mail.len() as u32, Ordering::Release);
        return Ok(0);
    }
    mail[i].state = State::Done;
    mail[i].header.result = header.result;
    mail[i].header.size = data.len() as u32;
    mail[i].data = data;
    let sender = mail[i].sender;
    drop(mail);
    waits::tell_thread(sender);
    Ok(1)
}

/// 0 while the receiver works, otherwise 1 with the result.
fn result(ticket: u64, ptr: u64, buffer: u64, capacity: usize) -> Result<u64, u32> {
    let tid = scheduler::current_tid();
    let (header, data) = {
        let mut mail = MAIL.lock();
        let i = mail.iter().position(|m| m.ticket == ticket && m.sender == tid).ok_or(1400u32)?;
        if mail[i].state != State::Done {
            return Ok(0);
        }
        let done = mail.remove(i);
        IN_TRANSIT.store(mail.len() as u32, Ordering::Release);
        (done.header, done.data)
    };
    let n = data.len().min(capacity);
    if !helpers::copy_to_user_bytes(ptr, bytes_of(&header), HEADER)
        || (n != 0 && !helpers::copy_to_user_bytes(buffer, &data[..n], n))
    {
        return Err(998);
    }
    Ok(1)
}

/// The sender stops waiting. A running receiver finishes undisturbed.
fn cancel(ticket: u64) {
    let tid = scheduler::current_tid();
    let mut mail = MAIL.lock();
    if let Some(i) = mail.iter().position(|m| m.ticket == ticket && m.sender == tid) {
        if mail[i].state == State::Running {
            mail[i].sender = 0;
        } else {
            mail.remove(i);
        }
    }
    IN_TRANSIT.store(mail.len() as u32, Ordering::Release);
}

/// Release a thread's mail. Senders that wait for it get a zero result.
pub(super) fn finish(tid: u32) {
    release(|m| m.sender == tid, |m| m.target == tid);
}

/// The same for all threads of a process, however it ended.
pub(in crate::syscall::windows) fn finish_process(pd: u64) {
    release(|m| m.sender != 0 && m.processes[0] == pd, |m| m.processes[1] == pd);
}

fn release(sent: impl Fn(&Mail) -> bool, received: impl Fn(&Mail) -> bool) {
    if IN_TRANSIT.load(Ordering::Acquire) == 0 {
        return;
    }
    let mut waiting = Vec::new();
    let mut mail = MAIL.lock();
    mail.retain_mut(|m| {
        let (sent, received) = (sent(m), received(m));
        if received && !sent && m.sender != 0 {
            if m.state != State::Done {
                m.state = State::Done;
                m.header.size = 0;
                m.data = Vec::new();
                waiting.push(m.sender);
            }
            return true;
        }
        if sent && !received && m.state == State::Running {
            m.sender = 0; // the receiver finishes on its own
            return true;
        }
        !sent && !received
    });
    IN_TRANSIT.store(mail.len() as u32, Ordering::Release);
    drop(mail);
    waiting.into_iter().for_each(waits::tell_thread);
}

/// Whether a message waits for this thread.
pub(super) fn waiting() -> bool {
    if IN_TRANSIT.load(Ordering::Acquire) == 0 {
        return false;
    }
    let tid = scheduler::current_tid();
    MAIL.lock().iter().any(|m| m.target == tid && m.state == State::Waiting)
}

/// The calls of 32-bit programs. A ticket has 64 bits and travels in the
/// header, the capacity of a buffer is the last argument.
fn narrow(pd: u64, op: u32, a2: u64, a3: u64, a4: u64) -> Result<u64, u32> {
    let capacity = (a4 as usize).min(DATA_LIMIT);
    match op {
        QUERY | SEND | EMBED if confined() => Err(1400),
        QUERY => query(pd, a2, a3).map(|()| 1),
        SEND => {
            let ticket = send(pd, a2, a3)?;
            if helpers::copy_to_user_bytes(a2, &ticket.to_le_bytes(), 8) {
                return Ok(1);
            }
            cancel(ticket);
            Err(998)
        }
        TAKE => take(a2, a3, capacity),
        REPLY => reply(a2, a3),
        RESULT => result(read_header(a2)?.ticket, a2, a3, capacity),
        CANCEL => {
            cancel(read_header(a2)?.ticket);
            Ok(1)
        }
        EMBED => embed(pd, a2, a3),
        CONTAINER => Ok(container(pd, a2)),
        _ => Err(87),
    }
}

/// Low word of `op` is the operation, the high part a buffer capacity.
pub(in crate::syscall::windows) fn dispatch(op: u64, a2: u64, a3: u64, a4: u64) -> u64 {
    let Some(pd) = current_process_pd() else { return 0 };
    let capacity = ((op >> 32) as usize).min(DATA_LIMIT);
    if scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386 {
        return narrow(pd, op as u32, a2, a3, a4).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        });
    }
    let done = match op as u32 {
        QUERY | SEND | EMBED if confined() => Err(1400),
        QUERY => query(pd, a2, a3).map(|()| 1),
        SEND => send(pd, a2, a3),
        TAKE => take(a2, a3, capacity),
        REPLY => reply(a2, a3),
        RESULT => result(a2, a3, a4, capacity),
        CANCEL => {
            cancel(a2);
            Ok(1)
        }
        EMBED => embed(pd, a2, a3),
        CONTAINER => Ok(container(pd, a2)),
        LENT => Ok(lent(pd, a2)),
        _ => Err(87),
    };
    done.unwrap_or_else(|error| {
        write_user_u32(last_error_address(), error);
        0
    })
}
