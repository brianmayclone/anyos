// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Network driver subsystem.
//!
//! Provides a unified [`NetworkDriver`] trait for NIC drivers (E1000, VirtIO-Net, etc.).
//! Drivers register dynamically via PCI detection in the HAL.
//! Ethernet IRQs and syscall polling share the primary driver’s ordered RX path.

#[path = "../../../../drivers/network/aquantia/mod.rs"]
pub mod aquantia;
pub mod ath_wifi;
#[path = "../../../../drivers/network/atheros/mod.rs"]
pub mod atheros;
#[path = "../../../../drivers/network/broadcom/mod.rs"]
pub mod broadcom;
#[path = "../../../../drivers/network/bus.rs"]
mod bus;
mod dma;
#[path = "../../../../drivers/network/dma_domain.rs"]
pub(crate) mod dma_domain;
#[path = "../../../../drivers/network/e1000/mod.rs"]
pub mod e1000;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/i219/mod.rs"]
pub mod i219;
#[path = "../../../../drivers/network/igc.rs"]
pub mod igc;
#[path = "../../../../drivers/network/iwl_wifi/mod.rs"]
pub mod iwl_wifi;
#[path = "../../../../drivers/network/pcie.rs"]
mod pcie;
#[path = "../../../../drivers/network/pcnet/mod.rs"]
pub mod pcnet;
#[path = "../../../../drivers/network/realtek/mod.rs"]
pub mod realtek;
#[path = "../../../../drivers/network/rtl8139cp/mod.rs"]
pub mod rtl8139cp;
mod places;
pub mod rtl8188eu;
#[path = "../../../../drivers/network/rtl_ring.rs"]
mod rtl_ring;
pub mod rtw89;
pub mod virtio_net;
#[path = "../../../../drivers/network/watch.rs"]
mod watch;
#[cfg(all(target_arch = "x86_64", not(test)))]
#[path = "../../../../drivers/network/wlan/mod.rs"]
pub mod wlan;
#[path = "../../../../drivers/network/nforce/mod.rs"]
pub mod nforce;
#[path = "../../../../drivers/network/yukon/mod.rs"]
pub mod yukon;
#[cfg(all(target_arch = "x86_64", not(test)))]
#[path = "../../../../drivers/network/wifi/selection.rs"]
pub(crate) mod selection;

use crate::sync::spinlock::Spinlock;
use alloc::boxed::Box;
use alloc::vec::Vec;
use places::{Changed, Places, Seen};
use core::sync::atomic::{AtomicBool, Ordering};

/// Unified network driver interface.
pub trait NetworkDriver: Send {
    /// Human-readable driver name.
    fn name(&self) -> &str;
    /// Transmit a packet. Returns true on success.
    fn transmit(&mut self, data: &[u8]) -> bool;
    /// Whether the adapter can cut a burst of TCP data into segments now.
    fn cuts_bursts(&self) -> bool {
        false
    }
    /// Send a burst that the adapter cuts into segments of `mss` bytes.
    /// `headers` are as `net::large` describes them. `false` sends nothing.
    fn transmit_burst(&mut self, _headers: &[u8], _payload: &[u8], _mss: u16) -> bool {
        false
    }
    /// Get the MAC address.
    fn get_mac(&self) -> [u8; 6];
    /// Check if the network link is up.
    fn link_up(&self) -> bool;
    /// Poll this NIC and append all received Ethernet frames to `out`.
    fn poll_rx_into(&mut self, _out: &mut Vec<Vec<u8>>) {}
    /// Enable the NIC. Default: no-op (always enabled).
    fn set_enabled(&mut self, _enabled: bool) {}
    /// Check if the NIC is enabled. Default: true if registered.
    fn is_enabled(&self) -> bool {
        true
    }
    /// Get NIC statistics: (rx_packets, tx_packets, rx_bytes, tx_bytes, rx_errors, tx_errors).
    fn get_stats(&self) -> (u64, u64, u64, u64, u64, u64) {
        (0, 0, 0, 0, 0, 0)
    }
    /// What the chip is waiting for, to find out why a network stopped
    #[cfg(target_arch = "x86_64")]
    fn health(&self) -> Option<crate::net::health::ChipHealth> {
        None
    }
    /// Look after the chip, such as when it has stopped. Called some times a
    /// second with a time in milliseconds, which wraps. True if the chip has
    /// stopped and `restart` is due.
    fn tend(&mut self, _now: u32) -> bool {
        false
    }
    /// Set a chip up again that has stopped. That can take seconds, so nobody
    /// else can reach the adapter meanwhile, and no lock is held.
    fn restart(&mut self) {}
    /// Stop the device for good, so that another driver can take it over.
    /// `false` when this driver cannot do that.
    fn retire(&mut self) -> bool {
        false
    }
    /// Stop before the computer sleeps without power for its devices. The
    /// adapter is no longer registered then. `false` if it cannot do that.
    fn rest(&mut self) -> bool {
        false
    }
    /// Set the adapter up again after that. `false` if it is not ready yet.
    fn wake(&mut self) -> bool {
        false
    }
    /// Bus, device and function, for drivers that serve several adapters
    fn place(&self) -> Option<(u8, u8, u8)> {
        None
    }
    /// Get the NIC driver name for display (e.g. "e1000", "virtio-net").
    fn driver_name(&self) -> &str {
        self.name()
    }
}

