//! CreateWindowEx for top-level windows: the shared surface, the host process and the first size.

use super::*;

pub(super) const WS_CAPTION: u32 = 0x00c0_0000;

pub(super) fn creation_data(regs: &SyscallRegs, width: u32, height: u32) -> Option<[u64; 10]> {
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

pub(super) fn create(pd: u64, regs: &SyscallRegs, wide: bool, s: WindowState) -> Option<u64> {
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
    // Message-only windows above need no host. A drawable window needs
    // the compositor, whose boot library is absent in text mode.
    if crate::syscall::handlers::sys_desktop_session(8) == 0 {
        if desktop(pd, |d| !core::mem::replace(&mut d.reported_no_desktop, true)) == Some(true) {
            crate::syscall::handlers::write_fd_kernel(
                2,
                b"wxe run: This program needs a graphical desktop to open a window.\n",
            );
        }
        write_user_u32(last_error_address(), 1459); // ERROR_REQUIRES_INTERACTIVE_WINDOWSTATION
        return None;
    }
    if s.host != 0 && desktop(pd, |d| {
        d.windows.iter().filter(|w| w.owner == s.owner && w.quit.is_none()).count()
    })? >= MAX_THREAD_ROOTS {
        write_user_u32(last_error_address(), 1158); // ERROR_NO_MORE_USER_HANDLES
        return None;
    }
    // A negative size counts as none.
    width = (width as i32).max(0) as u32;
    height = (height as i32).max(0) as u32;
    // Only a child of a window of another process or thread gets here with WS_CHILD.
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
