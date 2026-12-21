//! Single-owner transport worker. Advertise only receive-only radio control
//! after a completed hardware sweep. Never register an Ethernet data slot.
use super::{
    ax200::{scan::Transport, Bus, Info},
    preflight::Result,
};
use crate::{arch::x86::pit, net::wifi, sync::spinlock::Spinlock, task::scheduler};
use libwifi::WifiSecurity;

struct Passive(Spinlock<Option<u64>>);
static RADIO: Passive = Passive(Spinlock::new(None));
impl wifi::Radio for Passive {
    fn scan(&self, id: u64) -> bool {
        let mut active = self.0.lock();
        if active.is_some() {
            return false;
        }
        *active = Some(id);
        true
    }
    fn supports(&self, _: WifiSecurity) -> bool {
        false
    }
    fn join(&self, _: u64, _: &wifi::BssInfo, _: &[u8]) -> bool {
        false
    }
    fn cancel(&self, id: u64) {
        let mut active = self.0.lock();
        if *active == Some(id) {
            *active = None
        }
    }
}
fn pause(ticks: u32) {
    scheduler::sleep_until(pit::get_ticks().wrapping_add(ticks));
}
fn drain(bus: &mut impl Bus, rings: &mut Transport<'_>, generation: Option<u64>) -> Result<u32> {
    let mut received = 0u32;
    let start = pit::elapsed_100ns();
    while rings.busy() {
        if pit::elapsed_100ns().wrapping_sub(start) > 40_000_000 {
            return Err("AX201 scan timeout");
        }
        rings.pump(bus, |frame, rssi, ch| {
            received = received.saturating_add(1);
            if let Some(id) = generation {
                wifi::report_bss(id, frame, rssi, ch)
            }
        })?;
        if rings.busy() {
            pause(2)
        }
    }
    Ok(received)
}
fn serve(bus: &mut impl Bus, rings: &mut Transport<'_>) -> Result<()> {
    loop {
        let id = *RADIO.0.lock();
        if let Some(generation) = id {
            rings.begin(bus)?;
            drain(bus, rings, id)?;
            {
                let mut active = RADIO.0.lock();
                if *active == id {
                    *active = None
                }
            }
            wifi::complete_scan(generation);
        } else {
            rings.pump(bus, |_, _, _| {})?;
            pause(25);
        }
    }
}
pub(super) fn run(bus: &mut impl Bus, rings: &mut Transport<'_>, info: Info) -> Result<()> {
    let result = (|| {
        rings.configure(bus, info)?;
        drain(bus, rings, None)?;
        rings.begin(bus)?;
        let received = drain(bus, rings, None)?;
        if !wifi::attach(&RADIO) {
            return Err("another radio already selected");
        }
        super::BOOT_BEACONS.store(received, core::sync::atomic::Ordering::Release);
        bus.phase(6);
        crate::serial_println!("Intel AX201: passive scan complete, receive-only radio ready");
        let result = serve(bus, rings);
        wifi::detach(&RADIO);
        *RADIO.0.lock() = None;
        result
    })();
    if result.is_err() {
        bus.phase(5)
    }
    result
}