static ADAPTERS: Places = Places::new(enabled);

/// The set of adapters or their roles changed. The network stack follows
/// before it looks at the next packets.
static CHANGED: AtomicBool = AtomicBool::new(false);
/// Hardware addresses of the wired adapters: the first is `eth0`. An adapter
/// keeps its name while others come and go.
static NAMES: Spinlock<Vec<[u8; 6]>> = Spinlock::new(Vec::new());
type Slot = Option<Box<dyn NetworkDriver>>;

/// Register a wired adapter. The first one with a link is the preferred one,
/// the others work beside it.
pub fn register(mut driver: Box<dyn NetworkDriver>) {
    crate::serial_verbose_println!("  Network: registered '{}'", driver.name());
    driver.set_enabled(true);
    let added = ADAPTERS.add(driver, |present, mac| {
        let mut names = NAMES.lock();
        if !names.contains(&mac) {
            match names.iter_mut().find(|n| !present.contains(n)) {
                Some(free) => *free = mac,
                None => names.push(mac),
            }
        }
    });
    match added {
        Ok(changed) => follow(&changed),
        Err(driver) => crate::serial_println!("  Network: no room for '{}'", driver.name()),
    }
}
/// Tell the network stack about the adapter that is the preferred one now.
fn follow(changed: &Changed) {
    if let Some(seen) = &changed.preferred {
        crate::net::changes::publish(link_of(seen));
    }
    CHANGED.store(true, Ordering::Release);
}
fn link_of(seen: &Seen) -> crate::net::changes::Link {
    crate::net::changes::Link { mac: seen.mac, enabled: seen.enabled, carrier: seen.link }
}
fn takes_over(changed: &Changed) {
    if let Some(next) = &changed.preferred {
        crate::serial_println!("  Network: '{}' takes over", next.name);
    }
    follow(changed);
}
/// Stop the wired driver of this name and free its place. No lock is held
/// while the driver waits for its chip.
pub(crate) fn retire_wired(name: &str) -> bool {
    let stop = |d: &mut dyn NetworkDriver| {
        let stopped = d.retire();
        if !stopped {
            crate::serial_println!("  Network: '{}' was not stopped", d.name());
        }
        stopped
    };
    let Some(changed) = ADAPTERS.retire(|s| s.name == name, stop) else { return false };
    takes_over(&changed);
    true
}
/// Take the wired adapter of this name out of use, but keep its driver.
#[cfg(target_arch = "x86_64")]
pub(crate) fn take_wired(name: &str) -> Slot {
    let (driver, changed) = ADAPTERS.take(|s| s.name == name)?;
    follow(&changed);
    driver
}
/// The wired adapter in this place of the PCI bus was unplugged. Its driver
/// is stopped, so that it can serve the next one. That can take a while and
/// happens when nobody can reach the driver any more.
#[cfg(target_arch = "x86_64")]
pub(crate) fn unplug_wired(place: (u8, u8, u8)) {
    let Some((driver, changed)) = ADAPTERS.take(|s| s.place == Some(place)) else { return };
    takes_over(&changed);
    // Whoever has the driver at the moment stops it.
    let Some(mut driver) = driver else { return };
    if !driver.retire() {
        crate::serial_println!("  Network: '{}' was not stopped", driver.name());
    }
}
/// The wired adapter in this place of the PCI bus is gone.
pub(crate) fn remove_wired_at(place: (u8, u8, u8)) {
    if let Some(changed) = ADAPTERS.remove(|s| s.place == Some(place)) {
        takes_over(&changed);
    }
}
/// Ask the adapters for their links. Everybody else uses what was seen last,
/// as some chips take long to answer.
pub(crate) fn refresh_links() {
    for at in 0..places::PLACES {
        if ADAPTERS.refresh(at) && ADAPTERS.preferred() == Some(at) {
            sample_link();
        }
    }
}
/// Let the drivers look after their chips.
pub(crate) fn tend(now: u32) {
    for at in 0..places::PLACES {
        if ADAPTERS.with(at, |d| d.tend(now)) != Some(true) {
            continue;
        }
        if let Some(mut driver) = ADAPTERS.outside(at, |d| d.restart()) {
            // It was unplugged or replaced in the meantime.
            driver.retire();
            CHANGED.store(true, Ordering::Release);
        }
    }
}
/// The link of the preferred adapter, for those who follow the changes
pub(crate) fn sample_link() -> Option<crate::net::changes::Link> {
    let seen = ADAPTERS.preferred().and_then(|at| ADAPTERS.seen(at))?;
    Some(crate::net::changes::publish(link_of(&seen)))
}

