//! The last picture when nobody else has drawn one: the logo as during the
//! start. The compositor draws its own, see `farewell.rs` there.

/// Ensure we're using the kernel page tables so the framebuffer is accessible.
fn ensure_kernel_cr3() {
    #[cfg(target_arch = "x86_64")]
    {
        let kernel_cr3 = crate::memory::virtual_mem::kernel_cr3();
        let current_cr3: u64;
        unsafe {
            core::arch::asm!("mov {}, cr3", out(reg) current_cr3);
        }
        if current_cr3 != kernel_cr3 {
            unsafe {
                core::arch::asm!("mov cr3, {}", in(reg) kernel_cr3);
            }
        }
    }
}

/// Other processors are halted here. One of them may hold the graphics lock,
/// so it is never waited for.
pub fn show() {
    ensure_kernel_cr3();
    let Some(fb) = crate::drivers::framebuffer::info() else { return };
    #[cfg(target_arch = "x86_64")]
    {
        let mut guard = crate::drivers::gpu::try_lock_gpu();
        let gpu = guard.as_mut().and_then(|g| g.as_mut());
        let (width, height, pitch) = match &gpu {
            Some(gpu) => {
                let (width, height, pitch, _) = gpu.get_mode();
                (width, height, pitch)
            }
            None => (fb.width, fb.height, fb.pitch),
        };
        super::boot_console::draw_logo(fb.addr as u64, pitch, width, height);
        // VMware SVGA and VirtIO show nothing without it.
        if let Some(gpu) = gpu {
            gpu.update_rect(0, 0, width, height);
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    super::boot_console::draw_logo(fb.addr as u64, fb.pitch, fb.width, fb.height);
}
