//! Second graphics chip of a notebook that nobody uses. The start menu entry
//! `gpu=rest` lets it sleep. The usual start leaves it as the firmware did,
//! because no real computer has shown yet that it takes this well.

#[path = "spare/check.rs"]
mod check;
#[path = "spare/transition.rs"]
mod transition;

use crate::drivers::{framebuffer, hal, module, pci};

pub(crate) fn rest(params: &str) {
    let mut modes = params.split_whitespace().filter(|s| s.starts_with("gpu="));
    let peek = match (modes.next(), modes.next()) {
        (Some("gpu=peek"), None) => true,
        (Some("gpu=rest"), None) => false,
        _ => return,
    };
    let devices = pci::devices();
    let owner = framebuffer::info()
        .and_then(|fb| fb.gop_owner)
        .filter(|&at| {
            devices
                .iter()
                .any(|d| d.class_code == 3 && (d.bus, d.device, d.function) == at)
        });
    if !peek && owner.is_none() {
        crate::serial_println!(
            "GPU rest: nobody knows which chip shows the picture, both stay awake"
        );
        return;
    }
    let mut saw_other_display = false;
    let bound = hal::drivers();
    for d in devices.iter().filter(|d| d.class_code == 3) {
        let at = (d.bus, d.device, d.function);
        let id = super::adapters::id(d);
        let active = super::GPU_POISONED.load(core::sync::atomic::Ordering::Relaxed) || {
            let gpu = super::GPU.lock();
            super::GPU_POISONED.load(core::sync::atomic::Ordering::Acquire)
                || gpu.display_id == Some(id)
                || gpu.offload_id == Some(id)
                || (gpu.display.is_some() && gpu.display_id.is_none())
                || (gpu.offload.is_some() && gpu.offload_id.is_none())
        };
        let candidate = check::Candidate {
            at,
            owner,
            id: u32::from(d.vendor_id) | u32::from(d.device_id) << 16,
            bound: active
                || module::power::touched(at)
                || super::picture::module_runs(d).is_some()
                || bound.iter().any(|(_, a)| *a == Some(at)),
            shared: d.header_type != 0
                || devices
                    .iter()
                    .any(|p| (p.bus, p.device) == (d.bus, d.device) && p.function != d.function),
        };
        let access = |o, w, v| pci::config_access(d.bus, d.device, d.function, o, w, v);
        if peek {
            let reason = candidate.inspect(|o| access(o, 4, None));
            let state = candidate.sample(|o| access(o, 4, None)).unwrap_or("unknown");
            crate::serial_println!(
                "GPU check {:02x}:{:02x}.{} {:04x}:{:04x} {} later_pm={}",
                d.bus,
                d.device,
                d.function,
                d.vendor_id,
                d.device_id,
                reason,
                state
            );
            continue;
        }
        if Some(at) == owner {
            continue;
        }
        saw_other_display = true;
        if let Some(reason) = candidate.exclusion() {
            crate::serial_println!(
                "GPU rest: {:02x}:{:02x}.{} {:04x}:{:04x} skipped ({})",
                d.bus,
                d.device,
                d.function,
                d.vendor_id,
                d.device_id,
                reason
            );
            continue;
        }
        let result = access(4, 4, None)
            .filter(|v| *v != u32::MAX)
            .ok_or("no command")
            .and_then(|cmd| check::power(cmd, |o| access(o, 4, None)))
            .and_then(|(cap, express)| {
                transition::sleep(candidate.id, cap, express, access, || {
                    let ticks = crate::arch::hal::timer_frequency_hz() as u32 / 50 + 1;
                    crate::task::scheduler::sleep_until(
                        crate::arch::hal::timer_current_ticks().wrapping_add(ticks),
                    );
                })
            });
        crate::serial_println!(
            "GPU rest: {:02x}:{:02x}.{} {:04x}:{:04x} {}",
            d.bus,
            d.device,
            d.function,
            d.vendor_id,
            d.device_id,
            result.err().unwrap_or("sleeps")
        );
    }
    if !peek && !saw_other_display {
        crate::serial_println!("GPU rest: no other PCI display function");
    }
}
