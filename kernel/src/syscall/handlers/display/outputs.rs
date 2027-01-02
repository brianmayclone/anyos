//! Build the display list and assign settings keys under the GPU mutex.
use super::DisplayInfoFfi;
use crate::drivers::gpu::GpuDriver;
use core::sync::atomic::Ordering;

pub(super) fn snapshot(g: &mut dyn GpuDriver, buf_count: u32) -> alloc::vec::Vec<DisplayInfoFfi> {
    // A short user buffer must not make other outputs look disconnected.
    use crate::drivers::gpu::MAX_OUTPUTS;
    let total = g.display_count().min(MAX_OUTPUTS as u32);
    let mut connected = [(0, 0); MAX_OUTPUTS];
    let mut count = 0;
    let mut entries: alloc::vec::Vec<DisplayInfoFfi> =
        alloc::vec![DisplayInfoFfi::default(); total as usize];
    for i in 0..total {
        let info = match g.output_info(i) {
            Some(v) => v,
            None => continue,
        };
        let mut e = DisplayInfoFfi::default();
        e.id = info.id;
        if i == crate::drivers::gpu::PRIMARY_OUTPUT.load(Ordering::Relaxed) {
            e.flags |= 1;
        }
        e.connected = if info.connected { 1 } else { 0 };
        if let Some(m) = info.current_mode {
            e.current_w = m.width;
            e.current_h = m.height;
            e.refresh_mhz = m.refresh_mhz;
            e.bpp = m.bpp as u32;
        }
        if let Some(m) = info.preferred_mode {
            e.preferred_w = m.width;
            e.preferred_h = m.height;
            if e.refresh_mhz == 0 {
                e.refresh_mhz = m.refresh_mhz;
            }
        }
        e.physical_mm = (info.physical_mm.0 as u32) | ((info.physical_mm.1 as u32) << 16);
        // A virtual connector can lack EDID entirely. Give it a stable
        // key across mode changes so displayd can persist its settings.
        // Leave disconnected entries at zero so rollback cannot address a live twin.
        if info.connected {
            e._reserved = [info.edid_hash as u32, (info.edid_hash >> 32) as u32];
            let hash = if info.edid_hash == 0 {
                let key = crate::drivers::gpu::output::edid_hash(g.name().as_bytes());
                (key & !0xff) | 0x80 | i as u64
            } else {
                info.edid_hash
            };
            connected[count] = (info.id, hash);
            count += 1;
        }
        e.manufacturer = u32::from_le_bytes(info.manufacturer);
        if let Some(target) = info.mirror_of {
            e.flags |= 2;
            e.mirror_of = target;
        } else {
            e.mirror_of = u32::MAX;
        }
        entries[i as usize] = e;
    }
    let keys = crate::drivers::gpu::settings_keys(&connected[..count]);
    for (entry, key) in entries.iter_mut().filter(|e| e.connected != 0).zip(keys) {
        entry.edid_hash = key;
    }
    entries.truncate(buf_count as usize);
    entries
}

/// A list that is built where `pattern` was before.
#[cfg(feature = "kunit")]
pub(crate) fn display_list_in_used_memory(pattern: u8) -> alloc::vec::Vec<DisplayInfoFfi> {
    struct Screen;
    impl GpuDriver for Screen {
        fn name(&self) -> &str {
            "test"
        }
        fn set_mode(&mut self, _: u32, _: u32, _: u32) -> Option<(u32, u32, u32, u32)> {
            None
        }
        fn get_mode(&self) -> (u32, u32, u32, u32) {
            (1024, 768, 4096, 0)
        }
    }
    for _ in 0..8 {
        let mut used = alloc::vec::Vec::<DisplayInfoFfi>::with_capacity(1);
        // SAFETY: the vector has room for one entry.
        unsafe { used.as_mut_ptr().cast::<u8>().write_bytes(pattern, core::mem::size_of::<DisplayInfoFfi>()) };
        core::hint::black_box(&used);
    }
    snapshot(&mut Screen, 1)
}