/// Adapters that are switched off although their driver cannot do that
static OFF: Spinlock<Vec<[u8; 6]>> = Spinlock::new(Vec::new());
fn enabled(d: &dyn NetworkDriver) -> bool {
    d.is_enabled() && !OFF.lock().contains(&d.get_mac())
}
fn switch(d: &mut dyn NetworkDriver, on: bool) {
    d.set_enabled(on);
    let mac = d.get_mac();
    let mut off = OFF.lock();
    off.retain(|m| *m != mac);
    if !on && d.is_enabled() {
        off.push(mac);
    }
}
/// Name in the interface settings
pub(crate) fn interface_name(mac: [u8; 6], wifi: bool) -> alloc::string::String {
    if wifi {
        return "wlan0".into();
    }
    let index = NAMES.lock().iter().position(|n| *n == mac).unwrap_or(0);
    alloc::format!("eth{index}")
}
pub(crate) struct Adapter {
    pub name: alloc::string::String,
    pub driver: alloc::string::String,
    pub mac: [u8; 6],
    pub wifi: bool,
    pub preferred: bool,
    pub enabled: bool,
    pub link: bool,
    #[cfg(target_arch = "x86_64")]
    pub health: Option<crate::net::health::ChipHealth>,
}
pub(crate) fn adapters() -> Vec<Adapter> {
    let mut all = Vec::new();
    for at in 0..places::PLACES {
        ADAPTERS.refresh(at);
        let Some(seen) = ADAPTERS.seen(at) else { continue };
        let wifi = at == places::RADIO;
        all.push(Adapter {
            name: interface_name(seen.mac, wifi),
            driver: seen.shown,
            mac: seen.mac,
            wifi,
            preferred: ADAPTERS.preferred() == Some(at),
            enabled: seen.enabled,
            link: seen.link,
            #[cfg(target_arch = "x86_64")]
            health: ADAPTERS.with(at, |d| d.health()).flatten(),
        });
    }
    all.sort_by(|a, b| (a.wifi, &a.name).cmp(&(b.wifi, &b.name)));
    all
}
/// Send through an adapter other than the preferred one.
pub(crate) fn transmit_from(mac: [u8; 6], frame: &[u8]) -> bool {
    ADAPTERS.with_mac(mac, |d| enabled(d) && d.transmit(frame)).unwrap_or(false)
}
/// Frames of the adapters other than the preferred one. False if one of them
/// is in use and has to be asked again.
pub(crate) fn poll_others(mut take: impl FnMut([u8; 6], &mut Vec<Vec<u8>>)) -> bool {
    let (mut frames, mut all) = (Vec::new(), true);
    let preferred = ADAPTERS.preferred();
    for at in (0..places::PLACES).filter(|at| Some(*at) != preferred) {
        // Most places are empty.
        if ADAPTERS.mac(at).is_none() {
            continue;
        }
        let asked = ADAPTERS.soon(at, |d| {
            d.poll_rx_into(&mut frames);
            if !frames.is_empty() && enabled(d) {
                take(d.get_mac(), &mut frames);
            }
        });
        all &= asked.is_some();
        frames.clear();
    }
    all
}
pub(crate) fn set_adapter_enabled(mac: [u8; 6], on: bool) -> bool {
    let found = ADAPTERS.with_mac(mac, |d| switch(d, on)).is_some();
    refresh_links();
    found
}
/// Make an adapter the preferred one.
fn prefer(mac: [u8; 6]) -> bool {
    crate::net::switch_idle(|| {
        let mut link = None;
        let done = ADAPTERS.prefer(mac, |seen, radio| {
            crate::net::select_physical_link(seen.mac, radio);
            link = Some(link_of(seen));
        });
        link.map(crate::net::changes::publish);
        CHANGED.fetch_or(done, Ordering::AcqRel);
        done
    })
}
/// Quality of an adapter as the way to the rest of the world. A cable comes
/// before the radio, and the present choice stays without a better one.
fn quality(a: &Adapter, ip: bool, router: bool) -> [bool; 5] {
    let up = a.enabled && a.link;
    [up && router, up && ip, up, !a.wifi, a.preferred]
}
/// Choose the preferred adapter again, such as after a cable was pulled.
pub(crate) fn balance() {
    let rated = adapters().into_iter().map(|a| {
        let cfg = if a.preferred {
            crate::net::config()
        } else {
            crate::net::links::state(a.mac).map_or(crate::net::types::NetConfig::new(), |s| s.0)
        };
        let set = |ip: crate::net::types::Ipv4Addr| ip.0 != [0; 4];
        (quality(&a, set(cfg.ip), set(cfg.gateway)), a)
    });
    let Some((rank, best)) = rated.max_by_key(|(rank, _)| *rank) else { return };
    if rank[2] && !best.preferred && prefer(best.mac) {
        crate::serial_println!("  Network: '{}' is the preferred adapter", best.driver);
    }
}

