//! Per-window USER32/GDI32 backend. Native widgets and the compositor
//! event loop live in the wxeui process. The PE owns the shared mapping.
//! Never keep the process-table lock across loader, memory or wait calls.
use super::*;
use crate::{ipc::shared_memory as shm, syscall::handlers::helpers, task::scheduler};
use core::sync::atomic::Ordering;
use libwxeui::display::DisplayMetrics;
use libwxeui::*;

mod card;
mod clipboard;
pub(crate) use clipboard::forget as forget_clipboard;
mod combo;
mod desktop_window;
mod draw_text;
mod filename;
mod find;
mod file_dialog;
mod formats;
mod keys;
mod ownership;
mod window_style;
pub(super) mod host_news;
mod palette;
mod paint;
pub(super) mod peers;
mod tray;
mod virgl_host;
mod pointer_devices;
mod session;
mod classes;
mod dialogs;
mod controls;
mod command;
mod screen;
mod helper_windows;
mod create;
mod messages;
mod frames;

use classes::*;
use dialogs::*;
use controls::*;
use command::*;
use screen::*;
use helper_windows::*;
use create::*;
use messages::*;
use frames::*;
pub(super) use classes::Class;
pub(super) use dialogs::dialog_owner;
pub(super) use dialogs::dialog;
pub(super) use helper_windows::HelperWindow;
#[cfg(feature = "kunit")]
pub(crate) use helper_windows::Taken;

#[derive(Default, Copy, Clone)]
pub(super) struct WindowState {
    control_base: u32,
    class_atom: u64,
    procedure: u64,
    creation: [u64; 10],
    host: u32,
    owner: u32,
    /// The desktop has the window, see host_news.rs.
    placed: bool,
    /// Another thread than the owner that waits until the host takes a picture.
    frame_waiter: u32,
    /// Thread that has sent a part of a child picture, but not yet all of it.
    child_sender: u32,
    shm: u32,
    address: u64,
    width: u32,
    height: u32,
    frame: Frame,
    fullscreen: bool,
    capacity: usize,
    dpi_policy: Option<u32>,
    quit: Option<u32>,
    close_sent: bool,
    session_watch: bool,
    clipboard_seen: Option<u32>,
    pointers: Option<pointer_devices::Watch>,
    key: Option<(u32, u32, u32, u32)>,
    /// Character, window, and whether Alt made it a WM_SYSCHAR
    pending_char: Option<(u32, u32, bool)>,
    /// Alt went down and no other key since
    alt_alone: bool,
    staged_paint: bool,
    last_polled: bool,
    /// Last surface to handle SetFocus on this thread, including a release.
    focus_root: bool,
    modifiers: u32,
    /// Position, buttons and order of the last mouse message.
    pointer: Option<(u32, u32, u64)>,
    dialog_error: u32,
    region: Option<[u32; 4]>,
    /// Window of another process that contains this one, see peers.rs.
    embedded: u64,
    /// The child that `embedded` contains instead of the window itself.
    lent: u64,
}

// A process shares class registration and DPI policy. Every top-level HWND
// owns a host, a surface and a disjoint range of child controls. Only the
// creating thread may consume the events or use a synchronous command slot.
const MAX_THREAD_ROOTS: usize = 256;
#[derive(Default)]
pub(super) struct Desktop {
    reported_no_desktop: bool,
    pub(super) session: u32,
    pointer_watched: bool,
    session_watched: bool,
    clipboard_watched: bool,
    /// The first window of the old chain, which gets WM_DRAWCLIPBOARD.
    clipboard_viewer: u32,
    last_input: bool,
    pub(super) input_idle: bool,
    foreground_grant: bool,
    windows: Vec<WindowState>,
    virgl_started: bool,
    damage: paint::Damage,
    // Captions are copied at creation and successful title changes. Looking
    // up another UI thread must never borrow its single command slot.
    captions: Vec<(u64, String)>,
    children: Vec<ChildClass>,
    trays: Vec<WindowState>,
    colors: Option<(u32, [u32; SYSTEM_COLOR_COUNT])>,
    // ChangeDisplaySettings is local to the process and ends with it.
    display_mode: Option<(u32, u32)>,
    dpi_policy: Option<u32>,
    manifest_checked: bool,
    // Explicit overrides are local to the UI thread, not to an HWND.
    thread_dpi: Vec<(u32, u32)>,
}

fn desktop<R>(pd: u64, f: impl FnOnce(&mut Desktop) -> R) -> Option<R> {
    let mut table = WXE_PROCESSES.lock();
    Some(f(&mut table.iter_mut().find(|p| p.pd == pd)?.ui))
}

/// Threads that own a live top-level window of the process.
pub(super) fn window_threads(pd: u64) -> Vec<u32> {
    desktop(pd, |d| d.windows.iter()
        .filter(|w| w.host != 0 && !w.close_sent && w.quit.is_none())
        .map(|w| w.owner).collect()).unwrap_or_default()
}

// Track input and foreground delegation within one user's WXE processes.
// The compositor still owns activation. A grant never authorizes a caller
// to address another process's window or map its surface.
fn foreground(pd: u64, grant: Option<u32>) -> Result<(), u32> {
    let mut processes = WXE_PROCESSES.lock();
    let caller = processes.iter().find(|p| p.pd == pd).ok_or(5u32)?;
    let (_, uid) = caller.identity.ok_or(5u32)?;
    let same_user = |p: &WxeProcessState| p.identity.is_some_and(|(_, user)| user == uid);
    if !caller.ui.last_input && !caller.ui.foreground_grant
        && processes.iter().any(|p| same_user(p) && p.ui.last_input)
    {
        return Err(5);
    }
    if let Some(target) = grant {
        if target != u32::MAX && !processes.iter().any(|p| p.identity == Some((target, uid))) {
            return Err(87);
        }
        for p in processes.iter_mut().filter(|p| same_user(p)) {
            p.ui.foreground_grant = target == u32::MAX || p.identity == Some((target, uid));
        }
    }
    Ok(())
}

fn record_input(pd: u64) {
    let mut processes = WXE_PROCESSES.lock();
    let Some((_, uid)) = processes.iter().find(|p| p.pd == pd).and_then(|p| p.identity) else {
        return;
    };
    for p in processes.iter_mut() {
        if p.identity.is_some_and(|(_, user)| user == uid) {
            p.ui.last_input = p.pd == pd;
            if p.pd != pd {
                p.ui.foreground_grant = false;
            }
        }
    }
}

/// No window has a handle from here on.
const NO_CONTROLS: u32 = 0x7fff_0000;

/// The top-level window with this handle or with this child, whichever thread
/// of the program it belongs to.
fn root_of(pd: u64, handle: u64) -> Option<WindowState> {
    desktop(pd, |d| d.windows.iter().copied().find(|w| {
        w.host != 0 && !w.close_sent && w.quit.is_none() && (handle == w.shm as u64
            || handle.wrapping_sub(w.control_base as u64) < CONTROL_LIMIT as u64)
    })).flatten().filter(|w| helpers::is_user_range_accessible(w.address, PIXELS as u64))
}

fn snapshot(pd: u64, target: u64) -> Option<(WindowState, Option<WindowState>, u32, bool, u32)> {
    let owner = scheduler::current_tid();
    desktop(pd, |d| {
        let mut roots = d.windows.iter().rev().filter(|w| w.owner == owner);
        let window = roots.clone().find(|w| {
            target == w.shm as u64 || target.wrapping_sub(w.control_base as u64) < CONTROL_LIMIT as u64
        }).or_else(|| roots.next()).copied().unwrap_or(WindowState {
            // No handle belongs to a thread without windows.
            control_base: NO_CONTROLS,
            dpi_policy: d.dpi_policy,
            ..WindowState::default()
        });
        let watched = if d.session_watched { d.session } else { 0 };
        let clipboard = if d.clipboard_watched { d.session } else { 0 };
        (window, d.trays.iter().find(|w| w.owner == owner).copied(), watched, d.pointer_watched, clipboard)
    })
}

