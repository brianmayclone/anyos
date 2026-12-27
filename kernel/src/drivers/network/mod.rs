// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Network driver subsystem.
//!
//! Provides a unified [`NetworkDriver`] trait for NIC drivers (E1000, VirtIO-Net, etc.).
//! Drivers register dynamically via PCI detection in the HAL.
//! Ethernet IRQs and syscall polling share the primary driver’s ordered RX path.

#[cfg(target_arch = "x86_64")]
pub mod ath_wifi;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/atheros/mod.rs"]
pub mod atheros;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/bus.rs"]
mod bus;
#[cfg(target_arch = "x86_64")]
mod dma;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/dma_domain.rs"]
pub(crate) mod dma_domain;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/e1000/mod.rs"]
pub mod e1000;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/i219/mod.rs"]
pub mod i219;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/igc.rs"]
pub mod igc;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/iwl_wifi/mod.rs"]
pub mod iwl_wifi;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/pcie.rs"]
mod pcie;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/pcnet/mod.rs"]
pub mod pcnet;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/realtek/mod.rs"]
pub mod realtek;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/rtl8139cp/mod.rs"]
pub mod rtl8139cp;
#[cfg(target_arch = "x86_64")]
pub mod rtl8188eu;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/network/rtl_ring.rs"]
mod rtl_ring;
#[cfg(target_arch = "x86_64")]
pub mod rtw89;
#[cfg(target_arch = "x86_64")]
pub mod virtio_net;
#[cfg(all(target_arch = "x86_64", not(test)))]
#[path = "../../../../drivers/network/wlan/mod.rs"]
pub mod wlan;
#[cfg(target_arch = "aarch64")]
pub(crate) mod virtio_mmio;

use crate::sync::spinlock::Spinlock;
use alloc::boxed::Box;
use alloc::vec::Vec;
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

