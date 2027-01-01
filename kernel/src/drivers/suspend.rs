// SPDX-License-Identifier: MIT
//! Which devices can lose their power and be brought back. A computer only
//! suspends to RAM if every device in use is listed here. Otherwise it stays
//! in the lighter sleep that keeps the devices running.
use super::{audio, gpu, hal, input::i2c_hid, module, network, nt, pci, rts522a, storage, usb};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};
use network::{iwl_wifi, wlan};

pub(crate) struct Ops {
    /// Name of the driver in the device list. A star stands for any ending.
    name: &'static str,
    /// The same for a driver that is not in this list
    present: fn() -> bool,
    /// Something of this device that a sleep without power would destroy
    busy: fn() -> bool,
    /// Runs before the other CPUs stop, and may wait. `late` always follows.
    early: fn(),
    /// Finish what is under way and stop the device. No interrupts, no other
    /// thread. False if it cannot stop now.
    stop: fn() -> bool,
    /// Bring it back, also after a sleep that did not happen
    start: fn(),
    /// The same for what has to wait. Threads and interrupts are back.
    late: fn(),
}
fn nothing() {}
fn at_once() -> bool {
    true
}
fn never() -> bool {
    false
}
const PASSIVE: Ops = Ops {
    name: "",
    present: never,
    busy: never,
    early: nothing,
    stop: at_once,
    start: nothing,
    late: nothing,
};

/// `early` and `stop` run in this order, `start` and `late` in the opposite
/// one. A device is stopped before the one it needs.
static KNOWN: &[Ops] = &[
    // Its bus may belong to a Windows driver.
    Ops {
        name: "Intel LPSS I2C HID",
        present: i2c_hid::working,
        early: i2c_hid::rest,
        stop: i2c_hid::rested,
        late: i2c_hid::wake,
        ..PASSIVE
    },
    Ops { name: "Windows: *", busy: nt::needs_power, early: nt::rest, late: nt::wake, ..PASSIVE },
    Ops {
        name: RADIO,
        present: || !wlan::rested(),
        early: wlan::rest,
        stop: wlan::rested,
        late: wlan::wake,
        ..PASSIVE
    },
    Ops {
        name: "Intel Wi-Fi",
        present: iwl_wifi::working,
        early: iwl_wifi::rest,
        stop: iwl_wifi::rested,
        late: iwl_wifi::wake,
        ..PASSIVE
    },
    Ops {
        name: CHIPSET,
        busy: || WAKING.load(Ordering::Acquire),
        early: rest_wired,
        stop: || !UNRESTED.load(Ordering::Acquire),
        late: wake_wired,
        ..PASSIVE
    },
    Ops { name: WIRED, early: release_wired, late: restart_wired, ..PASSIVE },
    Ops { name: "VirtIO Net", stop: network::virtio_net::stop, start: network::virtio_net::start, ..PASSIVE },
    Ops { name: "Intel HDA Audio", stop: audio::hda::power_off, late: audio::hda::power_back, ..PASSIVE },
    Ops {
        name: "xHCI USB Controller",
        busy: || usb::storage::mounted() || usb::guest::any_lent(),
        stop: usb::xhci::power_off,
        late: usb::xhci::recover::power_back,
        ..PASSIVE
    },
    Ops {
        name: "Realtek RTS522A SD Card Reader",
        early: rts522a::native::rest,
        late: rts522a::native::wake,
        ..PASSIVE
    },
    Ops {
        name: "SDHCI SD Card Reader",
        busy: storage::sdhci::mounted,
        early: storage::sdhci::rest,
        late: storage::sdhci::wake,
        ..PASSIVE
    },
    Ops { name: "TPM 2.0 *", early: crate::arch::x86::acpi::tpm2::rest, ..PASSIVE },
    // Registers of these are read or set up again with every access.
    Ops { name: "PS/2 Mouse", ..PASSIVE },
    #[cfg(not(feature = "smbus-touchpad"))]
    Ops { name: "SMBus Controller", ..PASSIVE },
    #[cfg(feature = "smbus-touchpad")]
    Ops {
        name: "SMBus Controller",
        early: super::input::smbus_pad::rest,
        stop: super::input::smbus_pad::rested,
        late: super::input::smbus_pad::wake,
        ..PASSIVE
    },
    Ops { name: "Serial Port (COM1)", ..PASSIVE },
    Ops { name: "Monitor", ..PASSIVE },
    Ops { name: "Intel PCH thermal sensor", ..PASSIVE },
    Ops { name: "Intel processor thermal participant", ..PASSIVE },
    Ops { name: "Intel package thermal sensor", ..PASSIVE },
    Ops { name: "Intel SPI lock monitor", ..PASSIVE },
    Ops { name: "Intel ME firmware status", ..PASSIVE },
    Ops { name: "PS/2 Keyboard", late: crate::boot::x86::platform::wake_legacy_input, ..PASSIVE },
    // Cards whose driver is a module that knows how to do this. They are not
    // in the device list.
    Ops {
        name: MODULES,
        early: module::power::early,
        stop: module::power::ready,
        late: module::power::late,
        ..PASSIVE
    },
    Ops { name: "Bochs/QEMU VGA", late: gpu::power_back, ..PASSIVE },
    // Last to go and first to come back: the others may need files.
    Ops {
        name: "NVMe Controller",
        early: storage::hold,
        stop: storage::nvme::stop,
        start: storage::nvme::start,
        late: storage::let_go,
        ..PASSIVE
    },
    Ops { name: "AHCI SATA Controller", stop: storage::ahci::power::stop, start: storage::ahci::power::start, ..PASSIVE },
];
/// This driver is listed under the name of its chip.
const RADIO: &str = "Wi-Fi";
const MODULES: &str = "driver modules";
/// Adapters of `network::i219`, each under the name of its chip
const CHIPSET: &str = "Intel chipset network";
/// Those in `WIRED_NAMES`
const WIRED: &str = "wired network";

