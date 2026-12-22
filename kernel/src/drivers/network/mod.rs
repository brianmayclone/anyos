// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Network driver subsystem.
//!
//! Provides a unified [`NetworkDriver`] trait for NIC drivers (E1000, VirtIO-Net, etc.).
//! Drivers register dynamically via PCI detection in the HAL.
//! Ethernet IRQs and syscall polling share the primary driver’s ordered RX path.

pub mod ath_wifi;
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
#[path = "../../../../drivers/network/pcnet/mod.rs"]
pub mod pcnet;
pub mod rtl8125;
#[path = "../../../../drivers/network/rtl8139cp/mod.rs"]
pub mod rtl8139cp;
pub mod rtl8168;
pub mod rtl8188eu;
#[path = "../../../../drivers/network/rtl_ring.rs"]
mod rtl_ring;
pub mod rtw89;
pub mod virtio_net;
#[cfg(all(target_arch = "x86_64", not(test)))]
#[path = "../../../../drivers/network/wlan/mod.rs"]
pub mod wlan;

use crate::sync::spinlock::Spinlock;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// Unified network driver interface.
pub trait NetworkDriver: Send {
    /// Human-readable driver name.
    fn name(&self) -> &str;
    /// Transmit a packet. Returns true on success.
    fn transmit(&mut self, data: &[u8]) -> bool;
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
    /// Get the NIC driver name for display (e.g. "e1000", "virtio-net").
    fn driver_name(&self) -> &str {
        self.name()
    }
}

/// Global network driver instance, set during PCI probe.
static NET: Spinlock<Option<Box<dyn NetworkDriver>>> = Spinlock::new(None);
/// Further wired adapters. One of them takes over when the one in use goes.
/// Lock it after `NET`.
static SPARE: Spinlock<Vec<Box<dyn NetworkDriver>>> = Spinlock::new(Vec::new());
static PRIMARY_WIFI: Spinlock<bool> = Spinlock::new(false);

/// Register a network driver (called from driver init during PCI probe).
pub fn register(driver: Box<dyn NetworkDriver>) {
    let _ = register_wired(driver, true);
}

pub(crate) fn register_wired_if_absent(driver: Box<dyn NetworkDriver>) -> bool {
    register_wired(driver, false)
}

fn register_wired(mut driver: Box<dyn NetworkDriver>, replace: bool) -> bool {
    let selected = PRIMARY_WIFI.lock();
    let mut net = NET.lock();
    if net.is_some() && !replace {
        return false;
    }
    crate::serial_verbose_println!("  Network: registered '{}'", driver.name());
    // A connection that works stays. The new adapter waits for its turn.
    if net.as_ref().is_some_and(|old| old.name() != driver.name() && old.link_up()) {
        driver.set_enabled(false);
        SPARE.lock().push(driver);
        return true;
    }
    if let Some(mut old) = net.take() {
        old.set_enabled(false);
        if old.name() != driver.name() {
            SPARE.lock().push(old);
        }
    }
    use_wired(&mut net, driver, *selected);
    true
}
fn use_wired(net: &mut Option<Box<dyn NetworkDriver>>, mut driver: Box<dyn NetworkDriver>, wifi: bool) {
    driver.set_enabled(true);
    if !wifi {
        crate::net::changes::observe(driver.as_ref());
    }
    *net = Some(driver);
}
/// Fill the free place, with an adapter that has a link if there is one.
fn promote(net: &mut Option<Box<dyn NetworkDriver>>, wifi: bool) {
    let next = {
        let mut spare = SPARE.lock();
        if spare.is_empty() {
            return;
        }
        let linked = spare.iter_mut().position(|d| {
            d.set_enabled(true);
            let up = d.link_up();
            d.set_enabled(up);
            up
        });
        spare.remove(linked.unwrap_or(0))
    };
    crate::serial_println!("  Network: '{}' takes over", next.name());
    use_wired(net, next, wifi);
}

/// Stop the wired driver of this name and free its place.
pub(crate) fn retire_wired(name: &str) -> bool {
    let selected = PRIMARY_WIFI.lock();
    let mut net = NET.lock();
    if net.as_ref().is_some_and(|d| d.name() == name) {
        if !net.as_mut().is_some_and(|d| d.retire()) {
            return false;
        }
        *net = None;
        promote(&mut net, *selected);
        return true;
    }
    let mut spare = SPARE.lock();
    let Some(i) = spare.iter_mut().position(|d| d.name() == name && d.retire()) else {
        return false;
    };
    spare.remove(i);
    true
}

/// The wired adapter of this name was unplugged.
pub(crate) fn remove_wired(name: &str) {
    let selected = PRIMARY_WIFI.lock();
    let mut net = NET.lock();
    SPARE.lock().retain(|d| d.name() != name);
    if net.as_ref().is_some_and(|d| d.name() == name) {
        *net = None;
        promote(&mut net, *selected);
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
            || data.get(6..12) != Some(d.get_mac().as_slice())
        {
            return false;
        }
        d.transmit(data)
    })
    .unwrap_or(false)
}

/// Poll the registered primary NIC for received Ethernet frames.
pub fn poll_rx_into(out: &mut Vec<Vec<u8>>) {
    let _ = with_net(|d| {
        if d.get_mac() == crate::net::config().mac.0 {
            d.poll_rx_into(out);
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
    with_net(|d| d.link_up()).unwrap_or(false)
}

/// Enable or disable the NIC.
pub fn set_enabled(enabled: bool) {
    with_net(|d| {
        d.set_enabled(enabled);
        crate::net::changes::observe(d);
    });
}

/// Check if the NIC is enabled.
pub fn is_enabled() -> bool {
    with_net(|d| d.is_enabled()).unwrap_or(false)
}

/// Get NIC statistics.
pub fn get_stats() -> (u64, u64, u64, u64, u64, u64) {
    with_net(|d| d.get_stats()).unwrap_or((0, 0, 0, 0, 0, 0))
}

/// Get NIC driver name for display.
pub fn driver_name() -> Option<alloc::string::String> {
    with_net(|d| alloc::string::String::from(d.driver_name()))
}

/// Check whether the named driver is the active primary NIC.
pub fn is_primary_driver(name: &str) -> bool {
    with_net(|d| d.driver_name() == name).unwrap_or(false)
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
    }
}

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
        let mac = slot.as_ref().map_or([0; 6], |d| d.get_mac());
        crate::net::select_physical_link(mac, wifi);
        if let Some(driver) = slot.as_ref() {
            crate::net::changes::observe(driver.as_ref());
        }
        *selected = wifi;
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
    let selected = PRIMARY_WIFI.lock();
    let slot = if *selected { WIFI.lock() } else { NET.lock() };
    let mac = slot.as_ref().map_or([0; 6], |d| d.get_mac());
    if crate::net::config().mac.0 != mac {
        crate::net::select_physical_link(mac, *selected);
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