/// Call the preferred adapter. Others can be used meanwhile.
pub fn with_net<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut dyn NetworkDriver) -> R,
{
    ADAPTERS.with_preferred(f)
}

/// Transmit a packet via the registered network driver.
pub fn transmit(data: &[u8]) -> bool {
    with_net(|d| d.transmit(data)).unwrap_or(false)
}

pub(crate) fn transmit_generation(data: &[u8], generation: u64) -> bool {
    with_net(|d| {
        if generation != crate::net::physical_generation()
            || !enabled(d)
            || data.get(6..12) != Some(d.get_mac().as_slice())
        {
            return false;
        }
        d.transmit(data)
    })
    .unwrap_or(false)
}

/// Whether the preferred adapter cuts bursts into segments.
pub(crate) fn cuts_bursts() -> bool {
    with_net(|d| d.cuts_bursts()).unwrap_or(false)
}

pub(crate) fn transmit_burst(headers: &[u8], payload: &[u8], mss: u16, generation: u64) -> bool {
    with_net(|d| {
        generation == crate::net::physical_generation()
            && enabled(d)
            && headers.get(6..12) == Some(d.get_mac().as_slice())
            && d.cuts_bursts()
            && d.transmit_burst(headers, payload, mss)
    })
    .unwrap_or(false)
}

/// Poll the registered primary NIC for received Ethernet frames. False if it
/// is in use and has to be asked again.
pub fn poll_rx_into(out: &mut Vec<Vec<u8>>) -> bool {
    let Some(at) = ADAPTERS.preferred() else { return true };
    // If another one is preferred by now, its address does not fit.
    let asked = ADAPTERS.soon(at, |d| {
        if d.get_mac() == crate::net::config().mac.0 {
            let before = out.len();
            d.poll_rx_into(out);
            if !enabled(d) {
                out.truncate(before);
            }
        }
    });
    asked.is_some()
}

/// Get the MAC address of the registered NIC.
pub fn get_mac() -> Option<[u8; 6]> {
    with_net(|d| d.get_mac())
}

/// Check if network hardware is available and initialized.
pub fn is_available() -> bool {
    with_net(|_| ()).is_some()
}

/// Check if the network link is up.
pub fn link_up() -> bool {
    ADAPTERS.preferred().and_then(|at| ADAPTERS.seen(at)).is_some_and(|s| s.enabled && s.link)
}

/// Enable or disable the NIC.
pub fn set_enabled(on: bool) {
    with_net(|d| switch(d, on));
    refresh_links();
    sample_link();
}

/// Check if the NIC is enabled.
pub fn is_enabled() -> bool {
    with_net(|d| enabled(d)).unwrap_or(false)
}

/// Get NIC statistics.
pub fn get_stats() -> (u64, u64, u64, u64, u64, u64) {
    with_net(|d| d.get_stats()).unwrap_or((0, 0, 0, 0, 0, 0))
}

/// Get NIC driver name for display.
pub fn driver_name() -> Option<alloc::string::String> {
    with_net(|d| alloc::string::String::from(d.driver_name()))
}

/// A wired adapter of the named driver is registered.
pub fn serves(name: &str) -> bool {
    ADAPTERS.serves(name)
}

// ── WiFi (second network slot) ───────────────────────────────────────────────

/// Register a WiFi network driver (called from USB WiFi driver probe).
pub fn register_wifi(driver: Box<dyn NetworkDriver>) {
    crate::serial_verbose_println!("  Network: registered WiFi '{}'", driver.name());
    let _ = try_register_wifi(driver);
}

