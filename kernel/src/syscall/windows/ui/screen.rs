//! The screen as a program sees it: size, mode, DPI, and the frame around the drawable area.

use super::*;

// WXE currently exposes one logical monitor. Some GPU drivers enumerate
// modes and read EDID in output_info, so avoid doing so on every poll.
pub(super) fn screen_refresh_hz() -> u32 {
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

pub(super) fn screen_size() -> Option<(u32, u32)> {
    let size = crate::drivers::framebuffer::info().map(|fb| (fb.width, fb.height));
    #[cfg(target_arch = "x86_64")]
    let size = crate::drivers::gpu::with_gpu(|g| g.get_mode())
        .map(|m| (m.0, m.1))
        .or(size);
    size
}

pub(super) fn display_for(pd: u64, s: &WindowState) -> DisplayMetrics {
    s.metrics(screen_size().unwrap_or_default())
        .with_mode(desktop(pd, |d| d.display_mode).flatten())
}

pub(super) const WM_DISPLAYCHANGE: u32 = 0x7e;

/// Select a mode for the calling process. The monitor keeps its signal;
/// the window host stretches a window that fills the mode.
pub(super) fn set_display_mode(pd: u64, native: (u32, u32), packed: u32) -> bool {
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

pub(super) fn thread_policy(d: &Desktop, tid: u32) -> Option<u32> {
    d.thread_dpi.iter().find(|(owner, _)| *owner == tid).map(|(_, scale)| *scale).or(d.dpi_policy)
}

pub(super) fn awareness_context(policy: Option<u32>) -> u64 {
    if policy.unwrap_or_default() == 0 { u64::MAX } else { u64::MAX - 1 }
}

pub(super) fn set_thread_dpi(pd: u64, context: u64) -> u64 {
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

// Win32 exposes the outer bounds for overlapped windows, while anyUI
// allocates and resizes only the drawable area. Keep the two separate.
// Dialog templates and popups use their own client-sized creation path.
#[derive(Clone, Copy, Default)]
pub(super) struct Frame {
    pub(super) side: u32,
    pub(super) top: u32,
    pub(super) bottom: u32,
}

impl Frame {
    pub(super) fn overlapped(metrics: DisplayMetrics, style: u32, ex: u32, menu: bool) -> Self {
        const CAPTION: u32 = 0x00c0_0000;
        // A popup with a caption has the same frame as a normal window.
        if style & (0x4000_0000 | CAPTION) != CAPTION {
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

    pub(super) fn client(self, width: u32, height: u32) -> (u32, u32) {
        (width.saturating_sub(2 * self.side), height.saturating_sub(self.top + self.bottom))
    }

    /// Whether a window region contains the whole title bar.
    pub(super) fn keeps_caption(self, client_width: u32, region: [u32; 4]) -> bool {
        let [l, t, r, b] = region.map(|v| i64::from(v as i32));
        self.top != 0 && l <= 0 && t <= 0 && b >= i64::from(self.top)
            && r >= i64::from(client_width) + 2 * i64::from(self.side)
    }

    /// Edges are signed and may lie outside the window.
    pub(super) fn to_client(self, [l, t, r, b]: [u32; 4]) -> [u32; 4] {
        let shift = |v: u32, by: u32| (v as i32).saturating_sub(by as i32) as u32;
        [shift(l, self.side), shift(t, self.top), shift(r, self.side), shift(b, self.top)]
    }
}

impl WindowState {
    /// Origin of the native host, which follows a lent child.
    pub(super) fn client_origin(&self, surface: &Surface) -> u64 {
        if self.lent != 0 {
            let base = peers::client_origin(self.embedded);
            return base.0 as u32 as u64 | ((base.1 as u32 as u64) << 32);
        }
        self.own_origin(surface)
    }

    pub(super) fn own_origin(&self, surface: &Surface) -> u64 {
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
    pub(super) fn clip_region(&self, surface: &Surface, edges: [u32; 4]) -> Option<[u32; 4]> {
        let native = surface.client_frame.load(Ordering::Acquire) <= 1
            && !borderless_window(surface.window_style.load(Ordering::Acquire),
                                  surface.window_ex_style.load(Ordering::Acquire));
        if native && !self.frame.keeps_caption(self.width, edges) {
            return None;
        }
        Some(self.frame.to_client(edges))
    }

    /// Window of another process that contains this one.
    pub(super) fn container(&self) -> u64 {
        if self.lent == 0 { self.embedded } else { 0 }
    }

    pub(super) fn metrics(&self, screen: (u32, u32)) -> DisplayMetrics {
        DisplayMetrics::new(
            screen,
            crate::task::dll::ui_scale_percent(),
            self.dpi_policy.unwrap_or(100).max(100),
        )
    }
}