fn known(name: &str) -> Option<&'static Ops> {
    let name = if network::i219::named(name) {
        CHIPSET
    } else if WIRED_NAMES.iter().any(|(n, _)| *n == name) {
        WIRED
    } else {
        name
    };
    KNOWN.iter().find(|k| match k.name.strip_suffix('*') {
        Some(start) => name.starts_with(start),
        None => k.name == name,
    })
}

/// These adapters start from the beginning. The network stack treats them like
/// ones that were unplugged, so it asks for a new address. Name in the device
/// list and in the network stack
const WIRED_NAMES: &[(&str, &str)] = &[
    ("Intel E1000", "Intel E1000"),
    ("Intel 82574L", "Intel 82574L"),
    ("Intel I225/I210 Ethernet", "Intel I225"),
    (network::realtek::GIGABIT_NAME, "Realtek RTL8168"),
    (network::realtek::MULTIGIG_NAME, "Realtek RTL8125"),
    (network::atheros::NAME, network::atheros::NAME),
    (network::broadcom::NAME, network::broadcom::NAME),
    (network::yukon::NAME, network::yukon::NAME),
    (network::nforce::NAME, network::nforce::NAME),
    (network::aquantia::NAME, network::aquantia::NAME),
];
static RELEASED: Spinlock<Vec<pci::PciDevice>> = Spinlock::new(Vec::new());
fn release_wired() {
    for p in pci::devices() {
        let Some(name) = hal::pci_driver_name(&p) else { continue };
        let Some((_, stack)) = WIRED_NAMES.iter().find(|(n, _)| *n == name) else { continue };
        if network::retire_wired(stack) {
            drop(hal::take_pci_driver(&p));
            RELEASED.lock().push(p);
        }
    }
}
fn pause_half_a_second() {
    crate::task::scheduler::sleep_until(
        crate::arch::hal::timer_current_ticks().wrapping_add(crate::arch::hal::timer_frequency_hz() as u32 / 2),
    );
}
fn restart_wired() {
    let all = core::mem::take(&mut *RELEASED.lock());
    for p in all {
        let found = super::pci_drivers::probe_exact(&p).or_else(|| {
            // Some need a moment after they got their power back.
            pause_half_a_second();
            super::pci_drivers::probe_exact(&p)
        });
        match found {
            Some(driver) => hal::register_device("/dev/net0", driver, Some(p)),
            None => crate::serial_println!("[sleep] the network adapter did not come back"),
        }
    }
}

