//! Fetch COLORREFs from the same anyUI palette as the native WXE window.
use super::*;

// Before a window exists, ask a windowless anyUI host for all colors in
// one round trip. Cache only in this PE process and for this theme mode.
fn query(owner: u32, mode: u32) -> Option<[u32; SYSTEM_COLOR_COUNT]> {
    let size = core::mem::size_of::<SystemColors>();
    let region = shm::create(size, owner)?;
    let address = shm::map_into_current(region);
    if address == 0 {
        shm::destroy(region, owner);
        return None;
    }
    let result = (|| {
        let args = alloc::format!("wxeui colors {region} {owner}");
        let host = crate::task::loader::load_and_run_with_args("/System/bin/wxeui", "wxeui", &args)
            .ok()?;
        for _ in 0..2000 {
            if scheduler::try_waitpid(host) != u32::MAX - 1 {
                if !helpers::is_user_range_accessible(address, size as u64) {
                    return None;
                }
                let source = unsafe { &*(address as *const SystemColors) };
                return (source.mode.load(Ordering::Acquire) == mode).then(|| {
                    core::array::from_fn(|i| source.values[i].load(Ordering::Relaxed) & 0xffffff)
                });
            }
            crate::syscall::handlers::sys_sleep(1);
        }
        None
    })();
    shm::unmap_from_current(region);
    shm::destroy(region, owner);
    result
}

pub(super) fn color(pd: u64, s: WindowState, index: usize) -> Option<u32> {
    if index >= SYSTEM_COLOR_COUNT || index == 25 {
        return None;
    }
    // Most programs ask for these first. They need no host.
    if let Some(color) = libwxeui::fixed_colors::fixed_color(index) {
        return Some(color);
    }
    let mode = 1 + crate::task::dll::ui_is_light() as u32;
    if s.address != 0 && helpers::is_user_range_accessible(s.address, PIXELS as u64) {
        let palette = &unsafe { &*(s.address as *const Surface) }.palette;
        if palette.mode.load(Ordering::Acquire) == mode {
            return Some(palette.values[index].load(Ordering::Relaxed) & 0xffffff);
        }
    }
    if let Some(value) = desktop(pd, |d| {
        d.colors
            .as_ref()
            .and_then(|(theme, c)| (*theme == mode).then_some(c[index]))
    })? {
        return Some(value);
    }
    let colors = query(scheduler::current_tid(), mode)?;
    desktop(pd, |d| d.colors = Some((mode, colors)))?;
    Some(colors[index])
}