/// Global network driver instance, set during PCI probe.
static NET: Spinlock<Option<Box<dyn NetworkDriver>>> = Spinlock::new(None);
/// Wired adapters beside the one in `NET`. All of them work.
/// Lock it after `NET`.
static SPARE: Spinlock<Vec<Box<dyn NetworkDriver>>> = Spinlock::new(Vec::new());
static PRIMARY_WIFI: Spinlock<bool> = Spinlock::new(false);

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
    let selected = PRIMARY_WIFI.lock();
    let mut net = NET.lock();
    crate::serial_verbose_println!("  Network: registered '{}'", driver.name());
    driver.set_enabled(true);
    let mac = driver.get_mac();
    SPARE.lock().retain(|d| d.get_mac() != mac);
    {
        let mut present: Vec<_> = SPARE.lock().iter().map(|d| d.get_mac()).collect();
        present.extend(net.as_ref().map(|d| d.get_mac()));
        let mut names = NAMES.lock();
        if !names.contains(&mac) {
            match names.iter_mut().find(|n| !present.contains(n)) {
                Some(free) => *free = mac,
                None => names.push(mac),
            }
        }
    }
    if net.as_ref().is_some_and(|old| old.get_mac() != mac && old.link_up()) {
        SPARE.lock().push(driver);
    } else {
        let old = net.replace(driver).filter(|old| old.get_mac() != mac);
        SPARE.lock().extend(old);
        observe(&net, *selected);
    }
    CHANGED.store(true, Ordering::Release);
}
fn observe(net: &Slot, wifi: bool) {
    if let Some(driver) = net.as_ref().filter(|_| !wifi) {
        crate::net::changes::observe(driver.as_ref());
    }
}
/// Fill the free place, with an adapter that has a link if there is one.
fn promote(net: &mut Slot, wifi: bool) {
    let next = {
        let mut spare = SPARE.lock();
        if spare.is_empty() {
            return;
        }
        let linked = spare.iter().position(|d| enabled(d.as_ref()) && d.link_up());
        spare.remove(linked.unwrap_or(0))
    };
    crate::serial_println!("  Network: '{}' takes over", next.name());
    *net = Some(next);
    observe(net, wifi);
}
/// Remove wired adapters. `keep` may stop one for good before it goes.
fn drop_wired(mut keep: impl FnMut(&mut dyn NetworkDriver) -> bool) -> bool {
    let selected = PRIMARY_WIFI.lock();
    let mut net = NET.lock();
    let mut found = false;
    SPARE.lock().retain_mut(|d| {
        let stays = keep(d.as_mut());
        found |= !stays;
        stays
    });
    if net.as_mut().is_some_and(|d| !keep(d.as_mut())) {
        *net = None;
        found = true;
        promote(&mut net, *selected);
    }
    if found {
        CHANGED.store(true, Ordering::Release);
    }
    found
}
/// Stop the wired driver of this name and free its place.
pub(crate) fn retire_wired(name: &str) -> bool {
    drop_wired(|d| d.name() != name || !d.retire())
}
/// Take the wired adapter of this name out of use, but keep its driver.
#[cfg(target_arch = "x86_64")]
pub(crate) fn take_wired(name: &str) -> Slot {
    let selected = PRIMARY_WIFI.lock();
    let mut net = NET.lock();
    let mut spare = SPARE.lock();
    let taken = if net.as_ref().is_some_and(|d| d.name() == name) {
        net.take()
    } else {
        let at = spare.iter().position(|d| d.name() == name)?;
        Some(spare.remove(at))
    };
    drop(spare);
    if net.is_none() {
        promote(&mut net, *selected);
    }
    CHANGED.store(true, Ordering::Release);
    taken
}
/// The wired adapter of this name was unplugged.
pub(crate) fn remove_wired(name: &str) {
    drop_wired(|d| d.name() != name);
}
/// The wired adapter in this place of the PCI bus is gone.
pub(crate) fn remove_wired_at(place: (u8, u8, u8)) {
    drop_wired(|d| d.place() != Some(place));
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
/// Do something with every adapter: its name in the settings, whether it is
/// a radio and whether it is the preferred one.
fn each(mut visit: impl FnMut(&str, bool, bool, &mut dyn NetworkDriver)) {
    let wifi = PRIMARY_WIFI.lock();
    if let Some(d) = NET.lock().as_mut() {
        visit(&interface_name(d.get_mac(), false), false, !*wifi, d.as_mut());
    }
    for d in SPARE.lock().iter_mut() {
        visit(&interface_name(d.get_mac(), false), false, false, d.as_mut());
    }
    if let Some(d) = WIFI.lock().as_mut() {
        visit("wlan0", true, *wifi, d.as_mut());
    }; // Unlock before `wifi`, which lets interrupts in again
}
pub(crate) struct Adapter {
    pub name: alloc::string::String,
    pub driver: alloc::string::String,
    pub mac: [u8; 6],
    pub wifi: bool,
    pub preferred: bool,
    pub enabled: bool,
    pub link: bool,
}
pub(crate) fn adapters() -> Vec<Adapter> {
    let mut all = Vec::new();
    each(|name, wifi, preferred, d| {
        all.push(Adapter {
            name: name.into(),
            driver: d.driver_name().into(),
            mac: d.get_mac(),
            wifi,
            preferred,
            enabled: enabled(d),
            link: d.link_up(),
        })
    });
    all.sort_by(|a, b| (a.wifi, &a.name).cmp(&(b.wifi, &b.name)));
    all
}
/// Send through an adapter other than the preferred one.
pub(crate) fn transmit_from(mac: [u8; 6], frame: &[u8]) -> bool {
    let _wifi = PRIMARY_WIFI.lock();
    let mine = |d: &&mut Box<dyn NetworkDriver>| d.get_mac() == mac && enabled(d.as_ref());
    if let Some(d) = SPARE.lock().iter_mut().find(mine) {
        return d.transmit(frame);
    }
    if let Some(d) = NET.lock().as_mut().filter(mine) {
        return d.transmit(frame);
    }
    // Unlock before `_wifi`, which lets interrupts in again
    let sent = WIFI.lock().as_mut().filter(mine).is_some_and(|d| d.transmit(frame));
    sent
}
/// Frames of the adapters other than the preferred one
pub(crate) fn poll_others(mut take: impl FnMut([u8; 6], &mut Vec<Vec<u8>>)) {
    let mut frames = Vec::new();
    let mut poll = |d: &mut dyn NetworkDriver| {
        d.poll_rx_into(&mut frames);
        if !enabled(d) {
            frames.clear();
        }
        if !frames.is_empty() {
            take(d.get_mac(), &mut frames);
            frames.clear();
        }
    };
    let wifi = PRIMARY_WIFI.lock();
    if *wifi {
        if let Some(d) = NET.lock().as_mut() {
            poll(d.as_mut());
        }
    } else if let Some(d) = WIFI.lock().as_mut() {
        poll(d.as_mut());
    }
    for d in SPARE.lock().iter_mut() {
        poll(d.as_mut());
    }; // Unlock before `wifi`, which lets interrupts in again
}
pub(crate) fn set_adapter_enabled(mac: [u8; 6], on: bool) -> bool {
    let mut found = false;
    each(|_, _, preferred, d| {
        if d.get_mac() == mac {
            switch(d, on);
            if preferred {
                crate::net::changes::observe(d);
            }
            found = true;
        }
    });
    found
}
/// Make an adapter the preferred one.
fn prefer(mac: [u8; 6]) -> bool {
    crate::net::switch_idle(|| {
        let mut selected = PRIMARY_WIFI.lock();
        let mut net = NET.lock();
        let radio = WIFI.lock().as_ref().is_some_and(|d| d.get_mac() == mac);
        if !radio && !net.as_ref().is_some_and(|d| d.get_mac() == mac) {
            let mut spare = SPARE.lock();
            let Some(i) = spare.iter().position(|d| d.get_mac() == mac) else { return false };
            let next = spare.swap_remove(i);
            spare.extend(net.replace(next));
        }
        *selected = radio;
        crate::net::select_physical_link(mac, radio);
        if radio {
            if let Some(d) = WIFI.lock().as_ref() {
                crate::net::changes::observe(d.as_ref());
            }
        }
        observe(&net, radio);
        CHANGED.store(true, Ordering::Release);
        true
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

/// Access the registered network driver within a closure.
pub fn with_net<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut dyn NetworkDriver) -> R,
{
    let selected = PRIMARY_WIFI.lock();
    if *selected {
        with_wifi(f)
    } else {
        let mut net = NET.lock();
        let driver = net.as_mut()?;
        Some(f(driver.as_mut()))
    }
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

/// Poll the registered primary NIC for received Ethernet frames.
pub fn poll_rx_into(out: &mut Vec<Vec<u8>>) {
    let _ = with_net(|d| {
        if d.get_mac() == crate::net::config().mac.0 {
            let before = out.len();
            d.poll_rx_into(out);
            if !enabled(d) {
                out.truncate(before);
            }
        }
    });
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
    with_net(|d| enabled(d) && d.link_up()).unwrap_or(false)
}

/// Enable or disable the NIC.
pub fn set_enabled(on: bool) {
    with_net(|d| {
        switch(d, on);
        crate::net::changes::observe(d);
    });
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
    NET.lock().as_ref().is_some_and(|d| d.driver_name() == name)
        || SPARE.lock().iter().any(|d| d.driver_name() == name)
}

// ── WiFi (second network slot) ───────────────────────────────────────────────

/// Global WiFi driver instance (e.g. RTL8188EU). Set during USB probe.
static WIFI: Spinlock<Option<Box<dyn NetworkDriver>>> = Spinlock::new(None);

/// Register a WiFi network driver (called from USB WiFi driver probe).
pub fn register_wifi(driver: Box<dyn NetworkDriver>) {
    crate::serial_verbose_println!("  Network: registered WiFi '{}'", driver.name());
    let _ = try_register_wifi(driver);
}

pub(crate) fn try_register_wifi(driver: Box<dyn NetworkDriver>) -> bool {
    let mut wifi = WIFI.lock();
    if wifi.is_some() {
        return false;
    }
    *wifi = Some(driver);
    CHANGED.store(true, Ordering::Release);
    true
}

pub(crate) fn unregister_wifi(name: &str) {
    let selected = PRIMARY_WIFI.lock();
    if *selected {
        return;
    }
    let mut wifi = WIFI.lock();
    if wifi.as_ref().is_some_and(|d| d.name() == name) {
        *wifi = None;
        CHANGED.store(true, Ordering::Release);
    }
}

/// The radio got or lost its connection. A cable that leads somewhere stays
/// the preferred way, the radio then works beside it.
pub(crate) fn select_wifi_primary(wifi: bool) -> bool {
    let mut changed = false;
    let result = crate::net::switch_idle(|| {
        let mut selected = PRIMARY_WIFI.lock();
        if *selected == wifi {
            return true;
        }
        let slot = if wifi { WIFI.lock() } else { NET.lock() };
        if wifi && !slot.as_ref().is_some_and(|d| d.link_up()) {
            return false;
        }
        if wifi && NET.lock().as_ref().is_some_and(|d| enabled(d.as_ref()) && d.link_up())
            && crate::net::config().gateway.0 != [0; 4]
        {
            CHANGED.store(true, Ordering::Release);
            return true;
        }
        let mac = slot.as_ref().map_or([0; 6], |d| d.get_mac());
        crate::net::select_physical_link(mac, wifi);
        if let Some(driver) = slot.as_ref() {
            crate::net::changes::observe(driver.as_ref());
        }
        *selected = wifi;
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
    {
        let selected = PRIMARY_WIFI.lock();
        let slot = if *selected { WIFI.lock() } else { NET.lock() };
        let mac = slot.as_ref().map_or([0; 6], |d| d.get_mac());
        if crate::net::config().mac.0 != mac {
            crate::net::select_physical_link(mac, *selected);
        }
    }
    if CHANGED.swap(false, Ordering::AcqRel) {
        let mut others = Vec::new();
        each(|name, _, preferred, d| {
            if !preferred {
                others.push((d.get_mac(), name.into()));
            }
        });
        crate::net::links::sync(&others);
    }
}

/// Access the registered WiFi driver within a closure.
pub fn with_wifi<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut dyn NetworkDriver) -> R,
{
    let mut wifi = WIFI.lock();
    let driver = wifi.as_mut()?;
    Some(f(driver.as_mut()))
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
    crate::net::wifi::available() && WIFI.lock().is_some()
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
