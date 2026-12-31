//! Single-owner firmware worker. Passive boots never register data queues.
//! Client tests require both explicit boot selection and a fresh user join.
#[path = "link.rs"]
mod link;
use super::{
    ax200::{scan::Transport, Bus, Info},
    preflight::Result,
};
use crate::{arch::x86::pit, net::wifi, sync::spinlock::Spinlock, task::scheduler};
use alloc::vec::Vec;
use libwifi::WifiSecurity;
use zeroize::Zeroizing;

type Profile = Option<(super::Radio, Option<[u8; 6]>)>;
struct Control {
    scan: Option<u64>,
    connecting: bool,
    profile: Profile,
    join: Option<(u64, wifi::BssInfo, Zeroizing<Vec<u8>>)>,
}
struct Adapter(Spinlock<Control>);
static RADIO: Adapter = Adapter(Spinlock::new(Control {
    scan: None,
    connecting: false,
    profile: None,
    join: None,
}));
impl wifi::Radio for Adapter {
    fn scan(&self, id: u64) -> bool {
        let mut active = self.0.lock();
        if active.connecting || active.scan.is_some() || active.join.is_some() {
            return false;
        }
        active.scan = Some(id);
        true
    }
    fn supports(&self, sec: WifiSecurity) -> bool {
        matches!(
            sec,
            WifiSecurity::Open
                | WifiSecurity::Wpa2Personal
                | WifiSecurity::Transition
                | WifiSecurity::Wpa3Personal
        )
            && self.0.lock().profile.is_some_and(|(radio, mac)| {
                mac.is_some() && super::ax200_pci::board(&radio).is_ok()
            })
    }
    fn join(&self, id: u64, bss: &wifi::BssInfo, credential: &[u8]) -> bool {
        if !bss.security.accepts(credential)
            || !libwifi::client_channel(bss.channel)
            || !self.supports(bss.security)
        {
            return false;
        }
        let mut active = self.0.lock();
        if active.profile.is_none()
            || active.connecting
            || active.scan.is_some()
            || active.join.is_some()
            || !link::reserve(id)
        {
            return false;
        }
        active.join = Some((id, bss.clone(), Zeroizing::new(credential.to_vec())));
        true
    }
    fn cancel(&self, id: u64) {
        let mut active = self.0.lock();
        if active.scan == Some(id) {
            active.scan = None
        }
        if active
            .join
            .as_ref()
            .is_some_and(|(queued, _, _)| *queued == id)
        {
            active.join = None;
        }
        link::cancel(id)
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
            return Err("Intel WLAN scan timeout");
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
fn serve(bus: &mut impl Bus, rings: &mut Transport<'_>, info: Info) -> Result<()> {
    loop {
        if super::held() {
            return Ok(());
        }
        let (id, join, profile) = {
            let mut q = RADIO.0.lock();
            let join = q.join.take();
            q.connecting = join.is_some();
            (q.scan, join, q.profile)
        };
        if let Some((generation, bss, credential)) = join {
            *super::AX201_REASON.lock() = None;
            let Some((radio, Some(local))) = profile else {
                link::cancel(generation);
                return Err("Intel WLAN missing client board");
            };
            let board = super::ax200_pci::board(&radio).map_err(|why| {
                link::cancel(generation);
                why
            })?;
            return link::connect(bus, rings, generation, bss, local, info, board, credential);
        }
        if let Some(generation) = id {
            rings.begin(bus)?;
            drain(bus, rings, id)?;
            {
                let mut active = RADIO.0.lock();
                if active.scan == id {
                    active.scan = None
                }
            }
            wifi::complete_scan(generation);
        } else {
            rings.pump(bus, |_, _, _| {})?;
            pause(25);
        }
    }
}
pub(super) fn run(
    bus: &mut impl Bus,
    rings: &mut Transport<'_>,
    info: Info,
    profile: Profile,
) -> Result<()> {
    let result = (|| {
        rings.configure(bus, info)?;
        drain(bus, rings, None)?;
        rings.begin(bus)?;
        let received = drain(bus, rings, None)?;
        RADIO.0.lock().profile = profile;
        if !wifi::attach(&RADIO) {
            return Err("another radio already selected");
        }
        super::BOOT_BEACONS.store(received, core::sync::atomic::Ordering::Release);
        bus.phase(6);
        crate::serial_println!(
            "Intel WLAN: passive sweep complete, client requested {}",
            profile.is_some()
        );
        let result = serve(bus, rings, info);
        wifi::detach(&RADIO);
        *RADIO.0.lock() = Control {
            scan: None,
            connecting: false,
            profile: None,
            join: None,
        };
        result
    })();
    if result.is_err() {
        bus.phase(5)
    }
    result
}
