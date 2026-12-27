//! Per-window USER32/GDI32 backend. Native widgets and the compositor
//! event loop live in the wxeui process. The PE owns the shared mapping.
//! Never keep the process-table lock across loader, memory or wait calls.
use super::*;
use crate::{ipc::shared_memory as shm, syscall::handlers::helpers, task::scheduler};
use core::sync::atomic::Ordering;
use libwxeui::display::DisplayMetrics;
use libwxeui::*;

mod clipboard;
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
    pending_char: Option<(u32, u32)>,
    staged_paint: bool,
    last_polled: bool,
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
    pub(super) session: u32,
    pointer_watched: bool,
    session_watched: bool,
    clipboard_watched: bool,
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

/// The window of the calling thread that has the keyboard, otherwise the one
/// that last saw the pointer.
fn input_window(pd: u64) -> Option<WindowState> {
    let owner = scheduler::current_tid();
    desktop(pd, |d| {
        let own = || d.windows.iter().rev().filter(|w| {
            w.owner == owner && w.host != 0 && !w.close_sent && w.quit.is_none()
        });
        own().find(|w| {
            helpers::is_user_range_accessible(w.address, PIXELS as u64)
                && unsafe { &*(w.address as *const Surface) }.foreground.load(Ordering::Acquire) != 0
        }).or_else(|| own().filter(|w| w.pointer.is_some()).max_by_key(|w| w.pointer.map(|p| p.2))).copied()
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
        for (i, slot) in process.helper_windows.iter_mut().enumerate() {
            if slot.is_some_and(|h| h.owner == tid) {
                process.ui.captions.retain(|(h, _)| *h != HELPER_BASE + i as u64);
                *slot = None;
            }
        }
    }
}

/// RegisterClass and RegisterClassEx place lpfnWndProc and lpszClassName at
/// the same offsets on Win64. Keep the names, not pointers into guest data.
pub(super) struct Class {
    name: String,
    procedure: u64,
    instance: u64,
    global: bool,
}

fn register(pd: u64, arg: u64, wide: bool) -> Option<u64> {
    let global = read_user_u32(arg.checked_add(4)?)? & 0x4000 != 0; // CS_GLOBALCLASS
    let procedure = read_user_u64(arg.checked_add(8)?)?;
    let instance = read_user_u64(arg.checked_add(24)?)?;
    let name = read_wxe_string(read_user_u64(arg.checked_add(64)?)?, wide)?;
    if name.is_empty() || name.len() > 255 || !helpers::is_user_range_accessible(procedure, 1) {
        return None;
    }
    let mut table = WXE_PROCESSES.lock();
    let classes = &mut table.iter_mut().find(|p| p.pd == pd)?.classes;
    // Each DLL owns its local class namespace. A global class has one
    // process-wide slot and can be shadowed by a module-local class.
    if classes.iter().any(|c| c.procedure != 0 && c.global == global
        && (global || c.instance == instance) && c.name.eq_ignore_ascii_case(&name)) {
        return None;
    }
    if let Some(index) = classes.iter().position(|c| c.procedure == 0) {
        classes[index] = Class { name, procedure, instance, global };
        return Some(0xc000 + index as u64);
    }
    if classes.len() >= 128 {
        return None;
    }
    classes.push(Class { name, procedure, instance, global });
    Some(0xc000 + classes.len() as u64 - 1)
}

#[derive(Clone, Copy, PartialEq)]
enum ClassUse { Create, Query, Unregister }

// Keep atoms stable when a different class is removed. Resolve the name
// before locking the process table, then check live owners while locked.
fn class_info(pd: u64, key: u64, wide: bool, instance: u64, usage: ClassUse) -> Result<(u64, u64), u32> {
    let name = if key > 0xffff {
        Some(read_wxe_string(key, wide).ok_or(87u32)?)
    } else {
        None
    };
    let mut table = WXE_PROCESSES.lock();
    let process = table.iter_mut().find(|p| p.pd == pd).ok_or(6u32)?;
    let index = match name {
        Some(name) => {
            let named = |c: &Class| c.procedure != 0 && c.name.eq_ignore_ascii_case(&name);
            let local = |owner| process.classes.iter().position(|c| named(c) && !c.global && c.instance == owner);
            // CreateWindowEx can omit the executable instance. Keep an
            // explicitly NULL registration usable, then try the executable
            // before a global fallback. Without an instance to compare, a
            // DLL's local class matches last. An explicit instance never
            // borrows the class of another module.
            local(instance)
                .or_else(|| if instance == 0 && usage == ClassUse::Create {
                    local(process.main_image_base)
                } else {
                    None
                })
                .or_else(|| process.classes.iter().position(|c| named(c) && c.global))
                .or_else(|| if instance == 0 && usage == ClassUse::Create {
                    process.classes.iter().position(named)
                } else {
                    None
                })
                .ok_or(1411u32)?
        }
        None => key.checked_sub(0xc000).ok_or(1411u32)? as usize,
    };
    let class = process.classes.get_mut(index).ok_or(1411u32)?;
    if class.procedure == 0 {
        return Err(1411);
    }
    let atom = 0xc000 + index as u64;
    let procedure = class.procedure;
    if usage == ClassUse::Unregister {
        if class.instance != instance {
            return Err(1411); // ERROR_CLASS_DOES_NOT_EXIST for this module
        }
        if process.ui.windows.iter().any(|w| w.class_atom == atom && !w.close_sent && w.quit.is_none())
            || process.ui.children.iter().any(|c| c.atom == atom)
            || process.helper_windows.iter().flatten().any(|h| h.class_atom == atom)
        {
            return Err(1412); // ERROR_CLASS_HAS_WINDOWS
        }
        class.name.clear();
        class.procedure = 0;
        class.instance = 0;
    }
    Ok((atom, procedure))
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

/// The top-level window of this process that a message box for `owner` belongs
/// to, and whether the calling thread may use its command slot.
pub(super) fn dialog_owner(owner: u64) -> Option<(u64, bool)> {
    let tid = scheduler::current_tid();
    let pd = current_process_pd()?;
    // The desktop and windows without a surface may own a dialog as well.
    // Nothing on the screen belongs to them, so the dialog stands alone.
    if owner == desktop_window::HANDLE || helper_proc(pd, owner, WINDOW_CLASS_ATOM, 1).is_some() {
        return Some((owner, false));
    }
    let window = desktop(pd, |d| {
        d.windows.iter().find(|w| {
            w.host != 0 && (owner == w.shm as u64
                || owner.wrapping_sub(w.control_base as u64) < CONTROL_LIMIT as u64)
        }).copied()
    })??;
    // The host of a hidden window cannot show a dialog in it.
    let visible = helpers::is_user_range_accessible(window.address, PIXELS as u64)
        && unsafe { &*(window.address as *const Surface) }.window_style.load(Ordering::Acquire) & WS_VISIBLE != 0;
    Some((window.shm as u64, window.owner == tid && visible))
}

/// The request acknowledges creation only. A user can take arbitrarily
/// long to respond. Keep the process table unlocked throughout both waits.
pub(super) fn dialog(owner: u64, flags: u32, caption: &str, text: &str) -> Option<u64> {
    let (s, _, _, _, _) = snapshot(current_process_pd()?, owner)?;
    if s.host == 0
        || s.owner != scheduler::current_tid()
        || owner != s.shm as u64
        || s.quit.is_some()
        || !helpers::is_user_range_accessible(s.address, PIXELS as u64)
    {
        return None;
    }
    let surface = unsafe { &*(s.address as *const Surface) };
    let mut payload = String::from(caption);
    payload.push_str(text);
    surface
        .dialog_result
        .store(DIALOG_PENDING, Ordering::Relaxed);
    if request(
        surface,
        s.shm,
        SHOW_DIALOG,
        &[flags, caption.len() as u32],
        &payload,
    )? == 0
    {
        return None;
    }
    match wait_dialog(s, surface)? {
        id @ (1..=7 | 10 | 11) => Some(id as u64),
        _ => None,
    }
}

fn wait_dialog(s: WindowState, surface: &Surface) -> Option<u32> {
    loop {
        let id = surface.dialog_result.load(Ordering::Acquire);
        if id != DIALOG_PENDING {
            return Some(id);
        }
        if surface.closed.load(Ordering::Acquire) != 0
            || !scheduler::thread_exists(s.host)
            || scheduler::user_retirement_requested()
        {
            return None;
        }
        crate::syscall::handlers::sys_sleep(10);
    }
}

/// Win64 MSGBOXPARAMSW, using the executable's own localized string table.
fn indirect_message(arg: u64) -> Option<u64> {
    let data = helpers::copy_user_bytes(arg, 80, 80)?;
    let field = |at: usize| u64::from_le_bytes(data[at..at + 8].try_into().unwrap());
    if field(0) as u32 != 80 {
        return None;
    }
    let base = field(16);
    let text = resources::message_string(base, field(24), "")?;
    let caption = resources::message_string(base, field(32), "Error")?;
    Some(show_message_box(field(8), &text, &caption, field(40) as u32))
}

fn creation_data(regs: &SyscallRegs, width: u32, height: u32) -> Option<[u64; 10]> {
    // CREATESTRUCTA/W has identical layout, with cy, cx, y, x in that order.
    let pair = |lo: u64, hi: u64| (lo as u32 as u64) | (hi << 32);
    Some([
        stack_arg(regs, 12)?,
        stack_arg(regs, 11)?,
        stack_arg(regs, 10)?,
        stack_arg(regs, 9)?,
        pair(height as u64, width as u64),
        pair(stack_arg(regs, 6)?, stack_arg(regs, 5)?),
        regs.r9 as u32 as u64,
        regs.r8,
        regs.rdx,
        regs.r10 as u32 as u64,
    ])
}

// Only registered children have a guest procedure. Their geometry and
// visibility are owned by the same native host as the built-in controls.
#[derive(Clone, Copy)]
struct ChildClass {
    hwnd: u32,
    clipboard_seen: Option<u32>,
    bounds: [i32; 4],
    visible: bool,
    staged_paint: bool,
    /// Frames carry premultiplied opacity (CHILD_LAYER 4).
    pixel_alpha: bool,
    owner: u32,
    atom: u64,
    procedure: u64,
    creation: [u64; 10],
}

fn control(pd: u64, s: WindowState, surface: &Surface, regs: &SyscallRegs, wide: bool) -> Option<u64> {
    let parent = u32::try_from(stack_arg(regs, 9)?).ok()?;
    let name = if regs.rdx <= 0xffff {
        String::new()
    } else {
        read_wxe_string(regs.rdx, wide)?.to_ascii_lowercase()
    };
    let class = match name.as_str() {
        "tooltips_class32" => TOOLTIP,
        _ if parent == 0 || regs.r9 & 0x40000000 == 0 => return None,
        "edit" => EDIT,
        // The library of a program that registers these classes itself wins
        // over the simple control of the desktop.
        "richedit20a" | "richedit20w" | "richedit50w"
            if class_info(pd, regs.rdx, wide, stack_arg(regs, 11)?, ClassUse::Create).is_err() => RICHEDIT,
        "rebarwindow32" => REBAR,
        "combobox" | "comboboxex32" => COMBO,
        // Animations of setup programs stay an empty area. Refusing the control
        // would fail the whole dialog.
        "static" | "sysanimate32" => STATIC,
        "button" => BUTTON,
        "msctls_statusbar32" => STATUS,
        "msctls_progress32" => PROGRESS,
        "syslink" => SYSLINK,
        "systabcontrol32" => TAB_CONTROL,
        "syslistview32" => LIST_VIEW,
        _ if parent == s.shm || (parent.wrapping_sub(s.control_base) < CONTROL_LIMIT
            && desktop(pd, |d| d.children.iter().any(|c| {
                c.owner == s.owner && c.hwnd == parent
            })) == Some(true)) => CUSTOM_CHILD,
        // Frameworks also put the pages of a tab control inside of it.
        _ if parent.wrapping_sub(s.control_base) < CONTROL_LIMIT
            && request(surface, parent, CONTROL_KIND, &[], "") == Some(TAB_CONTROL) => CUSTOM_CHILD,
        _ => return None,
    };
    if class == TOOLTIP {
        // Win32 tooltips are owned popups. The UI host attaches their text
        // to native controls instead of showing an empty top-level window.
        let owner = if parent == 0 { s.shm } else { parent };
        return Some(request(surface, owner, CREATE_CONTROL, &[TOOLTIP | CHILD_HIDDEN], "")? as u64);
    }
    let text = if regs.r8 == 0 {
        String::new()
    } else {
        read_wxe_string(regs.r8, wide)?
    };
    let animation = name == "sysanimate32";
    let text = if animation { String::new() } else { text };
    // The low style bits of an animation have another meaning.
    let style = regs.r9 as u32 & if animation { 0xffe0 } else { 0xffff };
    let mut flags = class | (style << 16);
    if regs.r9 & 0x0001_0000 != 0 {
        flags |= CHILD_TABSTOP;
    }
    if regs.r9 & 0x0002_0000 != 0 {
        flags |= CHILD_GROUP;
    }
    if regs.r9 & 0x0800_0000 != 0 {
        flags |= CHILD_DISABLED;
    }
    if regs.r9 & 0x1000_0000 == 0 {
        flags |= CHILD_HIDDEN;
    }
    let args = [
        flags,
        stack_arg(regs, 10)? as u32,
        stack_arg(regs, 5)? as u32,
        stack_arg(regs, 6)? as u32,
        stack_arg(regs, 7)? as u32,
        stack_arg(regs, 8)? as u32,
    ];
    if class != CUSTOM_CHILD {
        return Some(request(surface, parent, CREATE_CONTROL, &args, &text)? as u64);
    }
    let (atom, procedure) = class_info(pd, regs.rdx, wide, stack_arg(regs, 11)?, ClassUse::Create).ok()?;
    let creation = creation_data(regs, args[4], args[5])?;
    let hwnd = request(surface, parent, CREATE_CONTROL, &args, &text)?;
    if hwnd.wrapping_sub(s.control_base) >= CONTROL_LIMIT {
        return None;
    }
    // A native command may sleep. Recheck the class under the table lock
    // before pinning it, and never accept a duplicate or foreign HWND.
    let installed = {
        let mut table = WXE_PROCESSES.lock();
        let process = table.iter_mut().find(|p| p.pd == pd)?;
        if process.classes.get((atom - 0xc000) as usize).is_some_and(|c| c.procedure == procedure)
            && !process.ui.children.iter().any(|c| c.hwnd == hwnd)
        {
            let bounds = [0, 0, args[4] as i32, args[5] as i32];
            let visible = flags & CHILD_HIDDEN == 0;
            process.ui.children.push(ChildClass {
                hwnd, owner: s.owner, atom, procedure, creation, bounds, visible, staged_paint: false, clipboard_seen: None, pixel_alpha: false,
            });
            if visible {
                let _ = process.ui.damage.update(hwnd, bounds, None, false);
            }
            true
        } else {
            false
        }
    };
    if !installed {
        request(surface, hwnd, DESTROY, &[], "");
        return None;
    }
    Some(hwnd as u64)
}

fn read_control_text(ptr: u64, wide: bool) -> Option<String> {
    if wide {
        read_user_utf16_z(ptr, TEXT_CAP + 1)
    } else {
        read_user_cstr_owned(ptr, TEXT_CAP + 1)
    }
}

/// Notify the host when a replacement fails before it reaches the control.
/// Only EDIT and RichEdit accept EDIT_LOAD_FAILED. Labels, window titles
/// and other non-document strings do not affect the save shortcut.
fn set_control_text(surface: &Surface, target: u32, ptr: u64, wide: bool) -> Option<u64> {
    let text = if ptr == 0 {
        Some(String::new())
    } else {
        read_control_text(ptr, wide)
    };
    if let Some(text) = text.filter(|t| t.len() <= TEXT_CAP) {
        let result = request(surface, target, SET_TEXT_W, &[], &text)?;
        if result != 0 && target < 0x4000_0000 {
            desktop(current_process_pd()?, |d| {
                if let Some((_, caption)) = d.captions.iter_mut().find(|(h, _)| *h == target as u64) {
                    *caption = text;
                }
            });
        }
        return Some(result as u64);
    }
    request(surface, target, EDIT_LOAD_FAILED, &[], "");
    None
}

fn window_text(
    surface: &Surface,
    target: u32,
    wide: bool,
    dest: Option<(u64, u32)>,
) -> Option<u64> {
    if request(surface, target, GET_TEXT_W, &[], "")? == 0 {
        return None;
    }
    command_text(surface, wide, dest)
}

fn command_text(surface: &Surface, wide: bool, dest: Option<(u64, u32)>) -> Option<u64> {
    let mut storage = alloc::vec![0; TEXT_CAP];
    let value = surface.command.read_text(&mut storage)?;
    let Some((dst, cap)) = dest else {
        return Some(if wide {
            value.encode_utf16().count()
        } else {
            codepage::ansi_encode(&value, super::ansi_only()).len()
        } as u64);
    };
    if cap as i32 <= 0 {
        return None;
    }
    let limit = cap as usize - 1;
    let mut out = Vec::new();
    if wide {
        for u in value.encode_utf16().take(limit) {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&[0, 0]);
    } else {
        out = codepage::ansi_encode(&value, super::ansi_only());
        out.truncate(limit);
        out.push(0);
    }
    let len = out.len() / (1 + wide as usize) - 1;
    helpers::copy_to_user_bytes(dst, &out, 2 * (TEXT_CAP + 1)).then_some(len as u64)
}

/// RichEdit simple text streams. The generated user-mode DLL invokes
/// EDITSTREAM.pfnCallback and owns the temporary transfer buffer. Only
/// validated bytes cross into the kernel. Return units and byte length
/// separately, since even UTF-16 uses a byte count in the callback.
fn stream(surface: &Surface, nr: u32, regs: &SyscallRegs) -> Option<u64> {
    let target = u32::try_from(regs.r10).ok()?;
    let unicode = match regs.rdx {
        1 => false, // SF_TEXT
        17 => true, // SF_TEXT | SF_UNICODE
        _ => return None,
    };
    if request(surface, target, CONTROL_KIND, &[], "")? != RICHEDIT {
        return None;
    }
    let size = usize::try_from(regs.r9).ok()?;
    let ptr = regs.r8;
    if nr == STREAM_IN {
        let data = if size == 0 {
            Vec::new()
        } else {
            helpers::copy_user_bytes(ptr, size, TEXT_CAP * 2)?
        };
        let text = if !unicode {
            codepage::decode(0, &data, true)?
        } else {
            if size % 2 != 0 {
                return None;
            }
            let units: Vec<_> = data
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16(&units).ok()?
        };
        if text.contains('\0')
            || text.len() >= TEXT_CAP
            || request(surface, target, SET_TEXT_W, &[], &text)? == 0
        {
            return None;
        }
        Some(text.encode_utf16().count() as u64)
    } else {
        if request(surface, target, GET_TEXT_W, &[], "")? == 0 {
            return None;
        }
        let mut storage = alloc::vec![0; TEXT_CAP];
        let value = surface.command.read_text(&mut storage)?;
        let units: Vec<_> = value.encode_utf16().collect();
        let data: Vec<u8> = if unicode {
            units.iter().copied().flat_map(u16::to_le_bytes).collect()
        } else {
            codepage::encode(0, &units, true, b'?')?.0
        };
        if !data.is_empty() && !helpers::copy_to_user_bytes(ptr, &data, size.min(TEXT_CAP * 2)) {
            return None;
        }
        Some(((units.len() as u64) << 32) | data.len() as u64)
    }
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

/// Whether a registered child and all registered windows around it are shown.
/// A window that is not gets no WM_PAINT, its damage waits until it is.
fn child_shown(children: &[ChildClass], child: &ChildClass) -> bool {
    let mut at = child;
    for _ in 0..CONTROL_LIMIT {
        if !at.visible {
            return false;
        }
        let parent = at.creation[3] as u32;
        let Some(up) = children.iter().find(|c| c.hwnd == parent) else { return true };
        at = up;
    }
    false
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

fn child_bounds(surface: &Surface, target: u32, nr: u32) -> Option<[u32; 4]> {
    if let Some([x, y, w, h]) = surface.child_rect(target).filter(|_| surface.child_exact(target)) {
        if nr == GET_WINDOW_RECT {
            return Some([x, y, w, h]);
        }
        // Client coordinates start at zero. At fractional scale the span
        // rounded at the child origin may differ by one pixel from the
        // span rounded at zero, so let the native host measure that case.
        if surface.coordinate_scale.load(Ordering::Acquire) == 100 {
            return Some([0, 0, w, h]);
        }
    }
    if request(surface, target, nr, &[], "")? == 0 { return None; }
    let [x, y, w, h, ..] = surface.command.args();
    Some([x, y, w, h])
}

fn command(s: WindowState, surface: &Surface, nr: u32, regs: &SyscallRegs) -> Option<u64> {
    let target: u32 = regs.r10.try_into().ok()?;
    if target == 0 {
        return None;
    }
    let (a, b, c) = (regs.rdx, regs.r8, regs.r9);
    if matches!(nr, GET_DLG_ITEM | SEND_W | SEND_A) {
        if let Some(reply) = surface.repeated_control_reply(s.shm, s.control_base, target, nr, [a, b, c]) {
            return Some(reply);
        }
    }
    let send =
        |op, args: &[u32], text: &str| request(surface, target, op, args, text).map(u64::from);
    match nr {
        WINDOW_CLASS_ATOM if target == s.shm => Some(s.class_atom),
        CONTROL_PIXELS if target.wrapping_sub(s.control_base) < CONTROL_LIMIT => {
            // Validate and transfer bounded strips, even for wide HiDPI controls.
            // No PE object or DC handle is ever dereferenced by the UI host.
            if !(1..=4096).contains(&a) || !(1..=4096).contains(&b) || a * b > 1024 * 1024 {
                return None;
            }
            let stride = a as usize * 4;
            let mut first = 0;
            while first < b as usize {
                let rows = (TEXT_CAP / stride).min(b as usize - first);
                let src = c.checked_add((first * stride) as u64)?;
                let pixels = helpers::copy_user_bytes(src, rows * stride, TEXT_CAP)?;
                let args = [a as u32, b as u32, first as u32, rows as u32];
                if request_bytes(surface, target, nr, &args, &pixels)? == 0 {
                    return None;
                }
                first += rows;
            }
            Some(1)
        }
        CHILD_SPRITES if (target == s.shm || target.wrapping_sub(s.control_base) < CONTROL_LIMIT)
            && regs.r10 == u64::from(target) && a <= SPRITE_LIMIT as u64 => {
            if a == 0 { return send(nr, &[0], ""); }
            let bytes = helpers::copy_user_bytes(b, a as usize * SPRITE_BYTES, TEXT_CAP)?;
            request_bytes(surface, target, nr, &[a as u32], &bytes).map(u64::from)
        }
        CHILD_LAYER if target == s.shm && regs.r10 == u64::from(target) && (1..=3).contains(&a) && c <= 255 => {
            // Full opacity without a color changes nothing.
            let mode = if a == 2 && c == 255 { 0 } else { a as u32 | (c as u32) << 8 };
            let (red, green, blue) = (b as u32 & 255, b as u32 >> 8 & 255, b as u32 >> 16 & 255);
            surface.layer_key.store(red << 16 | green << 8 | blue, Ordering::Relaxed);
            surface.layer_mode.store(mode, Ordering::Release);
            Some(1)
        }
        CHILD_LAYER if target.wrapping_sub(s.control_base) < CONTROL_LIMIT
            && regs.r10 == u64::from(target) && (1..=4).contains(&a) && c <= 255 => {
            send(nr, &[a as u32, b as u32, c as u32], "")
        }
        WINDOW_REGION if target == s.shm && regs.r10 == u64::from(target) => {
            // PE32 cannot pack two edges into one register. Bit 2 selects
            // a guest RECT. Operation 8 reads the last accepted shape.
            if a == 8 {
                let [l, t, r, bottom] = s.region?;
                return Some(copy_rect(b, l, t, r.wrapping_sub(l), bottom.wrapping_sub(t)));
            }
            if a > 7 { return None; }
            let edges = if a & 1 == 0 {
                [0; 4]
            } else if a & 4 != 0 {
                let bytes = helpers::copy_user_bytes(b, 16, 16)?;
                let mut rect = [0; 4];
                for (edge, chunk) in rect.iter_mut().zip(bytes.chunks_exact(4)) {
                    *edge = u32::from_le_bytes(chunk.try_into().ok()?);
                }
                rect
            } else {
                [b as u32, (b >> 32) as u32, c as u32, (c >> 32) as u32]
            };
            let [l, t, r, bottom] = if a & 1 != 0 { s.clip_region(surface, edges)? } else { edges };
            let result = send(nr, &[a as u32 & 3, l, t, r, bottom], "")?;
            if result != 0 {
                state(current_process_pd()?, s.shm, |w| w.region = (a & 1 != 0).then_some(edges))?;
            }
            Some(result)
        }
        WINDOW_PROGRESS if target == s.shm => {
            let state = a as u32;
            if !matches!(state, 0 | 1 | 2 | 4 | 8 | u32::MAX) || b > 1000 {
                return None;
            }
            send(nr, &[state, b as u32], "")
        }
        WINDOW_MENU if target == s.shm => {
            if a == 0 {
                return send(nr, &[0], "");
            }
            let bytes = helpers::copy_user_bytes(b, usize::try_from(a).ok()?, TEXT_CAP)?;
            request_bytes(surface, target, nr, &[a as u32], &bytes).map(u64::from)
        }
        WINDOW_ICON if target == s.shm => {
            if a == 0 && b == 0 && c == 0 {
                return send(nr, &[0, 0], "");
            }
            // Only transfer a complete, bounded ARGB surface. The HICON
            // itself is meaningful solely inside the caller's PE runtime.
            if !(1..=128).contains(&a) || !(1..=128).contains(&b) {
                return None;
            }
            let pixels = helpers::copy_user_bytes(c, (a * b * 4) as usize, TEXT_CAP)?;
            request_bytes(surface, target, nr, &[a as u32, b as u32], &pixels).map(u64::from)
        }
        GET_RECT | GET_WINDOW_RECT => {
            // The native child coordinates are relative to its root's client area.
            let [x, y, w, h] = child_bounds(surface, target, nr)?;
            let origin = if nr == GET_RECT { 0 } else { s.client_origin(surface) };
            Some(copy_rect(a, x.wrapping_add(origin as u32), y.wrapping_add((origin >> 32) as u32), w, h))
        }
        IS_VISIBLE => surface.child_visibility(target).map(u64::from).or_else(|| send(nr, &[], "")),
        SET_FOCUS | GET_PARENT | DESTROY | IS_ENABLED | WINDOW_DPI | BRING_TO_TOP => {
            send(nr, &[], "")
        }
        SHOW | GET_DLG_ITEM | ENABLE_WINDOW | FONT_SIZE => send(nr, &[a as u32], ""),
        NEXT_DLG_TAB => send(nr, &[a.try_into().ok()?, b as u32], ""),
        SET_POS | MOVE_WINDOW if target == s.shm => {
            let (x, y, w, h, flags) = if nr == SET_POS {
                (b, c, stack_arg(regs, 5)?, stack_arg(regs, 6)?, stack_arg(regs, 7)? as u32)
            } else {
                (a, b, c, stack_arg(regs, 5)?, 0)
            };
            // The PE dispatcher marks borderless popup layouts. A desktop
            // fullscreen transition also needs a full monitor-sized move.
            // A window that covers the monitor keeps what the call leaves out
            // (SWP_NOSIZE and SWP_NOMOVE), as with a change of the order only.
            let (x, y) = if s.fullscreen && flags & 2 != 0 { (0, 0) } else { (x, y) };
            let (w, h) = if s.fullscreen && flags & 1 != 0 { (s.width as u64, s.height as u64) } else { (w, h) };
            let complete = s.fullscreen || flags & 3 == 0;
            let fullscreen = flags & 0x8000_0000 != 0 && complete && x as u32 == 0 && y as u32 == 0
                && screen_size().is_some()
                && current_process_pd().is_some_and(|pd| (w as u32, h as u32) == display_for(pd, &s).size());
            let (w, h) = if fullscreen {
                (w as u32, h as u32)
            } else if flags & 1 == 0 {
                // Windows cuts each side of windows that are no popups instead of
                // refusing them (ptMaxTrackSize).
                let style = surface.window_style.load(Ordering::Acquire);
                let framed = style & WS_THICKFRAME != 0 || style & 0xc000_0000 == 0;
                let limits = current_process_pd().map(|pd| display_for(pd, &s))
                    .filter(|m| framed && m.size().0 != 0 && m.size().1 != 0);
                if let Some(m) = limits {
                    let (w, h) = s.frame.client((w as u32).min(m.metric(59, m.dpi)), (h as u32).min(m.metric(60, m.dpi)));
                    // The client area below a system caption stays on the screen.
                    if s.frame.top != 0 { (w.min(m.size().0), h.min(m.size().1)) } else { (w, h) }
                } else {
                    s.frame.client(w as u32, h as u32)
                }
            } else {
                (s.width, s.height)
            };
            if surface_size(w.max(1), h.max(1))? > s.capacity {
                return None;
            }
            if send(SET_POS, &[x as u32, y as u32, w, h, flags, fullscreen as u32], "")? == 0 {
                return None;
            }
            // Preserve the saved windowed position during the transition.
            place_window(surface, x as u32, y as u32, flags | if fullscreen { 2 } else { 0 });
            state(current_process_pd()?, s.shm, |owner| {
                owner.fullscreen = fullscreen;
                owner.width = w;
                owner.height = h;
            })?;
            Some(1)
        }
        SET_POS => send(
            nr,
            &[
                b as u32,
                c as u32,
                stack_arg(regs, 5)? as u32,
                stack_arg(regs, 6)? as u32,
                stack_arg(regs, 7)? as u32,
            ],
            "",
        ),
        MOVE_WINDOW => send(
            SET_POS,
            &[a as u32, b as u32, c as u32, stack_arg(regs, 5)? as u32, 0],
            "",
        ),
        SET_TEXT_W | SET_TEXT_A => set_control_text(surface, target, a, nr == SET_TEXT_W),
        GET_TEXT_W | GET_TEXT_A => {
            window_text(surface, target, nr == GET_TEXT_W, Some((a, b as u32)))
        }
        TEXT_LENGTH_W | TEXT_LENGTH_A => window_text(surface, target, nr == TEXT_LENGTH_W, None),
        SEND_W | SEND_A => match a as u32 {
            0xc => set_control_text(surface, target, c, nr == SEND_W), // WM_SETTEXT
            0xd => window_text(surface, target, nr == SEND_W, Some((c, b as u32))),
            0xe => window_text(surface, target, nr == SEND_W, None),
            TTM_GETTOOLCOUNT if send(CONTROL_KIND, &[], "")? == TOOLTIP as u64 => {
                send(SEND_W, &[TTM_GETTOOLCOUNT], "")
            }
            TTM_ADDTOOLA | TTM_ADDTOOLW | TTM_DELTOOLA | TTM_DELTOOLW
            | TTM_UPDATETIPTEXTA | TTM_UPDATETIPTEXTW
                if send(CONTROL_KIND, &[], "")? == TOOLTIP as u64 => {
                let compat = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
                // TOOLINFO version 1 ends after lpszText.
                if read_user_u32(c)? < (if compat { 40 } else { 56 }) {
                    return Some(0);
                }
                let ptr = |off| {
                    let field = c.checked_add(off)?;
                    if compat { read_user_u32(field).map(u64::from) } else { read_user_u64(field) }
                };
                let flags = read_user_u32(c.checked_add(4)?)?;
                let owner = u32::try_from(ptr(8)?).ok()?;
                let id = ptr(if compat { 12 } else { 16 })?;
                let message = a as u32;
                let mut text = String::new();
                if !matches!(message, TTM_DELTOOLA | TTM_DELTOOLW) {
                    let addr = ptr(if compat { 36 } else { 48 })?;
                    // Resource IDs and LPSTR_TEXTCALLBACK are not pointers.
                    if addr > 0xffff && addr != (if compat { u32::MAX as u64 } else { u64::MAX }) {
                        text = read_wxe_string(addr, matches!(message, TTM_ADDTOOLW | TTM_UPDATETIPTEXTW))?;
                    }
                }
                send(SEND_W, &[message, owner, id as u32, (id >> 32) as u32, flags], &text)
            }
            LVM_GETNEXTITEM | LVM_GETITEMSTATE | LVM_GETSELECTEDCOUNT
                if send(CONTROL_KIND, &[], "")? == LIST_VIEW as u64 => {
                send(SEND_W, &[a as u32, b as u32, c as u32], "")
                    .map(|v| v as i32 as i64 as u64)
            }
            LVM_SETITEMSTATE if send(CONTROL_KIND, &[], "")? == LIST_VIEW as u64 => {
                let state = read_user_u32(c.checked_add(12)?)?;
                let mask = read_user_u32(c.checked_add(16)?)?;
                send(SEND_W, &[LVM_SETITEMSTATE, b as u32, state, mask], "")
            }
            LVM_GETITEMCOUNT | LVM_DELETEITEM | LVM_DELETEALLITEMS | LVM_ENSUREVISIBLE
                if send(CONTROL_KIND, &[], "")? == LIST_VIEW as u64 => {
                send(SEND_W, &[a as u32, b as u32], "")
            }
            LVM_INSERTITEMA | LVM_INSERTITEMW | LVM_SETITEMTEXTA | LVM_SETITEMTEXTW
            | LVM_GETITEMTEXTA | LVM_GETITEMTEXTW if send(CONTROL_KIND, &[], "")? == LIST_VIEW as u64 => {
                let compat = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
                let msg = a as u32;
                let wide = matches!(msg, LVM_INSERTITEMW | LVM_SETITEMTEXTW | LVM_GETITEMTEXTW);
                let insert = matches!(msg, LVM_INSERTITEMA | LVM_INSERTITEMW);
                // LVITEM has the same first five fields on both architectures.
                // Only marshal a primary text item. Never forward a PE pointer.
                if read_user_u32(c.checked_add(8)?)? != 0 {
                    return Some(if insert { u64::MAX } else { 0 });
                }
                let index = if insert { read_user_u32(c.checked_add(4)?)? } else { b as u32 };
                let ptr = || if compat {
                    read_user_u32(c.checked_add(20)?).map(u64::from)
                } else {
                    read_user_u64(c.checked_add(24)?)
                };
                if matches!(msg, LVM_GETITEMTEXTA | LVM_GETITEMTEXTW) {
                    if send(SEND_W, &[LVM_GETITEMTEXTW, index], "")? == 0 { return Some(0); }
                    let cap = read_user_u32(c.checked_add(if compat { 24 } else { 32 })?)?;
                    return command_text(surface, wide, Some((ptr()?, cap)));
                }
                let text = if !insert || read_user_u32(c)? & 1 != 0 {
                    read_control_text(ptr()?, wide)?
                } else { String::new() };
                let op = if insert { LVM_INSERTITEMW } else { LVM_SETITEMTEXTW };
                send(SEND_W, &[op, index], &text).map(|v| v as i32 as i64 as u64)
            }
            TCM_GETITEMRECT if send(CONTROL_KIND, &[], "")? == TAB_CONTROL as u64 => {
                if c == 0 || send(SEND_W, &[TCM_GETITEMRECT, b as u32], "")? == 0 {
                    return Some(0);
                }
                let [x, y, w, h, ..] = surface.command.args();
                Some(copy_rect(c, x, y, w, h))
            }
            TCM_GETROWCOUNT | TCM_GETITEMCOUNT | TCM_DELETEITEM | TCM_DELETEALLITEMS | TCM_GETCURSEL
            | TCM_SETCURSEL if send(CONTROL_KIND, &[], "")? == TAB_CONTROL as u64 => {
                let value = send(SEND_W, &[a as u32, b as u32], "")?;
                Some(value as i32 as i64 as u64)
            }
            TCM_INSERTITEMA | TCM_INSERTITEMW | TCM_SETITEMA | TCM_SETITEMW
            | TCM_GETITEMA | TCM_GETITEMW if send(CONTROL_KIND, &[], "")? == TAB_CONTROL as u64 => {
                let compat = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
                let ptr = |off| {
                    let field = c.checked_add(off)?;
                    if compat { read_user_u32(field).map(u64::from) } else { read_user_u64(field) }
                };
                let msg = a as u32;
                let wide = msg >= TCM_GETITEMW;
                let mask = read_user_u32(c)?;
                let text_field = if compat { 12 } else { 16 };
                let param_field = if compat { 24 } else { 32 };
                if matches!(msg, TCM_GETITEMA | TCM_GETITEMW) {
                    if send(SEND_W, &[TCM_GETITEMW, b as u32], "")? == 0 {
                        return Some(0);
                    }
                    if mask & 1 != 0 {
                        let cap = read_user_u32(c.checked_add(if compat { 16 } else { 24 })?)?;
                        command_text(surface, wide, Some((ptr(text_field)?, cap)))?;
                    }
                    if mask & 8 != 0 {
                        let [lo, hi, ..] = surface.command.args();
                        let dst = c.checked_add(param_field)?;
                        let ok = if compat { write_user_u32(dst, lo) } else {
                            write_user_u64(dst, lo as u64 | (hi as u64) << 32)
                        };
                        if !ok { return None; }
                    }
                    return Some(1);
                }
                let param = if mask & 8 != 0 { ptr(param_field)? } else { 0 };
                let text = if mask & 1 != 0 {
                    read_control_text(ptr(text_field)?, wide)?
                } else {
                    String::new()
                };
                let op = if matches!(msg, TCM_INSERTITEMA | TCM_INSERTITEMW) {
                    TCM_INSERTITEMW
                } else {
                    TCM_SETITEMW
                };
                let result = send(SEND_W, &[op, b as u32, mask, param as u32, (param >> 32) as u32], &text)?;
                Some(result as i32 as i64 as u64)
            }
            LM_GETIDEALHEIGHT if send(CONTROL_KIND, &[], "")? == SYSLINK as u64 => {
                let height = send(SEND_W, &[LM_GETIDEALHEIGHT, b as u32], "")?;
                if c != 0 && height != 0 {
                    let [width, height, ..] = surface.command.args();
                    if !write_user_u64(c, width as u64 | (height as u64) << 32) {
                        return None;
                    }
                }
                Some(height)
            }
            LM_GETITEM | LM_SETITEM if send(CONTROL_KIND, &[], "")? == SYSLINK as u64 => {
                let mask = read_user_u32(c)?;
                let index = read_user_u32(c.checked_add(4)?)?;
                if mask & 1 == 0 || mask & !15 != 0 {
                    return None;
                }
                if a as u32 == LM_SETITEM {
                    if mask != 3 {
                        return None;
                    }
                    let state = read_user_u32(c.checked_add(8)?)?;
                    let bits = read_user_u32(c.checked_add(12)?)?;
                    return send(SEND_W, &[LM_SETITEM, index, bits & 7, state], "");
                }
                if send(SEND_W, &[LM_GETITEM, index], "")? == 0 {
                    return None;
                }
                let mut buf = alloc::vec![0; LINK_TEXT_BYTES];
                let text = surface.command.read_bytes(&mut buf)?;
                if text.len() != LINK_TEXT_BYTES {
                    return None;
                }
                if mask & 2 != 0 {
                    let bits = read_user_u32(c.checked_add(12)?)?;
                    if !write_user_u32(c.checked_add(8)?, surface.command.args()[0] & bits) {
                        return None;
                    }
                }
                let id = c.checked_add(16)?;
                if mask & 4 != 0 && !helpers::copy_to_user_bytes(id, &text[..LINK_ID_BYTES], LINK_ID_BYTES) {
                    return None;
                }
                if mask & 8 != 0 && !helpers::copy_to_user_bytes(
                    id.checked_add(LINK_ID_BYTES as u64)?, &text[LINK_ID_BYTES..], LINK_TEXT_BYTES,
                ) {
                    return None;
                }
                Some(1)
            }
            // EM_GETTEXTLENGTHEX, GTL_DEFAULT and GTL_NUMCHARS in UTF-16.
            0x45f if send(CONTROL_KIND, &[], "")? == RICHEDIT as u64 => {
                if !matches!(read_user_u32(b)?, 0 | 8) || read_user_u32(b.checked_add(4)?)? != 1200
                {
                    return None;
                }
                window_text(surface, target, true, None)
            }
            0x437 if send(CONTROL_KIND, &[], "")? == RICHEDIT as u64 => {
                // EM_EXSETSEL uses two signed 32-bit positions on both ABIs.
                let start = read_user_u32(c)?;
                let end = read_user_u32(c.checked_add(4)?)?;
                send(SEND_W, &[0x437, start, end], "")
            }
            0xc2 if matches!(send(CONTROL_KIND, &[], "")? as u32, EDIT | RICHEDIT) => {
                // EM_REPLACESEL. Marshal text only after checking the class.
                let text = read_control_text(c, nr == SEND_W)?;
                send(SEND_W, &[0xc2, b as u32], &text)
            }
            0xb0 => {
                // EM_GETSEL
                let result = send(SEND_W, &[0xb0], "")?;
                let [start, end, ..] = surface.command.args();
                if b != 0 {
                    write_user_u32(b, start);
                }
                if c != 0 {
                    write_user_u32(c, end);
                }
                Some(result)
            }
            // Class-specific messages share the WM_USER namespace. Validate
            // the target before interpreting lParam as a pointer.
            0x404 | 0x405 if send(CONTROL_KIND, &[], "")? == PROGRESS as u64 => {
                // PBM_SETSTEP and PBM_STEPIT take only scalar arguments.
                send(SEND_W, &[a as u32, b as u32, 0], "")
            }
            0x404 => {
                // RB_SETBARINFO, no image list
                if read_user_u32(c)? != 16 || read_user_u32(c.checked_add(4)?)? != 0 {
                    return None;
                }
                send(REBAR_CONFIG, &[], "")
            }
            0x40a if send(CONTROL_KIND, &[], "")? == REBAR as u64 => {
                // RB_INSERTBANDW, x64 REBARBANDINFOW with child and ID
                let field = |off| read_user_u32(c.checked_add(off)?);
                if b as u32 != u32::MAX || field(0)? < 76 || field(4)? & 0x110 != 0x110 {
                    return None;
                }
                let hwnd = u32::try_from(read_user_u64(c.checked_add(40)?)?).ok()?;
                send(
                    REBAR_INSERT,
                    &[hwnd, field(72)?, field(8)?, field(56)?, field(52)?],
                    "",
                )
            }
            0x40b => match send(CONTROL_KIND, &[], "")? as u32 {
                STATUS => {
                    // SB_SETTEXTW
                    let text = if c == 0 {
                        String::new()
                    } else {
                        read_wxe_string(c, true)?
                    };
                    send(SET_TEXT_W, &[], &text)
                }
                COMBO => {
                    // CBEM_INSERTITEMW
                    let mask = read_user_u32(c)?;
                    if mask & 1 == 0 {
                        return None;
                    }
                    let index = read_user_u64(c.checked_add(8)?)? as u32;
                    let text = read_wxe_string(read_user_u64(c.checked_add(16)?)?, true)?;
                    let param = if mask & 0x20 != 0 {
                        read_user_u64(c.checked_add(48)?)?
                    } else {
                        0
                    };
                    send(
                        COMBO_INSERT,
                        &[index, param as u32, (param >> 32) as u32],
                        &text,
                    )
                }
                _ => None,
            },
            msg @ (CB_ADDSTRING | CB_DELETESTRING | CB_GETCOUNT | CB_GETCURSEL | CB_GETLBTEXT
            | CB_GETLBTEXTLEN | CB_INSERTSTRING | CB_RESETCONTENT | CB_FINDSTRING | CB_SELECTSTRING
            | CB_SETCURSEL | CB_GETITEMDATA | CB_SETITEMDATA | CB_FINDSTRINGEXACT) => {
                combo::message(surface, target, msg, b, c, nr == SEND_W)
            }
            0x40d if send(CONTROL_KIND, &[], "")? == COMBO as u64 => {
                // CBEM_GETITEMW
                if read_user_u32(c)? != 0x20 {
                    return None;
                }
                let index = read_user_u64(c.checked_add(8)?)? as u32;
                if send(COMBO_PARAM, &[index], "")? == 0 {
                    return None;
                }
                let [lo, hi, ..] = surface.command.args();
                Some(write_user_u64(c.checked_add(48)?, lo as u64 | ((hi as u64) << 32)) as u64)
            }
            0x43a if send(CONTROL_KIND, &[], "")? == RICHEDIT as u64 => {
                // EM_GETCHARFORMAT. The plain editor exposes one family/size.
                if read_user_u32(c)? < 92 {
                    return None;
                }
                let mut format = [0; 88];
                let mask = 0xa0000000u32; // CFM_FACE | CFM_SIZE
                format[0..4].copy_from_slice(&mask.to_le_bytes());
                format[8..12].copy_from_slice(&210u32.to_le_bytes());
                for (dst, unit) in format[22..]
                    .chunks_exact_mut(2)
                    .zip("Inter".encode_utf16())
                {
                    dst.copy_from_slice(&unit.to_le_bytes());
                }
                helpers::copy_to_user_bytes(c.checked_add(4)?, &format, 88).then_some(mask as u64)
            }
            // Only transfer integer parameters for the supported messages.
            0xf0 | 0xf1 | 0xf2 | 0xf3 | 0x401 | 0x402 | 0x403 | 0x409 |
            0x410 | 0x41b | 0x423 | 0x406 | 0x407 | 0xb1 | 0xb8 | 0xb9 | 0xbb | 0xc5
            | 0xc9 | 0xcc => send(SEND_W, &[a as u32, b as u32, c as u32], ""),
            _ => None,
        },
        _ => None,
    }
}

// WXE currently exposes one logical monitor. Some GPU drivers enumerate
// modes and read EDID in output_info, so avoid doing so on every poll.
fn screen_refresh_hz() -> u32 {
    #[cfg(target_arch = "x86_64")]
    {
        use core::sync::atomic::AtomicU64;
        static SAMPLE: AtomicU64 = AtomicU64::new(0);
        let now = crate::syscall::handlers::sys_uptime_ms();
        let last = SAMPLE.load(Ordering::Relaxed);
        if last != 0 && now.wrapping_sub((last >> 32) as u32) < 1000 {
            return last as u32;
        }
        let mhz = crate::drivers::gpu::with_gpu(|gpu| {
            gpu.output_info(0)?.current_mode.map(|mode| mode.refresh_mhz)
        }).flatten();
        let hz = libwxeui::display::refresh_hz(mhz);
        SAMPLE.store((u64::from(now) << 32) | u64::from(hz), Ordering::Relaxed);
        hz
    }
    #[cfg(not(target_arch = "x86_64"))]
    libwxeui::display::refresh_hz(None)
}

fn screen_size() -> Option<(u32, u32)> {
    let size = crate::drivers::framebuffer::info().map(|fb| (fb.width, fb.height));
    #[cfg(target_arch = "x86_64")]
    let size = crate::drivers::gpu::with_gpu(|g| g.get_mode())
        .map(|m| (m.0, m.1))
        .or(size);
    size
}

fn display_for(pd: u64, s: &WindowState) -> DisplayMetrics {
    s.metrics(screen_size().unwrap_or_default())
        .with_mode(desktop(pd, |d| d.display_mode).flatten())
}

const WM_DISPLAYCHANGE: u32 = 0x7e;

/// Select a mode for the calling process. The monitor keeps its signal;
/// the window host stretches a window that fills the mode.
fn set_display_mode(pd: u64, native: (u32, u32), packed: u32) -> bool {
    let wanted = (packed & 0xffff, packed >> 16);
    let mode = match wanted {
        (0, 0) => None,
        size if size == native => None,
        size if libwxeui::display::valid_mode(native, size) => Some(size),
        _ => return false,
    };
    let Some(windows) = desktop(pd, |d| {
        (d.display_mode != mode).then(|| {
            d.display_mode = mode;
            d.windows.clone()
        })
    }) else { return false };
    let (w, h) = mode.unwrap_or(native);
    for window in windows.into_iter().flatten().filter(|w| w.host != 0 && !w.close_sent) {
        if helpers::is_user_range_accessible(window.address, PIXELS as u64) {
            let surface = unsafe { &*(window.address as *const Surface) };
            surface.display_mode.store(mode.map_or(0, |_| packed), Ordering::Release);
            surface.push(WM_DISPLAYCHANGE, 32, w | (h << 16));
        }
    }
    true
}

fn thread_policy(d: &Desktop, tid: u32) -> Option<u32> {
    d.thread_dpi.iter().find(|(owner, _)| *owner == tid).map(|(_, scale)| *scale).or(d.dpi_policy)
}

fn awareness_context(policy: Option<u32>) -> u64 {
    if policy.unwrap_or_default() == 0 { u64::MAX } else { u64::MAX - 1 }
}

fn set_thread_dpi(pd: u64, context: u64) -> u64 {
    let scale = match context as i64 {
        -1 => 0,
        -2 => crate::task::dll::ui_scale_percent(),
        _ => {
            write_user_u32(last_error_address(), 87);
            return 0;
        }
    };
    let tid = scheduler::current_tid();
    let result = desktop(pd, |d| {
        let old = thread_policy(d, tid);
        if let Some((_, value)) = d.thread_dpi.iter_mut().find(|(owner, _)| *owner == tid) {
            *value = scale;
        } else {
            if d.thread_dpi.try_reserve(1).is_err() {
                return 0;
            }
            d.thread_dpi.push((tid, scale));
        }
        awareness_context(old)
    }).unwrap_or(0);
    if result == 0 {
        write_user_u32(last_error_address(), 8);
    }
    result
}

// Read-only metadata belongs to the process. A registered child inherits
// the root's DPI context, but uses its own class and A/W procedure.
fn window_metadata(pd: u64, hwnd: u64) -> Option<(u64, u64)> {
    let table = WXE_PROCESSES.lock();
    let process = table.iter().find(|p| p.pd == pd)?;
    if hwnd >= HELPER_BASE {
        return process.helper_windows.get((hwnd - HELPER_BASE) as usize)?
            .map(|w| (w.dpi_context, w.class_atom));
    }
    let desktop = &process.ui;
    let child = desktop.children.iter().find(|c| c.hwnd as u64 == hwnd);
    let root = desktop.windows.iter().find(|w| {
        !w.close_sent && w.quit.is_none()
            && (u64::from(w.shm) == hwnd || child.is_some_and(|c| c.owner == w.owner && c.hwnd.wrapping_sub(w.control_base) < CONTROL_LIMIT))
    })?;
    Some((awareness_context(root.dpi_policy), child.map_or(root.class_atom, |c| c.atom)))
}

// Win32 exposes the outer bounds for overlapped windows, while anyUI
// allocates and resizes only the drawable area. Keep the two separate.
// Dialog templates and popups use their own client-sized creation path.
#[derive(Clone, Copy, Default)]
struct Frame {
    side: u32,
    top: u32,
    bottom: u32,
}

impl Frame {
    fn overlapped(metrics: DisplayMetrics, style: u32, ex: u32, menu: bool) -> Self {
        const CAPTION: u32 = 0x00c0_0000;
        if style & (0xc000_0000 | CAPTION) != CAPTION {
            return Self::default();
        }
        // Match AdjustWindowRectEx at the caller's DPI, including the
        // sunken client edge and small caption on tool windows.
        let metric = |index| metrics.metric(index, metrics.dpi);
        let sizing = style & WS_THICKFRAME != 0;
        let edge = ex & 0x200 != 0;
        let side = metric(if sizing { 32 } else { 7 }) + if edge { metric(45) } else { 0 };
        let bottom = metric(if sizing { 33 } else { 8 }) + if edge { metric(46) } else { 0 };
        let top = bottom + metric(if ex & 0x80 != 0 { 51 } else { 4 })
            + if menu { metric(15) } else { 0 };
        Self { side, top, bottom }
    }

    fn client(self, width: u32, height: u32) -> (u32, u32) {
        (width.saturating_sub(2 * self.side), height.saturating_sub(self.top + self.bottom))
    }

    /// Whether a window region contains the whole title bar.
    fn keeps_caption(self, client_width: u32, region: [u32; 4]) -> bool {
        let [l, t, r, b] = region.map(|v| i64::from(v as i32));
        self.top != 0 && l <= 0 && t <= 0 && b >= i64::from(self.top)
            && r >= i64::from(client_width) + 2 * i64::from(self.side)
    }

    /// Edges are signed and may lie outside the window.
    fn to_client(self, [l, t, r, b]: [u32; 4]) -> [u32; 4] {
        let shift = |v: u32, by: u32| (v as i32).saturating_sub(by as i32) as u32;
        [shift(l, self.side), shift(t, self.top), shift(r, self.side), shift(b, self.top)]
    }
}

impl WindowState {
    /// Origin of the native host, which follows a lent child.
    fn client_origin(&self, surface: &Surface) -> u64 {
        if self.lent != 0 {
            let base = peers::client_origin(self.embedded);
            return base.0 as u32 as u64 | ((base.1 as u32 as u64) << 32);
        }
        self.own_origin(surface)
    }

    fn own_origin(&self, surface: &Surface) -> u64 {
        if self.fullscreen {
            return 0;
        }
        let pos = surface.window_position.load(Ordering::Acquire);
        let x = (pos as u32).wrapping_add(self.frame.side);
        let y = ((pos >> 32) as u32).wrapping_add(self.frame.top);
        let base = peers::client_origin(self.container());
        x.wrapping_add(base.0 as u32) as u64 | ((y.wrapping_add(base.1 as u32) as u64) << 32)
    }

    /// Convert a window region, whose origin is the corner of the frame, to
    /// client coordinates. The compositor paints a native title bar, which
    /// cannot be cut. A region that leaves it whole is still valid: programs
    /// with their own caption set one before they give up the native frame.
    fn clip_region(&self, surface: &Surface, edges: [u32; 4]) -> Option<[u32; 4]> {
        let native = surface.client_frame.load(Ordering::Acquire) <= 1
            && !borderless_window(surface.window_style.load(Ordering::Acquire),
                                  surface.window_ex_style.load(Ordering::Acquire));
        if native && !self.frame.keeps_caption(self.width, edges) {
            return None;
        }
        Some(self.frame.to_client(edges))
    }

    /// Window of another process that contains this one.
    fn container(&self) -> u64 {
        if self.lent == 0 { self.embedded } else { 0 }
    }

    fn metrics(&self, screen: (u32, u32)) -> DisplayMetrics {
        DisplayMetrics::new(
            screen,
            crate::task::dll::ui_scale_percent(),
            self.dpi_policy.unwrap_or(100).max(100),
        )
    }
}

// Message-only and hidden helper windows have a WNDPROC and an HWND but no backing pixels.
// Keep these independent of the visible window and its compositor host.
const HELPER_BASE: u64 = 0x7ffe0000;
const HELPER_LIMIT: usize = 1024;

#[derive(Clone, Copy)]
pub(super) struct HelperWindow {
    class_atom: u64,
    procedure: u64,
    owner: u32,
    popup: bool,
    dpi_context: u64,
    session_watch: bool,
    clipboard_seen: Option<u32>,
    pointers: Option<pointer_devices::Watch>,
    creation: [u64; 10],
}

fn create_helper(pd: u64, class_atom: u64, procedure: u64, creation: [u64; 10], popup: bool, caption: String) -> Option<u64> {
    let owner = scheduler::current_tid();
    let mut table = WXE_PROCESSES.lock();
    let process = table.iter_mut().find(|p| p.pd == pd)?;
    let slots = &mut process.helper_windows;
    let index = slots.iter().position(Option::is_none).unwrap_or(slots.len());
    if index >= HELPER_LIMIT {
        return None;
    }
    process.ui.captions.try_reserve(1).ok()?;
    process.ui.captions.push((HELPER_BASE + index as u64, caption));
    if index == slots.len() {
        slots.push(None);
    }
    let dpi_context = awareness_context(thread_policy(&process.ui, owner));
    slots[index] = Some(HelperWindow { class_atom, procedure, owner, creation, popup, dpi_context, session_watch: false, clipboard_seen: None, pointers: None });
    Some(HELPER_BASE + index as u64)
}

// POINT contains two independent signed LONGs. Never let a carry in x
// affect y. Coordinates use the same DPI projection as GetWindowRect.
fn client_point(ptr: u64, origin: u64, to_screen: bool) -> u64 {
    let Some(point) = read_user_u64(ptr) else {
        write_user_u32(last_error_address(), 87);
        return 0;
    };
    let translate = |v: u32, d: u32| if to_screen { v.wrapping_add(d) } else { v.wrapping_sub(d) };
    let x = translate(point as u32, origin as u32);
    let y = translate((point >> 32) as u32, (origin >> 32) as u32);
    if !write_user_u64(ptr, x as u64 | ((y as u64) << 32)) {
        write_user_u32(last_error_address(), 87);
        return 0;
    }
    1
}

fn copy_rect(ptr: u64, x: u32, y: u32, w: u32, h: u32) -> u64 {
    let mut rect = [0; 16];
    for (dst, val) in rect.chunks_exact_mut(4).zip([x, y, x.wrapping_add(w), y.wrapping_add(h)]) {
        dst.copy_from_slice(&val.to_le_bytes());
    }
    helpers::copy_to_user_bytes(ptr, &rect, 16) as u64
}

fn copy_creation(creation: [u64; 10], ptr: u64) -> bool {
    let mut data = [0; 80];
    for (chunk, field) in data.chunks_exact_mut(8).zip(creation) {
        chunk.copy_from_slice(&field.to_le_bytes());
    }
    helpers::copy_to_user_bytes(ptr, &data, 80)
}

/// CREATESTRUCT packs cy,cx and y,x as two little-endian pairs. Return the
/// horizontal value in the low half. CW_USEDEFAULT means zero for a helper.
fn helper_extent(pair: u64) -> u64 {
    let known = |v: u32| if v == 0x8000_0000 { 0 } else { v as u64 };
    known((pair >> 32) as u32) | known(pair as u32) << 32
}

fn helper_proc(pd: u64, handle: u64, nr: u32, ptr: u64) -> Option<u64> {
    let index = usize::try_from(handle.checked_sub(HELPER_BASE)?).ok()?;
    let owner = scheduler::current_tid();
    let mut table = WXE_PROCESSES.lock();
    let process = table.iter_mut().find(|p| p.pd == pd)?;
    let slot = process.helper_windows.get_mut(index)?;
    let window = (*slot)?;
    // Every thread may ask where a window is. A message-only window has
    // a position and a size as well, even though nothing shows it.
    if matches!(nr, CLIENT_TO_SCREEN | SCREEN_TO_CLIENT) {
        return Some(helper_extent(window.creation[5]));
    }
    if matches!(nr, GET_RECT | GET_WINDOW_RECT) {
        drop(table);
        let size = helper_extent(window.creation[4]);
        let pos = if nr == GET_WINDOW_RECT { helper_extent(window.creation[5]) } else { 0 };
        return Some(copy_rect(ptr, pos as u32, (pos >> 32) as u32, size as u32, (size >> 32) as u32));
    }
    if window.owner != owner {
        return None;
    }
    if nr == WINDOW_CLASS_ATOM {
        // The default query is also used to detect a drawable surface.
        // Only include message-only and hidden helpers on explicit request.
        return (ptr == 1).then_some(window.class_atom);
    }
    if nr == DESTROY {
        process.ui.captions.retain(|(h, _)| *h != handle);
        *slot = None;
        // Zero means failure. A system class has no procedure to call.
        return Some(window.procedure.max(1));
    }
    drop(table);
    // A logical helper cannot be promoted to a visible surface by ShowWindow.
    // In particular, never allocate pixels from its unbounded logical size.
    if matches!(nr, SHOW | IS_VISIBLE | GET_DC | SET_POS | MOVE_WINDOW) {
        return Some(0);
    }
    if nr == CREATE_PROC && !copy_creation(window.creation, ptr) {
        return None;
    }
    Some(window.procedure)
}

const WS_CAPTION: u32 = 0x00c0_0000;

fn create(pd: u64, regs: &SyscallRegs, wide: bool, s: WindowState) -> Option<u64> {
    let (class_atom, procedure) = match class_info(pd, regs.rdx, wide, stack_arg(regs, 11)?, ClassUse::Create) {
        Ok(info) => info,
        // A system STATIC can also own a top-level DC, e.g. for an
        // offscreen WGL context. It has no application window procedure.
        Err(1411) if regs.rdx > 0xffff && read_wxe_string(regs.rdx, wide)?
            .eq_ignore_ascii_case("STATIC") => (0x82, 0),
        Err(_) => {
            write_user_u32(last_error_address(), 1407); // ERROR_CANNOT_FIND_WND_CLASS
            return None;
        }
    };
    let width = stack_arg(regs, 7)? as u32;
    let height = stack_arg(regs, 8)? as u32;
    let (mut width, mut height) = if width == 0x80000000 {
        let scale = s.metrics((0, 0)).scale;
        (640 * scale / 100, 480 * scale / 100)
    } else {
        (width, height)
    };
    // Fit oversized resizable windows before exposing the client geometry.
    // Leave space for native chrome, the menu bar and the dock.
    if regs.r9 & 0x40000 != 0 && stack_arg(regs, 5)? as u32 == 0x80000000 {
        if screen_size().is_some() {
            let display = display_for(pd, &s);
            let w = display.metric(0, display.dpi);
            let h = display.metric(1, display.dpi);
            width = width.min(w);
            height = height.min(h.saturating_sub(144 * display.scale / 100).max(1));
        }
    }
    let mut creation = creation_data(regs, width, height)?;
    if regs.r9 & 0x4000_0000 == 0 {
        creation[3] = ownership::owner(creation[3]);
    }
    // HWND_MESSAGE crosses the PE32 gate as a zero-extended DWORD.
    let message_only = creation[3] == (-3i64) as u64
        || (creation[3] == (-3i32) as u32 as u64
            && scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386);
    // Non-activating hidden popups can be message sinks with logical
    // coordinates too large for a canvas. Keep their full CREATESTRUCT.
    // Ordinary drawable windows still go through window_capacity below.
    // A title bar tells a dialog that gets its size after its controls. PE32
    // programs keep the older rule.
    let unsized_dialog = regs.r9 & WS_CAPTION as u64 == WS_CAPTION as u64
        && scheduler::current_thread_abi() != crate::task::abi::AbiPersonality::WindowsI386;
    let hidden_popup = regs.r9 & 0x9000_0000 == 0x8000_0000
        && ((width == 0 && height == 0 && !unsized_dialog)
            || (regs.r10 & 0x0800_0000 != 0
                && (width as i32) > 0 && (height as i32) > 0
                && window_capacity(width, height).is_none()));
    if message_only || hidden_popup {
        let caption = if regs.r8 == 0 { String::new() } else { read_wxe_string(regs.r8, wide)? };
        return create_helper(pd, class_atom, procedure, creation, !message_only, caption);
    }
    if s.host != 0 && desktop(pd, |d| {
        d.windows.iter().filter(|w| w.owner == s.owner && w.quit.is_none()).count()
    })? >= MAX_THREAD_ROOTS {
        write_user_u32(last_error_address(), 1158); // ERROR_NO_MORE_USER_HANDLES
        return None;
    }
    // Only a child of another process's window gets here with WS_CHILD.
    let embedded = if regs.r9 & 0x4000_0000 != 0 { creation[3] } else { 0 };
    if embedded != 0 {
        // Children often start empty and get their size later.
        width = width.max(1);
        height = height.max(1);
    }
    let frame = Frame::overlapped(s.metrics((0, 0)), regs.r9 as u32, regs.r10 as u32, creation[2] != 0);
    let (width, height) = frame.client(width, height);
    let (width, height) = if unsized_dialog { (width.max(1), height.max(1)) } else { (width, height) };
    let mut size = window_capacity(width, height)?;
    // Borderless application popups can transition to fullscreen via
    // SetWindowPos even without a resize frame. Exclude tools and children.
    let style = regs.r9 as u32;
    let extended = regs.r10 as u32;
    let standalone_popup = style & 0xc000_0000 == 0x8000_0000 && creation[3] == 0
        && extended & 0x80 == 0 && borderless_window(style, extended);
    // A hidden popup can carry a child that another process shows in a window
    // of any size, see peers.rs. Its frames pass through this buffer.
    let lender = style & 0xd000_0000 == 0x8000_0000 && creation[3] == 0;
    // Programs also size windows without a resize frame after they created
    // them: main windows around their content, dialogs that unfold.
    let titled = style & WS_CAPTION == WS_CAPTION;
    // Neither popup nor child: the program may add its frame later.
    let overlapped = style & 0xc000_0000 == 0;
    // Menus and tooltips often start empty and get their size when shown.
    let empty = width <= 1 || height <= 1;
    if overlapped || empty || standalone_popup || lender || titled || embedded != 0 || style & (WS_THICKFRAME | WS_MAXIMIZEBOX) != 0 {
        if let Some((w, h)) = screen_size() {
            // Room for SM_CXMAXTRACK by SM_CYMAXTRACK at the largest scale.
            if let Some(full) = surface_size((w + 28).min(4096), (h + 28).min(4096)) {
                size = size.max(full);
            }
        }
    }
    // Child HWNDs are unique among all processes, because programs hand them
    // to each other. Do not recycle a range before all others were used.
    let control_base = {
        static NEXT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
        const RANGES: u32 = (HELPER_BASE as u32 - 0x4000_0000) / CONTROL_LIMIT;
        let table = WXE_PROCESSES.lock();
        (0..RANGES).map(|_| {
            0x4000_0000 + NEXT.fetch_add(1, Ordering::Relaxed) % RANGES * CONTROL_LIMIT
        }).find(|base| {
            !table.iter().any(|p| p.ui.windows.iter().any(|w| w.control_base == *base))
        })?
    };
    let title = if regs.r8 == 0 {
        String::from("Windows")
    } else {
        read_wxe_string(regs.r8, wide)?
    };
    let owner = scheduler::current_tid();
    let region = shm::create_with_close_flag(size, owner, core::mem::offset_of!(Surface, closed))?;
    let args = alloc::format!("wxeui window {} {} {} {}", region, width, height, title);
    if args.len() > 255 || region >= shm::END_OF_NUMBERS {
        shm::destroy(region, owner);
        return None;
    }
    let address = shm::map_into_current(region);
    if address == 0 {
        shm::destroy(region, owner);
        return None;
    }
    // Publish before the host starts. Keep the existing command line and
    // its full title budget, including when the client uses high DPI.
    let surface = unsafe { &*(address as *const Surface) };
    surface.control_base.store(control_base, Ordering::Relaxed);
    if frame.top != 0 && procedure != 0
        && scheduler::current_thread_abi() != crate::task::abi::AbiPersonality::WindowsI386
    {
        surface.client_frame.store(1, Ordering::Release);
    }
    surface.window_ex_style.store(regs.r10 as u32, Ordering::Relaxed);
    surface.embedded.store((embedded != 0) as u32, Ordering::Relaxed);
    surface.background.store(super::background::current() as u32, Ordering::Relaxed);
    surface.window_owned.store((creation[3] != 0) as u32, Ordering::Relaxed);
    if embedded == 0 {
        surface.owner_host.store(ownership::host(creation[3]), Ordering::Relaxed);
    }
    let mode = desktop(pd, |d| d.display_mode).flatten().map_or(0, |(w, h)| w | (h << 16));
    surface.display_mode.store(mode, Ordering::Relaxed);
    surface.window_style.store(regs.r9 as u32, Ordering::Release);
    let initial = creation[5].rotate_left(32);
    if initial as u32 != 0x80000000 {
        surface.window_position.store(initial, Ordering::Relaxed);
        surface.move_pending.store(1, Ordering::Release);
    }
    surface
        .coordinate_scale
        .store(s.metrics((0, 0)).scale, Ordering::Release);
    let Ok(host) = crate::task::loader::load_and_run_with_args("/System/bin/wxeui", "wxeui", &args)
    else {
        shm::unmap_from_current(region);
        shm::destroy(region, owner);
        return None;
    };
    let mut window = WindowState {
        control_base, class_atom, procedure, creation, host, owner, shm: region,
        address, width, height, frame, capacity: size, embedded, ..WindowState::default()
    };
    let installed = desktop(pd, |d| {
        if d.captions.try_reserve(1).is_err() {
            return false;
        }
        window.dpi_policy = s.dpi_policy;
        if let Some(index) = d.windows.iter().position(|w| w.owner == owner && w.quit.is_some()) {
            let removed = d.windows.remove(index);
            d.damage.clear(removed.shm);
            d.captions.retain(|(h, _)| *h != removed.shm as u64);
            d.windows.push(window);
        } else {
            if d.windows.try_reserve(1).is_err() {
                return false;
            }
            d.windows.push(window);
        }
        // The native fallback title is not the application's caption.
        d.captions.push((region as u64, if regs.r8 == 0 { String::new() } else { title }));
        true
    });
    if installed != Some(true) {
        release_surface(window);
        return None;
    }
    Some(region as u64)
}

fn get_message(pd: u64, s: WindowState, ptr: u64, blocking: bool) -> u64 {
    // Peek every live host on this thread before sleeping. Round-robin
    // arbitration prevents an animated popup from starving its owner.
    let mut handles = [0u32; MAX_THREAD_ROOTS];
    let (count, start) = desktop(pd, |d| {
        let mut count = 0;
        let mut start = 0;
        for w in d.windows.iter().filter(|w| w.owner == s.owner && !w.close_sent).take(MAX_THREAD_ROOTS) {
            handles[count] = w.shm;
            count += 1;
            if w.last_polled { start = count; }
        }
        (count, start)
    }).unwrap_or_default();
    if count <= 1 && (count == 0 || handles[0] == s.shm) {
        if s.close_sent && !blocking { return 2; }
        return poll_window(pd, s, ptr, blocking, blocking);
    }
    loop {
        for i in 0..count {
            let hwnd = handles[(start + i) % count];
            let Some(window) = state(pd, hwnd, |w| *w) else { continue };
            let result = poll_window(pd, window, ptr, false, blocking);
            if result != 2 {
                desktop(pd, |d| {
                    for w in d.windows.iter_mut().filter(|w| w.owner == s.owner) {
                        w.last_polled = w.shm == hwnd;
                    }
                });
                return result;
            }
        }
        if !blocking { return 2; }
        if scheduler::user_retirement_requested() { return 0; }
        crate::syscall::handlers::sys_sleep(5);
    }
}

fn poll_window(pd: u64, s: WindowState, ptr: u64, blocking: bool, consume: bool) -> u64 {
    // A non-removing PeekMessage stages the native event in wxegdi.
    // Keep its damage until removal or explicit validation. Existing
    // PE32 and blocking callers consume the event immediately.
    let stage = !consume
        && scheduler::current_thread_abi() != crate::task::abi::AbiPersonality::WindowsI386;
    let mut target = s.shm;
    let registered_child = |hwnd: u32| {
        hwnd.wrapping_sub(s.control_base) < CONTROL_LIMIT
            && desktop(pd, |d| d.children.iter().any(|c| c.hwnd == hwnd && c.owner == s.owner))
                .unwrap_or(false)
    };
    let (message, w, l) = loop {
        if let Some(code) = s.quit {
            break (0x12, code, 0);
        }
        if let Some((ch, hwnd)) = s.pending_char {
            state(pd, s.shm, |s| s.pending_char = None);
            if hwnd != s.shm && !registered_child(hwnd) {
                return 2;
            }
            target = hwnd;
            break (WM_CHAR, ch, 1);
        }
        if s.close_sent {
            // The window host has already exited. Do not send an unbounded
            // stream of WM_CLOSE messages when a default procedure ignores it.
            break (0x12, 0, 0);
        }
        if !helpers::is_user_range_accessible(s.address, PIXELS as u64) {
            return u32::MAX as u64;
        }
        let surface = unsafe { &*(s.address as *const Surface) };
        let outdated = surface.next_precedes_placement();
        if let Some((hwnd, message, w, l)) = surface.pop_target() {
            if message == NATIVE_RESIZE && outdated {
                // SetWindowPos has replaced this size since. Report the
                // current one instead of restoring the old client area.
                let Some(size) = state(pd, s.shm, |owner| owner.width | (owner.height << 16)) else {
                    continue;
                };
                break (WM_SIZE, size_state(surface), size);
            }
            if message == NATIVE_RESIZE {
                let (width, height) = (l & 0xffff, l >> 16);
                if !surface_size(width, height).is_some_and(|len| len <= s.capacity) {
                    continue;
                }
                state(pd, s.shm, |owner| {
                    owner.width = width;
                    owner.height = height;
                    owner.fullscreen = w != 0;
                });
                break (WM_SIZE, size_state(surface), l);
            }
            if matches!(message, WM_KEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
                record_input(pd);
            }
            if matches!(message, WM_KEYDOWN | WM_KEYUP) && hwnd != 0 {
                if !registered_child(hwnd) {
                    continue;
                }
                target = hwnd;
            }
            if message == WM_KEYDOWN {
                // Check *at dequeue*. The user may already have pressed
                // Ctrl+S while a long document was still streaming. Never
                // forward a save key to a PE with an incomplete editor.
                let (vk, place) = keys::pressed(w & 0xffff);
                let flags = w >> 16;
                if vk == b'S' as u32
                    && flags & (8 | 16) == 8
                    && surface.incomplete_edit.load(Ordering::Acquire) != 0
                {
                    state(pd, s.shm, |s| s.key = None);
                    dialog(
                        s.shm as u64,
                        0x30,
                        "WXE - Save unavailable",
                        "The complete document could not be loaded. Ctrl+S is disabled. \
                         WXE supports plain text smaller than 64 KiB in UTF-8.",
                    );
                    continue;
                }
                state(pd, s.shm, |s| {
                    s.key = Some((vk, l, flags, target));
                    s.modifiers = flags;
                });
                break (message, vk, place);
            }
            if message == WM_KEYUP {
                let (vk, place) = keys::pressed(w);
                break (message, vk, place | 0xc0000000);
            }
            if message == WM_MOUSEWHEEL {
                let origin = s.client_origin(surface);
                let x = (l as i16 as i32).wrapping_add(origin as i32);
                let y = ((l >> 16) as i16 as i32).wrapping_add((origin >> 32) as i32);
                break (message, w, x as u16 as u32 | (y as u32) << 16);
            }
            if matches!(message, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP
                | WM_MBUTTONDOWN | WM_MBUTTONUP) {
                state(pd, s.shm, |s| {
                    static ORDER: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
                    s.pointer = Some((l, w, ORDER.fetch_add(1, Ordering::Relaxed)));
                    s.modifiers = w & (4 | 8);
                });
            } else if message == WM_PAINT {
                if !surface_shown(surface) {
                    // A hidden window is painted when it is shown.
                    let bounds = [0, 0, s.width as i32, s.height as i32];
                    desktop(pd, |d| d.damage.update(s.shm, bounds, None, false));
                    continue;
                }
                desktop(pd, |d| {
                    d.damage.clear(s.shm);
                    if stage {
                        let bounds = [0, 0, s.width as i32, s.height as i32];
                        let _ = d.damage.update(s.shm, bounds, None, false);
                    }
                });
                if s.staged_paint {
                    continue;
                }
            }
            // WM_CLOSE requests a decision. A dialog can cancel it. Only
            // DestroyWindow, PostQuitMessage or a dead host ends the loop.
            break (message, w, l);
        }
        if surface.closed.load(Ordering::Acquire) != 0 || !scheduler::thread_exists(s.host) {
            state(pd, s.shm, |s| s.close_sent = true);
            break (WM_CLOSE, 0, 0);
        }
        // Paint is low-priority. Coalesce invalidations without adding a
        // second producer to the native host's single-writer input queue.
        if desktop(pd, |d| {
            if !s.staged_paint && surface_shown(surface) && d.damage.ready(s.shm) {
                if !stage { d.damage.clear(s.shm); }
                true
            } else {
                // Latch the first empty poll even when later events arrive.
                d.input_idle = true;
                false
            }
        }).unwrap_or(false) {
            break (WM_PAINT, 0, 0);
        }
        // A registered child has its own update region. Staged messages
        // stay in the PE queue until removal or explicit validation.
        if let Some(hwnd) = desktop(pd, |d| {
            d.children.iter().find(|c| {
                c.hwnd.wrapping_sub(s.control_base) < CONTROL_LIMIT &&
                    !c.staged_paint && d.damage.ready(c.hwnd) &&
                    surface_shown(surface) && child_shown(&d.children, c)
            }).map(|c| c.hwnd)
        }).flatten() {
            let result = copy_message(ptr, hwnd, WM_PAINT, 0, 0);
            if result == 1 {
                desktop(pd, |d| {
                    if !stage {
                        d.damage.clear(hwnd);
                    } else if let Some(child) = d.children.iter_mut().find(|c| c.hwnd == hwnd) {
                        child.staged_paint = true;
                    }
                });
            }
            return result;
        }
        if !blocking {
            return 2; // No native event available.
        }
        if scheduler::user_retirement_requested() {
            return 0;
        }
        crate::syscall::handlers::sys_sleep(5);
    };
    let result = copy_message(ptr, target, message, w, l);
    if result == 1 && stage && message == WM_PAINT {
        state(pd, s.shm, |window| window.staged_paint = true);
    }
    result
}

fn copy_message(ptr: u64, window: u32, message: u32, w: u32, l: u32) -> u64 {
    let mut msg = [0u8; 48];
    if message != 0x12 {
        msg[..4].copy_from_slice(&window.to_le_bytes());
    }
    msg[8..12].copy_from_slice(&message.to_le_bytes());
    msg[16..20].copy_from_slice(&w.to_le_bytes());
    msg[24..28].copy_from_slice(&l.to_le_bytes());
    if !helpers::copy_to_user_bytes(ptr, &msg, 48) {
        return u32::MAX as u64;
    }
    (message != 0x12) as u64
}

// Renderers may run outside the HWND owner thread. Never use that thread's
// command slot, dispatch guest callbacks, or access another process's DC.
fn renderer_child(pd: u64, nr: u32, regs: &SyscallRegs) -> Option<u64> {
    let hwnd = u32::try_from(regs.r10).ok()?;
    let (root, bounds) = desktop(pd, |d| {
        let c = d.children.iter().find(|c| c.hwnd == hwnd)?;
        let w = d.windows.iter().find(|w| w.owner == c.owner &&
            hwnd.wrapping_sub(w.control_base) < CONTROL_LIMIT && w.host != 0 &&
            !w.close_sent && w.quit.is_none())?;
        Some((*w, c.bounds))
    })??;
    // The mode travels with each frame, whichever thread presents it.
    if nr == CHILD_LAYER {
        desktop(pd, |d| {
            if let Some(child) = d.children.iter_mut().find(|c| c.hwnd == hwnd) {
                child.pixel_alpha = regs.rdx == 4;
            }
        });
    }
    if root.owner == scheduler::current_tid() {
        // The owner can use the same single-publication path for large
        // custom child images instead of synchronously staging every strip.
        // Leave small images and older hosts on the existing command path.
        if nr == CONTROL_PIXELS && regs.rdx.saturating_mul(regs.r8) > (TEXT_CAP / 4) as u64 {
            return publish_child_frame(pd, root, hwnd, regs);
        }
        return None;
    }
    match nr {
        GET_DC => Some(regs.r10),
        GET_RECT => Some(copy_rect(regs.rdx, 0, 0, bounds[2] as u32, bounds[3] as u32)),
        CONTROL_PIXELS => Some(publish_child_frame(pd, root, hwnd, regs).unwrap_or(0)),
        // The other modes need the host, which only the owner may ask.
        CHILD_LAYER => Some((regs.rdx == 4) as u64),
        _ => None,
    }
}

/// A child may be larger than its root and the buffer of it. Its picture then
/// goes to the host in parts.
fn publish_child_frame(pd: u64, root: WindowState, hwnd: u32, regs: &SyscallRegs) -> Option<u64> {
    let (w, h) = (u32::try_from(regs.rdx).ok()?, u32::try_from(regs.r8).ok()?);
    let most = child_frame_rows(w, h, root.capacity)?;
    let mut top = 0;
    while top < h {
        let rows = most.min(h - top);
        let bytes = (w * rows * 4) as usize;
        let part = ChildPart { hwnd, height: h, top };
        let sent = helpers::copy_user_bytes(regs.r9.wrapping_add((top * w * 4) as u64), bytes, root.capacity - PIXELS)
            .and_then(|pixels| publish_worker_frame(pd, root, Some(part), w, rows, &pixels, false, false));
        if sent.is_none() {
            let me = scheduler::current_tid();
            desktop(pd, |d| {
                d.windows.iter_mut().filter(|w| w.child_sender == me).for_each(|w| w.child_sender = 0);
            });
            return None;
        }
        top += rows;
    }
    Some(1)
}

/// The rows of a child picture from `top` on. `height` is that of all.
#[derive(Copy, Clone)]
struct ChildPart {
    hwnd: u32,
    height: u32,
    top: u32,
}

/// Whether to wait longer until the host takes the previous picture. It can be
/// late for long, when programs keep every processor busy or while it shows a
/// dialog. Presenting never fails on Windows for that, and programs give up or
/// stay dark when it does. Only the end of the host or of the caller counts.
fn host_may_take(host: u32) -> bool {
    host != 0 && scheduler::thread_exists(host) && !scheduler::user_retirement_requested()
}

/// Copy a root picture into the buffer of its window and publish it. The caller
/// has the buffer for itself (FRAME_WRITING).
///
/// # Safety
/// The buffer has room for `w` x `h` pixels, and each row of the picture is
/// readable and outside of the buffer.
unsafe fn publish_root(address: u64, w: u32, h: u32, row: impl Fn(usize) -> *const u32) {
    let surface = &*(address as *const Surface);
    let size = w | (h << 16);
    let known = surface.frame_base.swap(size, Ordering::Relaxed) == size;
    let dest = (address as usize + PIXELS) as *mut u32;
    let area = libwxeui::change::copy_changed(dest, w as usize, h as usize, known, row);
    surface.frame_area.store(area, Ordering::Relaxed);
    surface.frame_size.store(size, Ordering::Relaxed);
    surface.frame_ready.store(FRAME_ROOT, Ordering::Release);
}

// A rendering thread can hold a window DC while the UI thread resizes
// or destroys the window. Snapshot caller pixels outside the desktop lock,
// then validate the live target under that lock before each publication.
fn publish_worker_frame(
    pd: u64,
    root: WindowState,
    child: Option<ChildPart>,
    w: u32,
    h: u32,
    pixels: &[u8],
    bottom_up: bool,
    layer: bool,
) -> Option<u64> {
    let len = PIXELS + pixels.len();
    let me = scheduler::current_tid();
    let news = super::waits::News::of_thread(me);
    while host_may_take(root.host) {
        let seen = news.count();
        if !helpers::is_user_range_writable(root.address, len as u64) {
            return None;
        }
        // Recheck the live mapping and the child after each sleep. The owner
        // removes the root under this lock before unmapping its shared buffer.
        let result = desktop(pd, |d| {
            if !d.windows.iter().any(|live| live.shm == root.shm && live.owner == root.owner &&
                live.address == root.address && live.capacity >= len &&
                (child.is_some() || (live.width == w && live.height == h)) &&
                !live.close_sent && live.quit.is_none()) ||
                child.is_some_and(|part| !d.children.iter().any(|c| c.hwnd == part.hwnd && c.owner == root.owner))
            {
                return None;
            }
            let surface = unsafe { &*(root.address as *const Surface) };
            if surface.closed.load(Ordering::Acquire) != 0 {
                return None;
            }
            // Once a program supplies the opacity, ordinary drawing is ignored.
            if child.is_none() && !layer && surface.layered.load(Ordering::Relaxed) != 0 {
                return Some(1);
            }
            // CreateWindow may return while wxeui is still negotiating
            // the caption. Let the host initialize before its first frame.
            if surface.frame_protocol.load(Ordering::Acquire) != 1 {
                return Some(0);
            }
            let live = d.windows.iter_mut().find(|live| live.shm == root.shm)?;
            // The parts of one child picture follow each other. The sender always
            // comes back from here, even when it is to end.
            let others = child.is_some() && live.child_sender != 0 && live.child_sender != me;
            if others || surface.frame_ready.compare_exchange(0, FRAME_WRITING,
                Ordering::Acquire, Ordering::Relaxed).is_err()
            {
                live.frame_waiter = me;
                return Some(0);
            }
            if layer { surface.layered.store(1, Ordering::Relaxed); }
            let Some(part) = child else {
                let stride = w as usize * 4;
                unsafe {
                    publish_root(root.address, w, h, |y| {
                        let y = if bottom_up { h as usize - 1 - y } else { y };
                        pixels[y * stride..][..stride].as_ptr() as *const u32
                    });
                }
                return Some(1);
            };
            surface.frame_base.store(0, Ordering::Relaxed);
            let dest = (root.address as usize + PIXELS) as *mut u8;
            unsafe { core::ptr::copy_nonoverlapping(pixels.as_ptr(), dest, pixels.len()); }
            surface.frame_child.store(part.hwnd, Ordering::Relaxed);
            surface.frame_size.store(w | (part.height << 16), Ordering::Relaxed);
            surface.frame_rows.store(part.top | (h << 16), Ordering::Relaxed);
            live.child_sender = if part.top + h < part.height { me } else { 0 };
            let alpha = d.children.iter().any(|c| c.hwnd == part.hwnd && c.pixel_alpha);
            surface.frame_ready.store(if alpha { FRAME_CHILD_ALPHA } else { FRAME_CHILD }, Ordering::Release);
            Some(1)
        })??;
        if result == 1 {
            host_news::tell_host(root.host);
            return Some(result);
        }
        news.wait(seen, 2);
    }
    None
}

/// An entire BI_RGB 32-bit DIB that covers the client area.
struct Dib {
    bits: u64,
    width: u32,
    height: u32,
    bottom_up: bool,
}

impl Dib {
    /// Copy the part inside a `w` x `h` client area. Keeps the row order.
    fn client_pixels(&self, w: u32, h: u32) -> Option<Vec<u8>> {
        let (row, pitch) = (w as usize * 4, self.width as u64 * 4);
        // The upper edge of the image is at the end of a bottom-up DIB.
        let first = if self.bottom_up { (self.height - h) as u64 } else { 0 };
        let start = self.bits + first * pitch;
        if self.width == w {
            return helpers::copy_user_bytes(start, row * h as usize, row * h as usize);
        }
        let mut out = Vec::new();
        out.try_reserve_exact(row * h as usize).ok()?;
        for y in 0..h as u64 {
            out.extend_from_slice(&helpers::copy_user_bytes(start + y * pitch, row, row)?);
        }
        Some(out)
    }
}

/// SetDIBitsToDevice for an entire DIB at the origin. A DIB larger than the
/// client area is clipped, as a window DC does. The sign of biHeight
/// distinguishes a top-down DIB from Windows' default bottom-up format.
fn dib_source(s: WindowState, regs: &SyscallRegs) -> Option<Dib> {
    if s.width == 0 || s.height == 0 || surface_size(s.width, s.height)? > s.capacity {
        return None;
    }
    let bits = stack_arg(regs, 10)?;
    let info = helpers::copy_user_bytes(stack_arg(regs, 11)?, 20, 20)?;
    let field = |i: usize| u32::from_le_bytes(info[i..i + 4].try_into().unwrap());
    let h = field(8) as i32;
    let (width, height) = (field(4), h.unsigned_abs());
    if regs.rdx as u32 != 0
        || regs.r8 as u32 != 0
        || regs.r9 as u32 != width
        || stack_arg(regs, 5)? as u32 != height
        || stack_arg(regs, 6)? as u32 != 0
        || stack_arg(regs, 7)? as u32 != 0
        || stack_arg(regs, 8)? as u32 != 0
        || stack_arg(regs, 9)? as u32 != height
        || stack_arg(regs, 12)? as u32 != 0
        || field(0) < 40
        || !(s.width..=32767).contains(&width)
        || !(s.height..=32767).contains(&height)
        || field(12) != 0x00200001
        || field(16) != 0
    {
        return None;
    }
    let stride = s.width as usize * 4;
    let bytes = stride * s.height as usize;
    let source = width as u64 * 4 * height as u64;
    let dest = s.address + PIXELS as u64;
    if !helpers::is_user_range_accessible(bits, source)
        || !helpers::is_user_range_accessible(dest, bytes as u64)
        || (bits < dest + bytes as u64 && bits + source > s.address)
    {
        return None;
    }
    Some(Dib { bits, width, height, bottom_up: h > 0 })
}

fn blit(s: WindowState, regs: &SyscallRegs, surface: &Surface) -> Option<u64> {
    let dib = dib_source(s, regs)?;
    let pitch = dib.width as usize * 4;
    while host_may_take(s.host) {
        if surface.closed.load(Ordering::Acquire) != 0 {
            return None;
        }
        let ready = if surface.frame_protocol.load(Ordering::Acquire) == 1 {
            surface.frame_ready.compare_exchange(0, FRAME_WRITING,
                Ordering::Acquire, Ordering::Relaxed).is_ok()
        } else {
            surface.frame_ready.load(Ordering::Acquire) == 0
        };
        if ready {
            unsafe {
                publish_root(s.address, s.width, s.height, |y| {
                    let y = if dib.bottom_up { dib.height as usize - 1 - y } else { y };
                    (dib.bits as usize + y * pitch) as *const u32
                });
            }
            host_news::tell_host(s.host);
            return Some(dib.height as u64);
        }
        host_news::wait_frame(surface);
    }
    None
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
    // Helper HWNDs are local to the current address space.
    let index = (handle - HELPER_BASE) as usize;
    let table = WXE_PROCESSES.lock();
    table.iter().find(|p| p.pd == pd)
        .and_then(|p| p.helper_windows.get(index))
        .and_then(|window| *window)
        .map_or(0, |window| window.owner)
}

/// WxeGpuFill(pixels, pitch_bytes, height, RECT*, bgra). A failed call
/// requests software fallback. Never submit the PE's pointer to a driver.
fn gpu_fill(regs: &SyscallRegs) -> Option<bool> {
    use crate::drivers::gpu::{fill::Fill, probe_renderer, with_renderer};
    use libgpu_abi::{grid, GPU_COMPUTE_GRID};
    let (pixels, pitch, height) = (regs.r10, regs.rdx as u32, regs.r8 as u32);
    let bytes = helpers::copy_user_bytes(regs.r9, 16, 16)?;
    let rect = core::array::from_fn(|i| {
        u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
    });
    let fill = Fill::new(pitch, height, rect)?;
    let color = stack_arg(regs, 5)? as u32;
    if probe_renderer(|g| g.compute_caps())? & GPU_COMPUTE_GRID == 0
        || !helpers::is_user_range_writable(pixels, pitch as u64 * height as u64)
    {
        return None;
    }
    Some(fill.render(
        color,
        |job, data| with_renderer(|g| g.compute_grid(job, data)) == Some(true),
        |offset, row| helpers::copy_to_user_bytes(pixels + offset as u64, row, grid::MAX_BYTES),
    ))
}

#[cfg(target_arch = "x86_64")]
pub(super) fn dispatch(nr: u32, regs: &SyscallRegs) -> u64 {
    let Some(pd) = current_process_pd() else {
        return 0;
    };
    if nr == MAP_VIRTUAL_KEY {
        return keys::map(regs.r10 as u32, regs.rdx as u32) as u64;
    }
    // Keep legacy callers on the original per-process context. New clients
    // use an independently owned context for each simultaneous VkInstance.
    let (nr, instance) = if nr == VENUS_INSTANCE {
        let slot = regs.r9 as u32;
        let op = match (stack_arg(regs, 5).map(|v| v as u32), slot) {
            (Some(0), 0) | (Some(1), 1..) => {
                return crate::drivers::gpu::with_renderer(|g| g.venus_instance(slot)).unwrap_or(0) as u64;
            }
            (_, 0) => return 0,
            (Some(2), _) => VENUS_MAP,
            (Some(3), _) => VENUS_CONTROL,
            (Some(4), _) => VENUS_MEMORY,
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
        return crate::syscall::handlers::sys_gpu_3d_query(6, regs.r10, regs.rdx) as u64;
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
        return clipboard::dispatch(regs);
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
        CREATE_STATUS_W => regs.r8,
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
        s = input_window(pd).unwrap_or(s);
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
        } else if (HELPER_BASE..HELPER_BASE + HELPER_LIMIT as u64).contains(&handle) {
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
        return get_message(pd, s, regs.r10, false);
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
        if (HELPER_BASE..HELPER_BASE + HELPER_LIMIT as u64).contains(&handle) {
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
        // A child of another process's window needs a native host of its own.
        let foreign = regs.r9 & 0x4000_0000 != 0
            && scheduler::current_thread_abi() != crate::task::abi::AbiPersonality::WindowsI386
            && stack_arg(regs, 9).is_some_and(|parent| peers::is_foreign(pd, parent));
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
        return get_message(pd, s, arg, true);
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
                            let children = &d.children;
                            if let Some(w) = d.windows.iter_mut().find(|w| {
                                w.shm == s.shm && w.lent != 0 && !children.iter().any(|c| c.hwnd as u64 == w.lent)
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
        KEY_STATE if arg == 0x90 => crate::drivers::input::keyboard::modifiers().num_lock as u64,
        KEY_STATE if arg == 0x14 => crate::drivers::input::keyboard::modifiers().caps_lock as u64,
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
        CREATE_STATUS_W if regs.r8 == s.shm as u64
            || regs.r8.wrapping_sub(s.control_base as u64) < CONTROL_LIMIT as u64 => {
            let text = if regs.rdx == 0 {
                String::new()
            } else {
                let Some(t) = read_wxe_string(regs.rdx, true) else {
                    return 0;
                };
                t
            };
            request(
                surface,
                regs.r8 as u32,
                CREATE_CONTROL,
                &[STATUS, regs.r9 as u32, 0, 0, 0, 0],
                &text,
            )
            .unwrap_or(0) as u64
        }
        CREATE_PROC if arg == s.shm as u64 => {
            if copy_creation(s.creation, regs.rdx) {
                s.procedure
            } else {
                0
            }
        }
        GET_WINDOW if arg == s.shm as u64 => s.procedure,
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
                || msg.checked_add(8).and_then(read_user_u32) != Some(WM_KEYDOWN)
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
            let Some((vk, ch, _, hwnd)) = s.key else {
                return 0;
            };
            if ch == 0
                || ch > 0xffff
                || read_user_u64(arg) != Some(hwnd as u64)
                || arg.checked_add(8).and_then(read_user_u32) != Some(WM_KEYDOWN)
                || arg.checked_add(16).and_then(read_user_u32) != Some(vk)
            {
                return 0;
            }
            state(pd, s.shm, |s| {
                s.key = None;
                s.pending_char = Some((ch, hwnd));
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
