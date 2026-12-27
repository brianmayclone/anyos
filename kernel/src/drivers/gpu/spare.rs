//! Second graphics chip of a notebook that nobody uses. The start menu entry
//! `gpu=rest` lets it sleep. The usual start leaves it as the firmware did,
//! because no real computer has shown yet that it takes this well.

use crate::drivers::{framebuffer, hal, module, pci};

/// Sleep state of a PCI function that keeps its registers' addresses alive
const D3: u32 = 3;

pub(crate) fn rest(params: &str) {
    if !params.split_whitespace().any(|word| word == "gpu=rest") {
        return;
    }
    let Some(owner) = framebuffer::info().and_then(|fb| fb.gop_owner) else {
        crate::serial_println!("GPU rest: nobody knows which chip shows the picture, both stay awake");
        return;
    };
    let mut found = false;
    for d in pci::devices().iter().filter(|d| d.class_code == 3 && d.header_type & 0x7f == 0) {
        let at = (d.bus, d.device, d.function);
        // The chip inside the processor is on bus 0 and saves power by itself.
        if at == owner || d.bus == 0 || module::power::covers(at) || hal::drivers().iter().any(|(_, a)| *a == Some(at)) {
            continue;
        }
        found = true;
        let state = match sleep(d) {
            Ok(()) => "sleeps",
            Err(why) => why,
        };
        crate::serial_println!(
            "GPU rest: {:02x}:{:02x}.{} {:04x}:{:04x} {}", d.bus, d.device, d.function, d.vendor_id, d.device_id, state
        );
    }
    if !found {
        crate::serial_println!("GPU rest: no second graphics chip");
    }
}

fn sleep(d: &pci::PciDevice) -> Result<(), &'static str> {
    let access = |o, w, v| pci::config_access(d.bus, d.device, d.function, o, w, v);
    let power = pci::capability(d, 1).ok_or("has no sleep state")? + 4;
    let now = access(power, 2, None).filter(|&v| v != 0xffff).ok_or("does not answer")?;
    if now & 3 == D3 {
        return Err("sleeps already");
    }
    // No memory access of its own while it falls asleep. Bit 15 would clear a
    // wake-up that is still wanted.
    let command = access(4, 2, None).ok_or("does not answer")?;
    access(4, 2, Some(command & !4));
    access(power, 2, Some(now & !0x8003 | D3));
    let ticks = crate::arch::hal::timer_frequency_hz() as u32 / 50 + 1; // the bus asks for 10 ms
    crate::task::scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(ticks));
    if access(power, 2, None).is_some_and(|v| v & 3 == D3) {
        Ok(())
    } else {
        access(4, 2, Some(command));
        Err("does not fall asleep")
    }
}
