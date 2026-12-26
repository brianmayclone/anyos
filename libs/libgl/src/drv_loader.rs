//! Application-level driver lifetime. The compositor uses the same
//! driver loader in its own process with an independent graphics context.
pub use libgpu::{DrvAttrib, GpuDrv};

static mut DRV: Option<GpuDrv> = None;

/// Get a reference to the loaded GPU driver. Returns `None` if no driver is loaded.
pub fn drv() -> Option<&'static GpuDrv> {
    unsafe { DRV.as_ref() }
}

/// Check if a GPU driver is loaded and active.
pub fn is_loaded() -> bool {
    unsafe { DRV.is_some() }
}

/// Unload the GPU driver (calls drv_deinit).
pub fn deinit() {
    unsafe {
        if let Some(ref d) = DRV {
            (d.drv_deinit)();
        }
        DRV = None;
    }
}

pub fn init(width: u32, height: u32) -> bool {
    start(libgpu::load_vulkan(), width, height) || start(libgpu::load(), width, height)
}

fn start(driver: Option<GpuDrv>, width: u32, height: u32) -> bool {
    let Some(driver) = driver else { return false; };
    // A direct-screen-only driver bypasses window placement and leaves
    // the application canvas empty.
    if driver.drv_readback.is_none() || (driver.drv_init)(width, height) == 0 {
        return false;
    }
    unsafe { DRV = Some(driver); }
    true
}