pub(crate) fn try_register_wifi(driver: Box<dyn NetworkDriver>) -> bool {
    let added = ADAPTERS.add_radio(driver);
    CHANGED.fetch_or(added, Ordering::AcqRel);
    added
}

pub(crate) fn unregister_wifi(name: &str) {
    CHANGED.fetch_or(ADAPTERS.remove_radio(name), Ordering::AcqRel);
}

/// The radio got or lost its connection. A cable that leads somewhere stays
/// the preferred way, the radio then works beside it.
pub(crate) fn select_wifi_primary(wifi: bool) -> bool {
    // It says so itself, so what was seen before may be old.
    refresh_links();
    let mut changed = false;
    let result = crate::net::switch_idle(|| {
        if (ADAPTERS.preferred() == Some(places::RADIO)) == wifi {
            return true;
        }
        let seen = |at: Option<usize>| at.and_then(|at| ADAPTERS.seen(at));
        if wifi && !seen(Some(places::RADIO)).is_some_and(|s| s.link) {
            return false;
        }
        if wifi && seen(ADAPTERS.cable()).is_some_and(|s| s.enabled && s.link)
            && crate::net::config().gateway.0 != [0; 4]
        {
            CHANGED.store(true, Ordering::Release);
            return true;
        }
        let mut link = None;
        ADAPTERS.choose(wifi, |seen| {
            crate::net::select_physical_link(seen.map_or([0; 6], |s| s.mac), wifi);
            link = seen.map(link_of);
        });
        link.map(crate::net::changes::publish);
        CHANGED.store(true, Ordering::Release);
        changed = true;
        true
    });
    if changed {
        crate::net::ndp::send_router_solicitation();
    }
    result
}

/// Run only inside the ordered RX lock and before polling a new batch.
pub(crate) fn refresh_primary_identity() {
    let at = ADAPTERS.preferred();
    let mac = at.and_then(|at| ADAPTERS.mac(at)).unwrap_or([0; 6]);
    if crate::net::config().mac.0 != mac {
        crate::net::select_physical_link(mac, at == Some(places::RADIO));
        crate::net::other_adapter();
    }
    if CHANGED.swap(false, Ordering::AcqRel) {
        let others: Vec<_> = (0..places::PLACES)
            .filter(|other| Some(*other) != at)
            .filter_map(|other| ADAPTERS.mac(other).map(|mac| (mac, interface_name(mac, other == places::RADIO))))
            .collect();
        crate::net::links::sync(&others);
    }
}

/// Whether the radio is connected to a network
pub(crate) fn wifi_linked() -> bool {
    ADAPTERS.seen(places::RADIO).is_some_and(|s| s.enabled && s.link)
}

/// Access the registered WiFi driver within a closure.
pub fn with_wifi<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut dyn NetworkDriver) -> R,
{
    ADAPTERS.with(places::RADIO, f)
}

/// Transmit a packet via the registered WiFi driver.
pub fn wifi_transmit(data: &[u8]) -> bool {
    with_wifi(|d| d.transmit(data)).unwrap_or(false)
}

/// Check if a WiFi driver is registered.
pub fn wifi_available() -> bool {
    crate::net::wifi::available()
}

/// A WiFi data interface is available for packet transfer.
pub fn wifi_data_available() -> bool {
    crate::net::wifi::available() && ADAPTERS.mac(places::RADIO).is_some()
}

// ── HAL integration ─────────────────────────────────────────────────────────

use crate::drivers::hal::{Driver, DriverError, DriverType};

struct NetworkHalDriver {
    name: &'static str,
}

impl Driver for NetworkHalDriver {
    fn name(&self) -> &str {
        self.name
    }
    fn driver_type(&self) -> DriverType {
        DriverType::Network
    }
    fn init(&mut self) -> Result<(), DriverError> {
        Ok(())
    }
    fn read(&self, _offset: usize, _buf: &mut [u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported)
    }
    fn write(&self, _offset: usize, buf: &[u8]) -> Result<usize, DriverError> {
        if transmit(buf) {
            Ok(buf.len())
        } else {
            Err(DriverError::IoError)
        }
    }
    fn ioctl(&mut self, _cmd: u32, _arg: u32) -> Result<u32, DriverError> {
        Err(DriverError::NotSupported)
    }
}

/// Create a HAL Driver wrapper for the network subsystem (called from driver probe).
pub(crate) fn create_hal_driver(name: &'static str) -> Option<Box<dyn Driver>> {
    Some(Box::new(NetworkHalDriver { name }))
}