/// Prefer the calling thread's foreground window. Pointer history is
/// useful for key state and cursors but cannot identify keyboard focus.
fn input_window(pd: u64, for_focus: bool) -> Option<WindowState> {
    let owner = scheduler::current_tid();
    desktop(pd, |d| {
        let own = || d.windows.iter().rev().filter(|w| {
            w.owner == owner && w.host != 0 && !w.close_sent && w.quit.is_none()
        });
        let mut visible = None;
        let mut several = false;
        let mut remembered = None;
        let mut newest = None;
        for w in own() {
            if !helpers::is_user_range_accessible(w.address, PIXELS as u64) { continue; }
            let surface = unsafe { &*(w.address as *const Surface) };
            if for_focus {
                if surface.closed.load(Ordering::Acquire) != 0 { continue; }
                newest.get_or_insert(w);
                if w.focus_root { remembered = Some(w); }
                if !surface_shown(surface) { continue; }
            }
            if surface.foreground.load(Ordering::Acquire) != 0 { return Some(*w); }
            if for_focus { several |= visible.replace(w).is_some(); }
        }
        // Activation may still be in flight when the first child gets focus.
        if for_focus {
            // A background thread can have several visible windows or none.
            // Keep a release on the same live surface as the last focus request.
            return visible.filter(|_| !several).or(remembered).or(newest).copied();
        }
        own().filter(|w| w.pointer.is_some()).max_by_key(|w| w.pointer.map(|p| p.2)).copied()
    })?
}

fn state<R>(pd: u64, hwnd: u32, f: impl FnOnce(&mut WindowState) -> R) -> Option<R> {
    let owner = scheduler::current_tid();
    desktop(pd, |d| d.windows.iter_mut().find(|w| w.owner == owner && w.shm == hwnd).map(f))?
}

fn release_surface(s: WindowState) {
    if s.address == 0 {
        return;
    }
    if helpers::is_user_range_accessible(s.address, PIXELS as u64) {
        let surface = unsafe { &*(s.address as *const Surface) };
        surface.closed.store(1, Ordering::Release);
        host_news::tell_host(s.host);
    }
    // The host holds a separate mapping. Never wait with the table locked.
    for _ in 0..100 {
        if scheduler::try_waitpid(s.host) != u32::MAX - 1 {
            break;
        }
        crate::syscall::handlers::sys_sleep(1);
    }
    shm::unmap_from_current(s.shm);
    shm::destroy(s.shm, s.owner);
}

fn detach(pd: u64, owner: u32, target: Option<u32>) -> Option<WindowState> {
    desktop(pd, |d| {
        let index = d.windows.iter().position(|w| w.owner == owner && target.is_none_or(|h| w.shm == h))?;
        let base = d.windows[index].control_base;
        d.children.retain(|c| {
            let removed = c.hwnd.wrapping_sub(base) < CONTROL_LIMIT;
            if removed { d.damage.clear(c.hwnd); }
            !removed
        });
        let removed = d.windows.remove(index);
        d.damage.clear(removed.shm);
        d.captions.retain(|(h, _)| *h != removed.shm as u64);
        Some(removed)
    })?
}

pub(super) fn finish_thread() {
    let Some(pd) = current_process_pd() else { return };
    let tid = scheduler::current_tid();
    peers::finish(tid);
    tray::finish(pd, tid);
    while let Some(s) = detach(pd, tid, None) {
        release_surface(s);
    }
    let mut table = WXE_PROCESSES.lock();
    if let Some(process) = table.iter_mut().find(|p| p.pd == pd) {
        process.ui.thread_dpi.retain(|(owner, _)| *owner != tid);
        for slot in process.helper_windows.iter_mut() {
            if let Some(window) = slot.filter(|h| h.owner == tid) {
                process.ui.captions.retain(|(h, _)| *h != window.handle);
                *slot = None;
            }
        }
    }
}

/// One owning thread, one outstanding request. Bound the wait and never
/// reuse a timed-out request while the host may still be reading it.
fn request(surface: &Surface, target: u32, op: u32, args: &[u32], text: &str) -> Option<u32> {
    request_bytes(surface, target, op, args, text.as_bytes())
}

fn request_bytes(surface: &Surface, target: u32, op: u32, args: &[u32], data: &[u8]) -> Option<u32> {
    let cmd = &surface.command;
    if cmd.op.load(Ordering::Acquire) != 0 || !cmd.set_bytes(data) {
        return None;
    }
    cmd.target.store(target, Ordering::Relaxed);
    cmd.set_args(args);
    cmd.op.store(op, Ordering::Release);
    host_news::answer(surface)
}

/// SIZE_MAXIMIZED or SIZE_RESTORED for a native size change.
fn size_state(surface: &Surface) -> u32 {
    if surface.maximized.load(Ordering::Acquire) != 0 { 2 } else { 0 }
}

fn show_window(surface: &Surface, visible: bool) -> u64 {
    let old = if visible {
        surface.window_style.fetch_or(WS_VISIBLE, Ordering::AcqRel)
    } else {
        surface.window_style.fetch_and(!WS_VISIBLE, Ordering::AcqRel)
    };
    (old & WS_VISIBLE != 0) as u64
}

fn surface_shown(surface: &Surface) -> bool {
    surface.window_style.load(Ordering::Acquire) & WS_VISIBLE != 0
}

fn place_window(surface: &Surface, x: u32, y: u32, flags: u32) {
    if flags & 2 == 0 { // !SWP_NOMOVE
        surface.window_position.store(x as u64 | ((y as u64) << 32), Ordering::Release);
        surface.move_pending.store(1, Ordering::Release);
    }
    if flags & 0xc0 != 0 { // SWP_SHOWWINDOW / SWP_HIDEWINDOW
        surface.passive.store((flags & 0x10 != 0) as u32, Ordering::Release); // SWP_NOACTIVATE
        show_window(surface, flags & 0x40 != 0);
    }
}

fn window_owner(pd: u64, handle: u64) -> u32 {
    if handle < HELPER_BASE {
        return desktop(pd, |d| {
            d.windows.iter()
                .find(|w| w.shm as u64 == handle && !w.close_sent && w.quit.is_none())
                .map(|w| w.owner)
                .or_else(|| d.children.iter().find(|c| c.hwnd as u64 == handle).map(|c| c.owner))
                .unwrap_or(0)
        }).unwrap_or(0);
    }
    let table = WXE_PROCESSES.lock();
    table.iter().find(|p| p.pd == pd)
        .and_then(|p| helper(&p.helper_windows, handle))
        .map_or(0, |window| window.owner)
}

