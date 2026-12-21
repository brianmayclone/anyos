//! Private x86-64 LXE Mesa ABI. syscall(0x4159564e, a, b, c, slot, op, 0).
//! Zero means unavailable or rejected. No raw submissions or exported handles.
//! Slots and non-inheritable mappings belong to this address space. As for WXE,
//! closing an instance retires its rings. The final process teardown releases
//! the backing blobs once no thread can still access their mappings.
use super::handlers::{self, helpers};
use crate::drivers::gpu;
use crate::task::{abi::AbiPersonality, capabilities::CAP_DISPLAY, scheduler};

pub(super) fn dispatch([a, b, c, slot, op, reserved]: [u64; 6]) -> u64 {
    // Android also falls through to the Linux dispatcher. This extension
    // is only available to native 64-bit LXE processes with a display grant.
    if reserved != 0
        || scheduler::current_thread_abi() != AbiPersonality::LinuxX86_64
        || scheduler::current_thread_capabilities() & CAP_DISPLAY == 0
    {
        return 0;
    }
    let Some(pd) = scheduler::current_thread_page_directory() else {
        return 0;
    };
    if pd.as_u64() == 0 || pd.as_u64() != crate::memory::virtual_mem::current_cr3() & !0xfff {
        return 0;
    }
    let Ok(slot) = u32::try_from(slot) else {
        return 0;
    };
    match (op, slot) {
        (7, 0) if b == 256 && c == 0 => handlers::sys_gpu_3d_query(6, a, b) as u64,
        (0, 0) | (1, 1..) if [a, b, c] == [0; 3] => {
            gpu::with_renderer(|g| g.venus_instance(slot)).unwrap_or(0) as u64
        }
        (2, 1..) | (4, 1..) => {
            // MAP uses a protocol buffer. MEMORY imports a VkDeviceMemory
            // object from the caller's own host context, never a guest FD.
            let limit = if op == 2 { 4 << 20 } else { 256 << 20 };
            if (op == 2) != (c == 0)
                || a == 0
                || a > limit
                || !helpers::is_user_range_writable(b, 4)
            {
                return 0;
            }
            let Some((addr, id)) =
                gpu::with_renderer(|g| g.venus_map(slot, a as u32, c, None)).flatten()
            else {
                return 0;
            };
            if helpers::copy_to_user_bytes(b, &id.to_le_bytes(), 4) {
                addr
            } else {
                0
            }
        }
        (3, 1..) if c == 0 && matches!(b, 16 | 24 | 140) => {
            // Snapshot before taking the GPU lock. The shared transport
            // checks opcode, layout, ring, resource and context ownership.
            let Some(data) = helpers::copy_user_bytes(a, b as usize, 140) else {
                return 0;
            };
            let mut words = [0u32; 35];
            for (dst, bytes) in words.iter_mut().zip(data.chunks_exact(4)) {
                *dst = u32::from_le_bytes(bytes.try_into().unwrap());
            }
            (gpu::with_renderer(|g| g.venus_control(slot, &words[..b as usize / 4])) == Some(true))
                as u64
        }
        _ => 0,
    }
}