/// An adapter that keeps its driver but may need seconds after waking
static RESTED: Spinlock<Option<Box<dyn network::NetworkDriver>>> = Spinlock::new(None);
static UNRESTED: AtomicBool = AtomicBool::new(false);
static WAKING: AtomicBool = AtomicBool::new(false);
fn rest_wired() {
    let name = hal::drivers().into_iter().map(|(n, _)| n).find(|n| network::i219::named(n));
    let Some(mut nic) = name.and_then(|n| network::take_wired(&n)) else { return };
    UNRESTED.store(!nic.rest(), Ordering::Release);
    *RESTED.lock() = Some(nic);
}
fn wake_wired() {
    if RESTED.lock().is_some() {
        WAKING.store(true, Ordering::Release);
        if crate::task::scheduler::spawn_worker(waker, 50, "net_wake") == 0 {
            WAKING.store(false, Ordering::Release);
        }
    }
}
extern "C" fn waker() {
    let nic = RESTED.lock().take();
    if let Some(mut nic) = nic {
        let mut left = 20;
        while left > 0 && !nic.wake() {
            left -= 1;
            pause_half_a_second();
        }
        if left == 0 {
            // From here on the watch of the network starts it anew, again and
            // again. Without this it would count as switched off on purpose.
            crate::serial_println!("[sleep] {} is not back yet, trying on", nic.name());
            nic.restart();
        }
        network::register(nic);
    }
    WAKING.store(false, Ordering::Release);
    crate::task::scheduler::exit_current(0);
}

pub(crate) struct Set(Vec<&'static Ops>);

/// The second graphics chip of a notebook, for example: nobody drives it, the
/// picture was never on it, and a driver brings back the card that shows it.
/// Firmware lets every device write to memory, so that says nothing here.
fn spare_display(at: (u8, u8, u8), bound: &[(u8, u8, u8)]) -> bool {
    let Some(owner) = super::framebuffer::info().and_then(|f| f.gop_owner) else { return false };
    let idle = owner != at && !bound.contains(&at) && !module::power::touched(at);
    idle && (bound.contains(&owner) || module::power::covers(owner))
}

/// Sound for the screens of such a card, for example. Firmware may have let it
/// write to memory although nobody drives it.
fn spare_part(at: (u8, u8, u8), bound: &[(u8, u8, u8)]) -> bool {
    !module::power::touched(at)
        && pci::devices().iter().any(|d| {
            d.class_code == 3
                && (d.bus, d.device) == (at.0, at.1)
                && spare_display((d.bus, d.device, d.function), bound)
        })
}

impl Set {
    /// Everything in use, or the name of the device that stands in the way
    pub(crate) fn collect() -> Result<Self, String> {
        let mut wanted: Vec<&'static str> =
            KNOWN.iter().filter(|k| (k.present)()).map(|k| k.name).collect();
        let mut bound = Vec::new();
        for (name, at) in hal::drivers() {
            bound.extend(at);
            if at.is_some_and(wlan::serves) {
                continue;
            }
            // The built-in driver only showed the firmware's picture before the
            // module took over the card.
            if at.is_some_and(module::power::covers) {
                continue;
            }
            let Some(ops) = known(&name) else { return Err(name) };
            if (ops.busy)() {
                return Err(name + " is in use");
            }
            wanted.push(ops.name);
        }
        for d in pci::devices().iter().filter(|d| d.class_code != 6) {
            let at = (d.bus, d.device, d.function);
            if iwl_wifi::working() && iwl_wifi::uses(d) {
                continue;
            }
            // A device that may write to memory belongs to somebody. A display
            // that only the firmware has set up would stay dark.
            let used = if d.class_code == 3 {
                !spare_display(at, &bound)
            } else {
                pci::pci_config_read16(at.0, at.1, at.2, 4) & 4 != 0 && !spare_part(at, &bound)
            };
            if module::power::covers(at) {
                wanted.push(MODULES);
            } else if used && !bound.contains(&at) {
                return Err(alloc::format!(
                    "{:04x}:{:04x} class {:02x}{:02x}",
                    d.vendor_id, d.device_id, d.class_code, d.subclass
                ));
            }
        }
        Ok(Self(KNOWN.iter().filter(|k| wanted.contains(&k.name)).collect()))
    }
    /// Whether all of them stopped, and how many did
    pub(crate) fn stop(&self) -> (bool, usize) {
        let done = self.0.iter().take_while(|o| (o.stop)()).count();
        (done == self.0.len(), done)
    }
    pub(crate) fn start(&self, stopped: usize) {
        self.0[..stopped].iter().rev().for_each(|o| (o.start)());
    }
    pub(crate) fn early(&self) {
        self.0.iter().for_each(|o| (o.early)());
    }
    pub(crate) fn late(&self) {
        self.0.iter().rev().for_each(|o| (o.late)());
    }
}