pub(super) fn dispatch(nr: u32, regs: &SyscallRegs) -> u64 {
    let Some(pd) = current_process_pd() else {
        return 0;
    };
    // A message loop of a 32-bit program learns here that another program calls.
    // 64-bit programs leave anything in this register and ask themselves.
    if nr == TRY_MESSAGE
        && regs.rdx == 1
        && scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386
        && peers::waiting()
    {
        return 4; // POLL_MAIL in messages.c
    }
    // Keep legacy callers on the original per-process context. New clients
    // use an independently owned context for each simultaneous VkInstance.
    let (nr, instance) = if nr == VENUS_INSTANCE {
        let slot = regs.r9 as u32;
        let op = match (stack_arg(regs, 5).map(|v| v as u32), slot) {
            // Open, close, map, control, memory and free are the same for all
            // personalities. Without a virtual card the graphics service computes.
            (Some(op @ (0..=4 | 8)), _) => {
                return crate::syscall::vulkan::call([regs.r10, regs.rdx, regs.r8, slot as u64, op as u64, 0]);
            }
            (_, 0) => return 0,
            // Handles for other processes exist only on a virtual card.
            _ if slot & crate::drivers::gpu::service::MARK != 0 => return 0,
            (Some(5), _) => VENUS_EXPORT,
            (Some(6), _) => VENUS_IMPORT,
            _ => return 0,
        };
        (op, slot)
    } else {
        (nr, 0)
    };
    if nr == VENUS_SEMAPHORE {
        return handles::duplicate_binary_semaphore(regs.r10);
    }
    if nr == VENUS_EXPORT {
        let (memory, bytes) = (regs.r10, regs.rdx);
        if memory == 0 || !(1..=64 << 20).contains(&bytes) || regs.r8 > 1 {
            return 0;
        }
        let Some((address, resource)) =
            crate::drivers::gpu::with_renderer(|g| g.venus_map(instance, bytes as u32, memory, Some(regs.r8 != 0))).flatten()
        else {
            return 0;
        };
        return handles::open(handles::Object::VenusMemory { resource, bytes, address });
    }
    if nr == VENUS_IMPORT {
        let Some(handles::Object::VenusMemory { resource, bytes, address }) =
            handles::lookup(regs.r10)
        else {
            return 0;
        };
        if bytes != regs.rdx || !helpers::is_user_range_writable(regs.r8, 8)
            || (instance != 0 && crate::drivers::gpu::with_renderer(|g| g.venus_attach(instance, resource)) != Some(true))
            || !helpers::copy_to_user_bytes(regs.r8, &address.to_le_bytes(), 8) {
            return 0;
        }
        return resource as u64;
    }
    if nr == VENUS_MAP || nr == VENUS_MEMORY {
        let memory = if nr == VENUS_MAP {
            0
        } else if regs.r8 != 0 {
            regs.r8
        } else {
            return 0;
        };
        let bytes = regs.r10 as u32;
        if !helpers::is_user_range_writable(regs.rdx, 4) {
            return 0;
        }
        if let Some((addr, id)) = crate::drivers::gpu::with_renderer(|g| g.venus_map(instance, bytes, memory, None)).flatten() {
            if helpers::copy_to_user_bytes(regs.rdx, &id.to_le_bytes(), 4) {
                return addr;
            }
        }
        return 0;
    }
    if nr == VENUS_CONTROL {
        let len = regs.rdx as u32 as usize;
        if !matches!(len, 16 | 24 | 140) {
            return 0;
        }
        let Some(data) = helpers::copy_user_bytes(regs.r10, len, 140) else {
            return 0;
        };
        let mut words = [0u32; 35];
        for (slot, word) in words.iter_mut().zip(data.chunks_exact(4)) {
            *slot = u32::from_le_bytes(word.try_into().unwrap());
        }
        return (crate::drivers::gpu::with_renderer(|g| g.venus_control(instance, &words[..len / 4]))
            == Some(true)) as u64;
    }
    if nr == VENUS_TEST_QUEUE {
        return crate::syscall::handlers::sys_gpu_venus(2, regs.r10 as u32 as u64) as u64;
    }
    if nr == VENUS_DEVICES {
        return crate::syscall::handlers::sys_gpu_3d_query(7, regs.r10, regs.rdx) as u64;
    }
    if nr == VENUS_VERSION {
        return crate::syscall::handlers::sys_gpu_venus(1, 0) as u64;
    }
    if nr == VENUS_OPEN {
        return crate::syscall::handlers::sys_gpu_venus(0, 0) as u64;
    }
    if nr == VENUS_CAPS {
        // The highest bit of the size asks only for a card, never for the processor.
        let size = regs.rdx as u32;
        let only = if size >> 31 != 0 { crate::syscall::vulkan::ONLY_A_CARD } else { 0 };
        return crate::syscall::vulkan::call([regs.r10, (size & !(1 << 31)) as u64, only, 0, 7, 0]);
    }
    if nr == VIRGL_OPEN {
        return virgl_host::open(pd).unwrap_or(0);
    }
    if nr == GPU_FILL {
        static FIRST: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(true);
        let done = gpu_fill(regs).unwrap_or(false);
        if done && FIRST.swap(false, Ordering::Relaxed) {
            crate::serial_verbose_println!("WXE: GPU_FILL readback complete");
        }
        return done as u64;
    }
    if matches!(nr, GET_FOREGROUND | ASYNC_KEY_STATE) {
        // Only the calling process owns these HWNDs. Never disclose a
        // foreign surface, and never infer activation from creation order.
        return desktop(pd, |d| {
            d.windows.iter().rev().find_map(|w| {
                if w.close_sent || w.quit.is_some()
                    || !helpers::is_user_range_accessible(w.address, PIXELS as u64)
                {
                    return None;
                }
                let surface = unsafe { &*(w.address as *const Surface) };
                (surface.foreground.load(Ordering::Acquire) != 0
                    && surface.closed.load(Ordering::Acquire) == 0
                    && surface.window_style.load(Ordering::Acquire) & WS_VISIBLE != 0)
                    .then(|| if nr == ASYNC_KEY_STATE {
                        surface.keys.take(regs.r10 as u32) as u64
                    } else if w.lent != 0 {
                        // The host of a child that is shown in another window.
                        peers::root(d, w.embedded).map_or(w.shm, |r| r.shm) as u64
                    } else {
                        w.shm as u64
                    })
            }).unwrap_or(0)
        }).unwrap_or(0);
    }
    if nr == CURSOR_POS || (nr == KEY_STATE && matches!(regs.r10, 1 | 2 | 4)) {
        // The pointer belongs to no window: the last mouse message of the
        // process counts, not the window that was created last.
        let last = desktop(pd, |d| {
            d.windows.iter().filter(|w| w.pointer.is_some()).max_by_key(|w| w.pointer.map(|p| p.2)).copied()
        }).flatten();
        let Some((w, (xy, buttons, _))) = last.and_then(|w| Some((w, w.pointer?))) else { return 0 };
        if nr == KEY_STATE {
            let mask = if regs.r10 == 4 { 0x10 } else { regs.r10 as u32 }; // MK_MBUTTON
            return u64::from(buttons & mask != 0) << 15;
        }
        if !helpers::is_user_range_accessible(w.address, PIXELS as u64) {
            return 0;
        }
        let origin = w.client_origin(unsafe { &*(w.address as *const Surface) });
        let x = (xy as i16 as u32).wrapping_add(origin as u32);
        let y = ((xy >> 16) as i16 as u32).wrapping_add((origin >> 32) as u32);
        return write_user_u64(regs.r10, x as u64 | ((y as u64) << 32)) as u64;
    }
    if matches!(nr, GET_RECT | GET_WINDOW_RECT | IS_VISIBLE | CLIENT_TO_SCREEN | SCREEN_TO_CLIENT) {
        if let Some(result) = peers::geometry(pd, nr, regs.r10, regs.rdx) {
            return result;
        }
    }
    if nr == ALLOW_FOREGROUND {
        if let Err(code) = foreground(pd, Some(regs.r10 as u32)) {
            write_user_u32(last_error_address(), code);
            return 0;
        }
        return 1;
    }
    // Window handles are scoped to this WXE process. The most recently
    // created or raised live root is last, including hidden windows.
    if matches!(nr, FIND_WINDOW_W | FIND_WINDOW_A) {
        return find::window(pd, 0, 0, regs.r10, regs.rdx, nr == FIND_WINDOW_W, false).unwrap_or(0);
    }
    if matches!(nr, FIND_WINDOW_EX_W | FIND_WINDOW_EX_A) {
        return find::window(pd, regs.r10, regs.rdx, regs.r8, regs.r9, nr == FIND_WINDOW_EX_W, true).unwrap_or(0);
    }
    if nr == TOP_WINDOW && regs.r10 == 0 {
        return desktop_window::first_window(pd);
    }
    if regs.r10 == desktop_window::HANDLE {
        if let Some(result) = desktop_window::query(pd, nr, regs.rdx as u32) {
            return result;
        }
    }
    if nr == RELATED_WINDOW {
        let cmd = regs.rdx as u32;
        if cmd > 6 {
            write_user_u32(last_error_address(), 87);
            return 0;
        }
        if cmd != 5 && regs.r10 < 0x4000_0000 {
            let result = desktop(pd, |d| {
                let live = |w: &&WindowState| !w.close_sent && w.quit.is_none();
                let i = d.windows.iter().position(|w| live(&w) && w.shm as u64 == regs.r10)?;
                let sibling = match cmd {
                    0 => d.windows.iter().rev().find(live), // GW_HWNDFIRST
                    1 => d.windows.iter().find(live),       // GW_HWNDLAST
                    2 => d.windows[..i].iter().rev().find(live),
                    3 => d.windows[i + 1..].iter().find(live),
                    6 => Some(&d.windows[i]), // No owned popup in this host.
                    _ => None,
                };
                Some(sibling.map_or(0, |w| w.shm as u64))
            }).flatten();
            return result.unwrap_or_else(|| {
                write_user_u32(last_error_address(), 1400);
                0
            });
        }
    }
    if nr == BRING_TO_TOP && foreground(pd, None).is_err() {
        return 0;
    }
    if (SESSION_REGISTER..=SESSION_UNREGISTER_EX).contains(&nr) {
        return session::update(pd, nr, regs).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        });
    }
    if (CLIPBOARD_LISTEN..=CLIPBOARD_SEQUENCE).contains(&nr) {
        return formats::listener(pd, nr, regs.r10).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        });
    }
    if nr == CLIPBOARD_TEXT {
        return clipboard::dispatch(pd, regs);
    }
    if nr == DEVICE_CHANGE {
        // Use the same bounded USB registry as NETLINK_KOBJECT_UEVENT.
        // Only numeric bus coordinates and public device IDs cross the ABI.
        use crate::drivers::hotplug;
        let cursor = regs.r10;
        if cursor == 0 {
            return hotplug::next_sequence();
        }
        let (next, change) = match hotplug::read(cursor) {
            Ok(None) => return cursor,
            Err(first) => (first, [2, 0, 0, 0, 0, 0, 0, 0]), // rescan after overrun
            Ok(Some(device)) => {
                let [vl, vh] = device.vendor.to_le_bytes();
                let [pl, ph] = device.product.to_le_bytes();
                let bus = match device.controller {
                    "uhci" => 1,
                    "ehci" => 2,
                    "xhci" => 3,
                    "ohci" => 4,
                    _ => 0,
                };
                (cursor + 1, [device.added as u8, bus, device.port, device.address, vl, vh, pl, ph])
            }
        };
        return if helpers::copy_to_user_bytes(regs.rdx, &change, change.len()) { next } else { 0 };
    }
    if nr == POINTER_DEVICES {
        return pointer_devices::enumerate(regs.r10, regs.rdx).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        });
    }
    if nr == POINTER_REGISTER {
        return pointer_devices::register(pd, regs.r10, regs.rdx as u32 != 0).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        });
    }
    // Explicit class queries must also work from a sender thread without
    // windows. Never borrow the receiver's surface or synchronous slot.
    // The default drawable-surface query stays owner-restricted.
    if nr == WINDOW_CLASS_ATOM && regs.rdx == 1 {
        return window_metadata(pd, regs.r10).map_or(0, |(_, atom)| atom);
    }
    let target = match nr {
        CREATE_A | CREATE_W => stack_arg(regs, 9).unwrap_or(0),
        PROCEDURE | TRANSLATE => read_user_u64(regs.r10).unwrap_or(0),
        // The first argument points to OPENFILENAMEW, not the owner HWND.
        // choose() independently validates that its snapshot still names
        // this thread's selected root before the native picker is opened.
        OPEN_FILE_W | SAVE_FILE_W => regs.r10.checked_add(8).and_then(read_user_u64).unwrap_or(0),
        DIALOG_ERROR => 0,
        _ => regs.r10,
    };
    let Some((mut s, tray, watched, pointers, clipboard)) = snapshot(pd, target) else { return 0 };
    if matches!(nr, INVALIDATE | VALIDATE_RECT | UPDATE_REGION) {
        // Any thread of the program may ask for a repaint.
        s = root_of(pd, target).unwrap_or(s);
    }
    if matches!(nr, WINDOW_CURSOR | KEY_STATE) {
        // These calls name no window. The newest one may be a hidden helper
        // that sees neither the pointer nor a key.
        s = input_window(pd, false).unwrap_or(s);
    } else if target == 0 && matches!(nr, GET_FOCUS | SET_FOCUS) {
        // A newer hidden helper must not take the visible window's focus query or release.
        let Some(window) = input_window(pd, true) else { return 0 };
        s = window;
    }
    if regs.r10 >= 0x4000_0000 && matches!(nr, GET_DC | GET_RECT | CONTROL_PIXELS | CHILD_LAYER) {
        if let Some(result) = renderer_child(pd, nr, regs) { return result; }
    }
    // GetDC(hwnd) and a complete DIB transfer are usable by a renderer
    // without its own message loop. Never borrow the owner's command slot.
    if matches!(nr, GET_DC | BLIT | LAYER_PIXELS) && (2..0x4000_0000).contains(&target) && target != s.shm as u64 {
        let root = desktop(pd, |d| d.windows.iter().copied().find(|win| {
            win.shm as u64 == target && win.host != 0 && !win.close_sent && win.quit.is_none()
        })).flatten();
        let Some(root) = root else { return 0 };
        if nr == GET_DC { return target; }
        let Some(dib) = dib_source(root, regs) else { return 0 };
        let Some(pixels) = dib.client_pixels(root.width, root.height) else { return 0 };
        return publish_worker_frame(pd, root, None, root.width, root.height, &pixels, dib.bottom_up,
            nr == LAYER_PIXELS)
            .map_or(0, |_| u64::from(dib.height));
    }
    if nr == TRY_MESSAGE && clipboard != 0 {
        if let Some(status) = formats::poll(pd, clipboard, regs.r10) {
            return status;
        }
    }
    if nr == TRY_MESSAGE && pointers {
        if let Some(status) = pointer_devices::poll(pd, regs.r10) {
            return status;
        }
    }
    if nr == TRY_MESSAGE && watched != 0 {
        if let Some(status) = session::poll(pd, watched, regs.r10) {
            return status;
        }
    }
    if matches!(nr, REGISTER_CLIPBOARD_FORMAT_W | CLIPBOARD_FORMAT_NAME_W) {
        return formats::dispatch(nr, regs);
    }
    if matches!(nr, CLIENT_TO_SCREEN | SCREEN_TO_CLIENT) {
        let handle = regs.r10;
        let origin = if handle == 1 {
            Some(0) // Desktop pseudo-HWND
        } else if is_helper(handle) {
            helper_proc(pd, handle, nr, 0)
        } else {
            // A foreign UI thread can query a root atomically. Only the
            // owner may send a synchronous command for child geometry.
            let window = desktop(pd, |d| d.windows.iter().copied().find(|w| {
                w.shm as u64 == handle && !w.close_sent && w.quit.is_none()
            })).flatten();
            let child = window.is_none();
            let target = window.or_else(|| root_of(pd, handle));
            target.and_then(|w| {
                if w.host == 0 || !helpers::is_user_range_accessible(w.address, PIXELS as u64) {
                    return None;
                }
                let surface = unsafe { &*(w.address as *const Surface) };
                if !child {
                    return Some(w.own_origin(surface));
                }
                let [x, y, ..] = if w.owner == scheduler::current_tid() {
                    child_bounds(surface, handle as u32, GET_WINDOW_RECT)?
                } else {
                    surface.child_rect(handle as u32)?
                };
                let base = w.client_origin(surface);
                Some(x.wrapping_add(base as u32) as u64
                    | ((y.wrapping_add((base >> 32) as u32) as u64) << 32))
            })
        };
        let Some(origin) = origin else {
            write_user_u32(last_error_address(), 1400);
            return 0;
        };
        return client_point(regs.rdx, origin, nr == CLIENT_TO_SCREEN);
    }
    if nr == WINDOW_OWNER {
        return window_owner(pd, regs.r10) as u64;
    }
    if nr == NOTIFY_ICON {
        return tray::notify(pd, tray, regs) as u64;
    }
    if let Some(tray) = tray {
        if nr == TRY_MESSAGE {
            if let Some(result) = tray::poll(pd, tray, regs.r10) {
                return result;
            }
        } else if nr == DESTROY && window_owner(pd, regs.r10) == tray.owner {
            tray::remove_window(pd, tray, regs.r10 as u32);
        }
    }
    if nr == TRY_MESSAGE {
        // A dead host delivers WM_CLOSE once. The process queue owns
        // WM_QUIT, including its exit code and removal by PeekMessage.
        if s.host == 0 || s.owner != scheduler::current_tid() || s.quit.is_some() {
            return 2;
        }
        // Older PE32 queues consume paint damage immediately. New queues
        // acknowledge removal separately, like the Win64 queue.
        let stage = scheduler::current_thread_abi() != crate::task::abi::AbiPersonality::WindowsI386
            || regs.r8 == 1;
        return get_message(pd, s, regs.r10, false, stage);
    }
    if desktop(pd, |d| !d.manifest_checked) == Some(true) {
        // Inspect PE resources outside the WXE process table lock.
        let policy = resources::system_dpi_aware().map(|aware| {
            if aware {
                crate::task::dll::ui_scale_percent()
            } else {
                0
            }
        });
        let Some(policy) = desktop(pd, |w| {
            if !w.manifest_checked {
                w.dpi_policy = policy;
                w.manifest_checked = true;
            }
            w.dpi_policy
        }) else {
            return 0;
        };
        s.dpi_policy = policy;
    }
    let arg = regs.r10;
    if nr == MESSAGE_BOX_INDIRECT_W {
        return indirect_message(arg).unwrap_or(0);
    }
    if nr == DIALOG_ERROR {
        return s.dialog_error as u64;
    }
    // Contexts are small negative numbers, 32 bits wide in a 32-bit program.
    let arg = match nr {
        SET_DPI_CONTEXT | SET_THREAD_DPI_CONTEXT
            if scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386 => arg as i32 as i64 as u64,
        _ => arg,
    };
    if matches!(nr, SET_DPI_AWARE | SET_DPI_CONTEXT) {
        let scale = match (nr, arg as i64) {
            (SET_DPI_CONTEXT, -1) => 0, // DPI_AWARENESS_CONTEXT_UNAWARE
            (SET_DPI_AWARE, _) | (SET_DPI_CONTEXT, -2) => crate::task::dll::ui_scale_percent(),
            _ => return 0, // Per-monitor awareness requires WM_DPICHANGED.
        };
        return desktop(pd, |s| {
            if !s.windows.is_empty() || s.dpi_policy.is_some() {
                return 0;
            }
            s.dpi_policy = Some(scale);
            1
        })
        .unwrap_or(0);
    }
    if nr == IS_DPI_AWARE {
        return desktop(pd, |d| (d.dpi_policy.unwrap_or(0) != 0) as u64).unwrap_or(0);
    }
    if nr == SET_THREAD_DPI_CONTEXT {
        return set_thread_dpi(pd, arg);
    }
    if nr == WINDOW_DPI && arg == desktop_window::HANDLE {
        let policy = desktop(pd, |d| thread_policy(d, scheduler::current_tid())).flatten();
        return WindowState { dpi_policy: policy, ..s }.metrics((0, 0)).dpi as u64;
    }
    if nr == WINDOW_DPI_CONTEXT {
        return window_metadata(pd, arg).map(|(context, _)| context).unwrap_or_else(|| {
            write_user_u32(last_error_address(), 1400);
            0
        });
    }
    if nr == DISPLAY_CAPS && arg as u32 == 116 {
        return u64::from(screen_refresh_hz());
    }
    // A thread's coordinate space controls display queries and initial
    // window sizing. Operations on an existing HWND keep its own scale.
    if matches!(nr, THREAD_DPI_CONTEXT | SYSTEM_DPI | METRICS | DPI_METRICS | DISPLAY_CAPS)
        || (matches!(nr, CREATE_A | CREATE_W) && regs.r9 & 0x40000000 == 0)
    {
        let tid = scheduler::current_tid();
        s.dpi_policy = desktop(pd, |d| thread_policy(d, tid)).flatten();
        if nr == THREAD_DPI_CONTEXT {
            return awareness_context(s.dpi_policy);
        }
    }
    if matches!(nr, INVALIDATE | VALIDATE_RECT | UPDATE_REGION) {
        let child = arg.wrapping_sub(s.control_base as u64) < CONTROL_LIMIT as u64;
        if s.host == 0 || (!child && arg != u64::from(s.shm)) || s.close_sent || s.quit.is_some() {
            write_user_u32(last_error_address(), 1400);
            return 0;
        }
        if nr == UPDATE_REGION {
            let hwnd = arg as u32;
            let deliver = regs.rdx == 0 && regs.r8 == 0;
            let snapshot = desktop(pd, |d| {
                let staged = if child {
                    &mut d.children.iter_mut().find(|c| c.hwnd == hwnd && c.owner == s.owner)?.staged_paint
                } else {
                    &mut d.windows.iter_mut().find(|w| w.shm == hwnd)?.staged_paint
                };
                if deliver {
                    *staged = false;
                    d.damage.delivered(hwnd);
                    Some(Vec::new())
                } else {
                    d.damage.snapshot(hwnd)
                }
            }).flatten();
            let Some(bytes) = snapshot else {
                write_user_u32(last_error_address(), 1400);
                return 0;
            };
            let count = bytes.len() as u64 / 16;
            if count > 0 && count <= regs.r8 && !helpers::copy_to_user_bytes(regs.rdx, &bytes, 32768) {
                write_user_u32(last_error_address(), 998);
                return 0;
            }
            return count + 1; // Zero signals an error, one an empty region.
        }
        let area = if regs.rdx == 0 {
            None
        } else {
            let Some(bytes) = helpers::copy_user_bytes(regs.rdx, 16, 16) else {
                write_user_u32(last_error_address(), 998);
                return 0;
            };
            let mut rect = [0; 4];
            for (edge, value) in rect.iter_mut().zip(bytes.chunks_exact(4)) {
                *edge = i32::from_le_bytes(value.try_into().unwrap());
            }
            Some(rect)
        };
        // Another thread has to paint: its message loop sleeps until it is told.
        let tell_painter = || {
            if nr == INVALIDATE && s.owner != scheduler::current_tid() {
                super::waits::tell_thread(s.owner);
            }
        };
        if child {
            let status = desktop(pd, |d| {
                let c = d.children.iter_mut().find(|c| c.hwnd as u64 == arg && c.owner == s.owner)?;
                d.damage.update(c.hwnd, c.bounds, area, nr == VALIDATE_RECT)?;
                if nr == VALIDATE_RECT {
                    if d.damage.pending(c.hwnd) { return Some(2); }
                    c.staged_paint = false;
                }
                Some(1)
            }).flatten().unwrap_or(0);
            tell_painter();
            return status;
        }
        let bounds = [0, 0, s.width as i32, s.height as i32];
        let status = desktop(pd, |d| {
            d.damage.update(s.shm, bounds, area, nr == VALIDATE_RECT)?;
            if nr == VALIDATE_RECT {
                if d.damage.pending(s.shm) {
                    return Some(2); // Keep the staged native paint message.
                }
                if let Some(window) = d.windows.iter_mut().find(|w| w.shm == s.shm) {
                    window.staged_paint = false;
                }
            }
            Some(1)
        });
        tell_painter();
        return status.flatten().unwrap_or_else(|| {
            write_user_u32(last_error_address(), 8);
            0
        });
    }
    if nr == PRIMARY_INSETS {
        return crate::task::dll::ui_primary_insets() as u64;
    }
    if nr == SYSTEM_COLOR {
        return palette::color(pd, s, arg as u32 as usize).unwrap_or_default() as u64;
    }
    if nr == SYSTEM_DPI {
        return s.metrics((0, 0)).dpi as u64;
    }
    // USER32 returns the stable pseudo-HWND 1 from GetDesktopWindow.
    // MFC requests that desktop DC before creating its first native window.
    // Keep the display context process-local and leave real HWND lookup intact.
    if nr == GET_DC && matches!(arg, 0 | 1) && s.host == 0 {
        return u32::MAX as u64;
    }
    if nr == DISPLAY_CAPS && arg as u32 == CAP_CARD {
        return u64::from(card::number(regs.rdx as u32));
    }
    if nr == DISPLAY_CAPS && matches!(arg as u32, CAP_MODE | CAP_SET_MODE) {
        let native = s.metrics(screen_size().unwrap_or_default()).size();
        let value = regs.rdx as u32;
        if arg as u32 == CAP_SET_MODE {
            return set_display_mode(pd, native, value) as u64;
        }
        let mode = if value == CAP_MODE_NATIVE { Some(native) } else { libwxeui::display::mode(native, value) };
        return mode.map_or(0, |(w, h)| u64::from(w | (h << 16)));
    }
    if matches!(nr, METRICS | DPI_METRICS | DISPLAY_CAPS) {
        // Most callers ask about fonts, icons or borders. Avoid taking
        // the GPU lock unless the requested value depends on its mode.
        let needs_mode = if nr == DISPLAY_CAPS {
            matches!(arg as u32, 4 | 6 | 8 | 10 | 117 | 118)
        } else {
            matches!(arg as u32, 0 | 1 | 16 | 17 | 59 | 60 | 78..=80)
        };
        let display = if needs_mode { display_for(pd, &s) } else { s.metrics((0, 0)) };
        return match nr {
            DISPLAY_CAPS => display.caps(arg as u32),
            DPI_METRICS => display.metric(arg as u32, regs.rdx as u32),
            _ => display.metric(arg as u32, display.dpi),
        } as u64;
    }
    if nr == LOAD_ACCEL_W {
        return resources::load_accelerators_w(pd, arg, regs.rdx).unwrap_or(0);
    }
    if nr == LOAD_STRING_W {
        return resources::load_string_w(arg, regs.rdx as u32, regs.r8, regs.r9 as i32)
            .unwrap_or(0);
    }
    if nr == LOOKUP_CLASS_W {
        return class_info(pd, arg, true, regs.rdx, ClassUse::Query).map_or(0, |(atom, _)| atom);
    }
    if matches!(nr, UNREGISTER_A | UNREGISTER_W) {
        return match class_info(pd, arg, nr == UNREGISTER_W, regs.rdx, ClassUse::Unregister) {
            Ok(_) => 1,
            Err(error) => {
                write_user_u32(last_error_address(), error);
                0
            }
        };
    }
    if matches!(nr, REGISTER | REGISTER_W) {
        return register(pd, arg, nr == REGISTER_W).unwrap_or(0);
    }
    if matches!(nr, GET_WINDOW | CREATE_PROC | DESTROY | PROCEDURE | WINDOW_CLASS_ATOM
        | GET_RECT | GET_WINDOW_RECT | SHOW | IS_VISIBLE | GET_DC | SET_POS | MOVE_WINDOW) {
        let handle = if nr == PROCEDURE { read_user_u64(arg).unwrap_or(0) } else { arg };
        if is_helper(handle) {
            return helper_proc(pd, handle, nr, regs.rdx).unwrap_or(0);
        }
    }
    // A worker can present a notification owned by another thread. Never
    // borrow that thread's synchronous command slot or invoke its WNDPROC.
    // Only process-owned root windows may receive these atomic updates.
    if matches!(nr, SHOW | IS_VISIBLE | GET_WINDOW_RECT | GET_RECT | SET_POS | CLIENT_FRAME | WINDOW_STYLE
        | WINDOW_RELATION)
        && arg != 0 && arg < 0x4000_0000
    {
        let target = desktop(pd, |d| d.windows.iter().copied().find(|w| {
            w.shm as u64 == arg && !w.close_sent && w.quit.is_none()
        })).flatten();
        let Some(target) = target else { return 0 };
        if !helpers::is_user_range_accessible(target.address, PIXELS as u64) {
            return 0;
        }
        let surface = unsafe { &*(target.address as *const Surface) };
        match nr {
            WINDOW_STYLE => {
                // PE32 passes the extended style in its own argument.
                let compat = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
                let ex = if compat { regs.r8 << 32 } else { 0 };
                return window_style::change(pd, &target, surface, regs.rdx | ex);
            }
            WINDOW_RELATION => return ownership::change(pd, &target, surface, regs.rdx, regs.r8),
            CLIENT_FRAME => {
                if target.owner != scheduler::current_tid() {
                    return 0;
                }
                if matches!(regs.rdx, 2 | 3) {
                    if surface.client_frame.load(Ordering::Acquire) <= 1 { return 0; }
                    surface.show_request.store(if regs.rdx == 2 { 0xf012 } else { 0xf030 }, Ordering::Release);
                    return 1;
                }
                if target.frame.top == 0 { return 0; }
                let width = target.width + 2 * target.frame.side;
                let height = target.height + target.frame.top + target.frame.bottom;
                let [left, top, right, bottom] = core::array::from_fn(|i| (regs.r8 >> (16*i)) as u16 as u32);
                let caption = top != 0 && top <= target.frame.top && left == right
                    && left < target.frame.side && bottom < target.frame.bottom;
                let custom = (regs.rdx != 0 || caption)
                    && surface_size(width, height).is_some_and(|size| size <= target.capacity);
                let done = desktop(pd, |d| {
                    let Some(w) = d.windows.iter_mut().find(|w| w.shm == target.shm) else { return 0 };
                    let value = if custom { width | (height << 16) } else { 0 };
                    if custom && caption && w.creation[6] & 0x80000 != 0 {
                        surface.caption_height.store(top, Ordering::Release);
                    }
                    surface.client_frame.store(value, Ordering::Release);
                    if custom {
                        w.width = width;
                        w.height = height;
                        w.frame = Frame::default();
                    }
                    custom as u64
                }).unwrap_or(0);
                // Client and window coordinates are the same from now on.
                if let (1, Some([l, t, r, b])) = (done, target.region) {
                    let _ = request(surface, target.shm, WINDOW_REGION, &[1, l, t, r, b], "");
                }
                return done;
            }
            SHOW => {
                let mode = regs.rdx as u32;
                let request = if matches!(mode, 2 | 6 | 7 | 11) { 6 } else { mode };
                if matches!(request, 3 | 6 | 9) {
                    surface.show_request.store(request, Ordering::Release);
                }
                if mode != 0 { // SW_SHOWNOACTIVATE, SW_SHOWNA
                    surface.passive.store(matches!(mode, 4 | 8) as u32, Ordering::Release);
                    ownership::shown(&target, surface);
                }
                return show_window(surface, mode != 0);
            }
            IS_VISIBLE => return (surface.window_style.load(Ordering::Acquire) & WS_VISIBLE != 0) as u64,
            GET_RECT | GET_WINDOW_RECT => {
                if nr == GET_RECT || target.fullscreen {
                    return copy_rect(regs.rdx, 0, 0, target.width, target.height);
                }
                let pos = surface.window_position.load(Ordering::Acquire);
                let width = target.width + 2 * target.frame.side;
                let height = target.height + target.frame.top + target.frame.bottom;
                let base = peers::client_origin(target.container());
                return copy_rect(regs.rdx, (pos as u32).wrapping_add(base.0 as u32),
                    ((pos >> 32) as u32).wrapping_add(base.1 as u32), width, height);
            }
            SET_POS => {
                let Some(flags) = stack_arg(regs, 7) else { return 0 };
                if flags & 0x40 != 0 { // SWP_SHOWWINDOW
                    ownership::shown(&target, surface);
                }
                if flags & 1 != 0 { // SWP_NOSIZE
                    place_window(surface, regs.r8 as u32, regs.r9 as u32, flags as u32);
                    return 1;
                }
            }
            _ => {}
        }
    }
    if matches!(nr, IS_VISIBLE | IS_ENABLED | GET_WINDOW_RECT | GET_RECT) && arg >= 0x4000_0000 {
        // The place of a child is in the shared memory for all threads. Only
        // the owner may ask the host.
        if let Some(root) = root_of(pd, arg).filter(|w| w.owner != scheduler::current_tid()) {
            let surface = unsafe { &*(root.address as *const Surface) };
            if nr == IS_VISIBLE {
                return surface.child_visibility(arg as u32).unwrap_or(false) as u64;
            }
            if nr == IS_ENABLED {
                return surface.child_enabled(arg as u32).unwrap_or(false) as u64;
            }
            let Some([x, y, w, h]) = surface.child_rect(arg as u32) else { return 0 };
            if nr == GET_RECT {
                return copy_rect(regs.rdx, 0, 0, w, h);
            }
            let origin = root.client_origin(surface);
            return copy_rect(regs.rdx, x.wrapping_add(origin as u32),
                y.wrapping_add((origin >> 32) as u32), w, h);
        }
    }
    if matches!(nr, CREATE_A | CREATE_W) {
        let tooltip = regs.rdx > 0xffff && read_wxe_string(regs.rdx, nr == CREATE_W)
            .is_some_and(|name| name.eq_ignore_ascii_case("tooltips_class32"));
        // A child of a window of another process or thread needs a native
        // host of its own, because only one thread can use a host. 32-bit
        // programs have that for other processes only.
        let narrow = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
        let foreign = regs.r9 & 0x4000_0000 != 0
            && stack_arg(regs, 9).is_some_and(|parent| {
                let owner = window_owner(pd, parent);
                (!narrow && parent < HELPER_BASE && owner != 0 && owner != scheduler::current_tid())
                    || peers::is_foreign(pd, parent)
            });
        if (regs.r9 & 0x40000000 == 0 && !tooltip) || foreign {
            let previous = read_user_u32(last_error_address()).unwrap_or(0);
            write_user_u32(last_error_address(), 8);
            let Some(h) = create(pd, regs, nr == CREATE_W, s) else { return 0 };
            write_user_u32(last_error_address(), previous);
            return h;
        }
        if s.host == 0 {
            write_user_u32(last_error_address(), 1400);
            return 0;
        }
    }
    if s.host == 0 || s.owner != scheduler::current_tid() {
        return 0;
    }
    if nr == GET_MESSAGE {
        return get_message(pd, s, arg, true, false);
    }
    if s.quit.is_some() || !helpers::is_user_range_accessible(s.address, PIXELS as u64) {
        return 0;
    }
    let surface = unsafe { &*(s.address as *const Surface) };
    if nr == SVG_RENDER {
        // The input and result travel in the same bounded command mailbox.
        // Never trust the host to report the caller's expected output length.
        let width = regs.r8 as u32;
        let height = (regs.r8 >> 32) as u32;
        let bytes = u64::from(width) * u64::from(height);
        if bytes == 0 || bytes > (TEXT_CAP / 4) as u64 || regs.rdx > TEXT_CAP as u64 {
            return 0;
        }
        let length = bytes as usize * 4;
        let Some(mut xml) = helpers::copy_user_bytes(regs.r10, regs.rdx as usize, TEXT_CAP) else {
            return 0;
        };
        if !helpers::is_user_range_writable(regs.r9, length as u64)
            || request_bytes(surface, s.shm, nr, &[width, height], &xml) != Some(1) {
            return 0;
        }
        xml.resize(length, 0);
        let Some(result) = surface.command.read_bytes(&mut xml) else { return 0 };
        return (result.len() == length && helpers::copy_to_user_bytes(regs.r9, result, TEXT_CAP)) as u64;
    }
    if nr == REPARENT_CHILD {
        // A registered child belongs to one native host. Keep both HWNDs
        // in that host and validate ancestry independently of the PE.
        let is_child = |h: u64| h.wrapping_sub(s.control_base as u64) < CONTROL_LIMIT as u64;
        if !is_child(arg) || !(is_child(regs.rdx) || regs.rdx == u64::from(s.shm)) {
            return 0;
        }
        let valid = desktop(pd, |d| {
            let lookup = |h| d.children.iter().find(|c| c.owner == s.owner && c.hwnd as u64 == h);
            if lookup(arg).is_none() {
                return false;
            }
            let mut up = regs.rdx;
            for _ in 0..CONTROL_LIMIT {
                if up == s.shm as u64 {
                    return true;
                }
                if up == arg || !is_child(up) {
                    return false;
                }
                let Some(parent) = lookup(up) else { return false };
                up = parent.creation[3];
            }
            false
        });
        if valid != Some(true)
            || request(surface, arg as u32, nr, &[regs.rdx as u32], "") != Some(1)
        {
            return 0;
        }
        return desktop(pd, |d| {
            let Some(child) = d.children.iter_mut().find(|c| c.owner == s.owner && c.hwnd as u64 == arg)
            else { return 0 };
            child.creation[3] = regs.rdx;
            1
        }).unwrap_or(0);
    }
    if matches!(nr, GET_WINDOW | CREATE_PROC | DESTROY | PROCEDURE | WINDOW_CLASS_ATOM) {
        let handle = if nr == PROCEDURE { read_user_u64(arg).unwrap_or(0) } else { arg };
        if handle.wrapping_sub(s.control_base as u64) < CONTROL_LIMIT as u64 {
            let child = desktop(pd, |d| d.children.iter().find(|c| {
                c.owner == s.owner && c.hwnd as u64 == handle
            }).copied()).flatten();
            if let Some(child) = child {
                match nr {
                    WINDOW_CLASS_ATOM => return if regs.rdx == 1 { child.atom } else { 0 },
                    CREATE_PROC if !copy_creation(child.creation, regs.rdx) => return 0,
                    DESTROY => {
                        if request(surface, child.hwnd, DESTROY, &[], "") != Some(1) {
                            return 0;
                        }
                        // SetParent can move an older child under a newer parent.
                        // Resolve the subtree before retiring any of its HWNDs.
                        desktop(pd, |d| {
                            let mut removed = [false; CONTROL_LIMIT as usize];
                            removed[(child.hwnd - s.control_base) as usize] = true;
                            loop {
                                let mut changed = false;
                                for c in &d.children {
                                    let slot = c.hwnd.wrapping_sub(s.control_base) as usize;
                                    let parent = (c.creation[3] as u32).wrapping_sub(s.control_base) as usize;
                                    if c.owner == s.owner && slot < removed.len() && !removed[slot]
                                        && removed.get(parent) == Some(&true)
                                    {
                                        removed[slot] = true;
                                        changed = true;
                                    }
                                }
                                if !changed { break; }
                            }
                            d.children.retain(|c| {
                                let slot = c.hwnd.wrapping_sub(s.control_base) as usize;
                                if c.owner != s.owner || slot >= removed.len() {
                                    return true;
                                }
                                if removed[slot] { d.damage.clear(c.hwnd); }
                                !removed[slot]
                            });
                            // A control of the desktop can be lent too and is not among `children`.
                            if let Some(w) = d.windows.iter_mut().find(|w| {
                                w.shm == s.shm && w.lent != 0
                                    && removed.get((w.lent as u32).wrapping_sub(s.control_base) as usize) == Some(&true)
                            }) {
                                (w.lent, w.embedded) = (0, 0);
                                surface.embedded.store(0, Ordering::Release);
                                surface.lent.store(0, Ordering::Release);
                            }
                        });
                    }
                    _ => {}
                }
                return child.procedure;
            }
        }
    }
    match nr {
        WINDOW_CURSOR if arg == 2 => {
            // Packed ARGB cursor metadata. Copy the caller's image into the
            // existing bounded window command, never expose a user pointer.
            let [w, h, x, y] = (regs.rdx as u32).to_le_bytes();
            if x >= w || y >= h || w > 128 || h > 128 {
                return 0;
            }
            let len = w as usize * h as usize * 4;
            let Some(data) = helpers::copy_user_bytes(regs.r8, len, TEXT_CAP) else { return 0 };
            request_bytes(surface, s.shm, nr, &[2, regs.rdx as u32], &data).unwrap_or(0) as u64
        }
        // Hidden, shown, or hidden with relative motion.
        WINDOW_CURSOR if matches!(arg, 0 | 1 | 3) => {
            request(surface, s.shm, nr, &[arg as u32], "").unwrap_or(0) as u64
        }
        KEY_STATE if arg == 0x91 => crate::drivers::input::keyboard::modifiers().scroll_lock as u64,
        KEY_STATE if arg == 0x90 => crate::drivers::input::keyboard::modifiers().num_lock as u64,
        KEY_STATE if arg == 0x14 => crate::drivers::input::keyboard::modifiers().caps_lock as u64,
        // The keyboard itself. Another window may have seen the last keys.
        KEY_STATE if matches!(arg, 0x110..=0x112) => {
            let now = crate::drivers::input::keyboard::modifiers();
            (match arg {
                0x110 => now.shift,
                0x111 => now.ctrl || now.altgr,
                _ => now.alt || now.altgr,
            } as u64) << 15
        }
        KEY_STATE => {
            let down = match arg {
                0x10 => s.modifiers & 4 != 0,
                0x11 => s.modifiers & 8 != 0,
                0x12 => s.modifiers & 16 != 0,
                _ => false,
            };
            (down as u64) << 15
        }
        OPEN_FILE_W | SAVE_FILE_W => {
            let result = file_dialog::choose(s, surface, arg, nr);
            let error = result.as_ref().err().copied().unwrap_or(0);
            // CommDlgExtendedError has no HWND parameter. Keep its value
            // consistent across the calling thread's windows.
            let tid = scheduler::current_tid();
            let _ = desktop(pd, |d| {
                for window in d.windows.iter_mut().filter(|w| w.owner == tid) {
                    window.dialog_error = error;
                }
            });
            result.unwrap_or(false) as u64
        }
        STREAM_IN | STREAM_OUT => stream(surface, nr, regs).unwrap_or(u64::MAX),
        EDIT_LOAD_FAILED => request(surface, arg as u32, nr, &[], "").unwrap_or(0) as u64,
        CREATE_A | CREATE_W => control(pd, s, surface, regs, nr == CREATE_W).filter(|h| *h != 0)
            .unwrap_or_else(|| {
                let class = read_wxe_string(regs.rdx, nr == CREATE_W).unwrap_or_default();
                crate::serial_verbose_println!("wxe: window class {:?} refused", class);
                write_user_u32(last_error_address(), 1407);
                0
            }),
        CREATE_PROC if arg == s.shm as u64 => {
            if copy_creation(s.creation, regs.rdx) {
                s.procedure
            } else {
                0
            }
        }
        GET_WINDOW if arg == s.shm as u64 => s.procedure,
        SET_FOCUS => {
            let Some(previous) = command(s, surface, nr, regs) else { return 0 };
            if s.close_sent || surface.closed.load(Ordering::Acquire) != 0 { return previous; }
            // A zero reply can also mean the host did not know the child.
            if arg == 0 || arg == u64::from(s.shm) || surface.child_visibility(arg as u32).is_some() {
                desktop(pd, |d| {
                    for w in d.windows.iter_mut().filter(|w| w.owner == s.owner) {
                        w.focus_root = w.shm == s.shm;
                    }
                });
            }
            previous
        }
        GET_FOCUS => request(surface, s.shm, GET_FOCUS, &[], "").unwrap_or(0) as u64,
        IS_ENABLED if arg == s.shm as u64 => (s.creation[6] & 0x0800_0000 == 0) as u64,
        // GetDC(NULL) shares the calling UI thread’s display context.
        GET_DC if arg == 0 || arg == s.shm as u64 => s.shm as u64,
        GET_DC if arg.wrapping_sub(s.control_base as u64) < CONTROL_LIMIT as u64 => {
            desktop(pd, |d| d.children.iter().any(|c| c.hwnd as u64 == arg && c.owner == s.owner))
                .filter(|ok| *ok).map_or(0, |_| arg)
        }
        SHOW | SET_POS | MOVE_WINDOW if arg.wrapping_sub(s.control_base as u64) < CONTROL_LIMIT as u64 => {
            let Some(result) = command(s, surface, nr, regs) else { return 0 };
            // Snapshot geometry before taking the process table lock.
            let (flags, w, h) = match nr {
                SHOW => (if regs.rdx == 0 { 0x81 } else { 0x41 }, 0, 0),
                SET_POS => (stack_arg(regs, 7).unwrap_or(1) as u32,
                            stack_arg(regs, 5).unwrap_or(0) as i32,
                            stack_arg(regs, 6).unwrap_or(0) as i32),
                _ => (0, regs.r9 as i32, stack_arg(regs, 5).unwrap_or(0) as i32),
            };
            desktop(pd, |d| {
                if let Some(child) = d.children.iter_mut().find(|c| c.hwnd as u64 == arg && c.owner == s.owner) {
                    if flags & 0xc0 != 0 { child.visible = flags & 0x40 != 0; }
                    if flags & 1 == 0 {
                        child.bounds = [0, 0, w, h];
                        d.damage.clear(child.hwnd);
                    }
                    if child.visible && flags & 8 == 0 && (flags & 1 == 0 || flags & 0x40 != 0) {
                        let _ = d.damage.update(child.hwnd, child.bounds, None, false);
                    }
                }
            });
            result
        }
        WINDOW_DPI if arg == s.shm as u64 => s.metrics((0, 0)).dpi as u64,
        TRANSLATE_ACCEL if arg == s.shm as u64 => {
            let Some((vk, _, flags, hwnd)) = s.key else {
                return 0;
            };
            let msg = regs.r8;
            if read_user_u64(msg) != Some(hwnd as u64)
                || !msg.checked_add(8).and_then(read_user_u32).is_some_and(|m| matches!(m, WM_KEYDOWN | WM_SYSKEYDOWN))
                || msg.checked_add(16).and_then(read_user_u32) != Some(vk)
            {
                return 0;
            }
            let Some(command) = resources::accelerator(pd, regs.rdx, vk, flags) else {
                return 0;
            };
            state(pd, s.shm, |s| s.key = None);
            (1 << 16) | command as u64
        }
        TRANSLATE => {
            let Some((vk, ch, flags, hwnd)) = s.key else {
                return 0;
            };
            if ch == 0
                || ch > 0xffff
                || read_user_u64(arg) != Some(hwnd as u64)
                || !arg.checked_add(8).and_then(read_user_u32).is_some_and(|m| matches!(m, WM_KEYDOWN | WM_SYSKEYDOWN))
                || arg.checked_add(16).and_then(read_user_u32) != Some(vk)
            {
                return 0;
            }
            state(pd, s.shm, |s| {
                s.key = None;
                s.pending_char = Some((ch, hwnd, keys::system(vk, flags)));
            });
            1
        }
        // Thread messages have a null HWND and no window procedure.
        PROCEDURE if read_user_u64(arg) == Some(s.shm as u64) => s.procedure,
        DRAW_TEXT if arg == s.shm as u64 => draw_text::run(surface, s.shm, regs).unwrap_or(0),
        BLIT if arg == s.shm as u64 && surface.layered.load(Ordering::Relaxed) != 0 =>
            stack_arg(regs, 5).unwrap_or(0) as u32 as u64,
        BLIT if arg == s.shm as u64 => blit(s, regs, surface).unwrap_or(0),
        LAYER_PIXELS if arg == s.shm as u64 => {
            surface.layered.store(1, Ordering::Relaxed);
            blit(s, regs, surface).unwrap_or(0)
        }
        DESTROY if arg == s.shm as u64 => {
            // DestroyWindow ends this surface's lifetime on either ABI.
            // The thread may create a replacement during its next callback.
            if let Some(old) = detach(pd, s.owner, Some(s.shm)) {
                release_surface(old);
            }
            // The user stub treats 1 as successful built-in destruction.
            s.procedure.max(1)
        }
        QUIT => {
            // WM_QUIT belongs to the thread. Keep one slot for its code.
            while let Some(other) = desktop(pd, |d| {
                d.windows.iter().find(|w| w.owner == s.owner && w.shm != s.shm).map(|w| w.shm)
            }).flatten() {
                let Some(old) = detach(pd, s.owner, Some(other)) else { break };
                release_surface(old);
            }
            desktop(pd, |d| d.children.retain(|c| {
                if c.owner == s.owner { d.damage.clear(c.hwnd); }
                c.owner != s.owner
            }));
            state(pd, s.shm, |w| {
                w.quit = Some(arg as u32);
                w.address = 0;
            });
            release_surface(s);
            0
        }
        TOP_WINDOW | RELATED_WINDOW => {
            // Only the owning thread can use this synchronous command slot.
            if arg != s.shm as u64 && arg.wrapping_sub(s.control_base as u64) >= CONTROL_LIMIT as u64 {
                write_user_u32(last_error_address(), 1400);
                return 0;
            }
            let cmd = if nr == TOP_WINDOW { 5 } else { regs.rdx as u32 };
            let child = request(surface, arg as u32, nr, &[cmd], "").unwrap_or(0);
            if child.wrapping_sub(s.control_base) < CONTROL_LIMIT { child as u64 } else { 0 }
        }
        BRING_TO_TOP => {
            let result = command(s, surface, nr, regs).unwrap_or(0);
            if result != 0 {
                desktop(pd, |d| {
                    if let Some(i) = d.windows.iter().position(|w| w.shm == s.shm) {
                        d.windows[i..].rotate_left(1);
                    }
                });
            }
            result
        }
        _ => command(s, surface, nr, regs).unwrap_or(0),
    }
}
