// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! PCI device-to-driver mapping table.
//!
//! Central registry of all supported PCI devices and their corresponding kernel
//! drivers. Edit this file to add or remove hardware support.
//!
//! Each driver module provides its own `probe()` function that initialises the
//! hardware and returns a `Box<dyn hal::Driver>`.  This file only wires PCI IDs
//! to those probe functions — no driver names, no detection logic.
//!
//! ## Match Types
//! - **Revision** (specificity 3) restricts an ID to a range of chip revisions.
//! - **VendorDevice** (specificity 2) matches an exact vendor and device ID.
//! - **Class** (specificity 1): PCI class:subclass match — fallback for generic drivers.
//!
//! When multiple entries match, the highest specificity wins.

use super::hal::Driver;
use crate::drivers::pci::PciDevice;
use alloc::boxed::Box;

// ──────────────────────────────────────────────────────────────────────────────
// PCI Match Engine
// ──────────────────────────────────────────────────────────────────────────────

pub(super) enum PciMatch {
    Predicate(fn(&PciDevice) -> bool),
    Class { class: u8, subclass: u8 },
    VendorDevice { vendor: u16, device: u16 },
    Family { vendor: u16, devices: &'static [u16] },
    Revision { vendor: u16, device: u16, min: u8, max: u8 },
}

pub(super) struct PciDriverEntry {
    pub match_rule: PciMatch,
    pub factory: fn(&PciDevice) -> Option<Box<dyn Driver>>,
    /// Higher = more specific match (vendor/device beats class)
    pub specificity: u8,
}

/// A built-in driver names this exact device. It may serve the device
/// without a binding, as the random number source does.
pub(super) fn has_exact_driver(dev: &PciDevice) -> bool {
    PCI_DRIVER_TABLE.iter().any(|entry| {
        !matches!(entry.match_rule, PciMatch::Class { .. }) && matches_pci(&entry.match_rule, dev)
    })
}

/// Start the built-in driver that names this device.
pub(super) fn probe_exact(dev: &PciDevice) -> Option<Box<dyn Driver>> {
    let entry = PCI_DRIVER_TABLE.iter().find(|entry| {
        !matches!(entry.match_rule, PciMatch::Class { .. }) && matches_pci(&entry.match_rule, dev)
    })?;
    (entry.factory)(dev)
}

pub(super) fn matches_pci(rule: &PciMatch, dev: &PciDevice) -> bool {
    match rule {
        PciMatch::Predicate(matches) => matches(dev),
        PciMatch::Family { vendor, devices } => {
            dev.vendor_id == *vendor && devices.contains(&dev.device_id)
        }
        PciMatch::Revision { vendor, device, min, max } => {
            dev.vendor_id == *vendor && dev.device_id == *device
                && (*min..=*max).contains(&dev.revision_id)
        }
        PciMatch::Class { class, subclass } => {
            dev.class_code == *class && dev.subclass == *subclass
        }
        PciMatch::VendorDevice { vendor, device } => {
            dev.vendor_id == *vendor && dev.device_id == *device
        }
    }
}

// ──────────────────────────────────────────────────────────────────────────────
// PCI Driver Table
//
// ┌──────────────┬──────────┬────────────────────────────────────────────────┐
// │ Match        │ ID       │ Driver                                         │
// ├──────────────┼──────────┼────────────────────────────────────────────────┤
// │ VendorDevice │ 1234:1111│ Bochs/QEMU VGA (GPU)                          │
// │ VendorDevice │ 80EE:BEEF│ VBoxVGA / VBoxSVGA (GPU, auto-detect)         │
// │ VendorDevice │ 15AD:0405│ VMware SVGA II (GPU)                          │
// │ VendorDevice │ 1AF4:1050│ VirtIO GPU                                    │
// │ VendorDevice │ 8086:100E│ Intel 82540EM Ethernet (Network, QEMU)        │
// │ VendorDevice │ 8086:100F│ Intel 82545EM Ethernet (Network, VMware)      │
// │ VendorDevice │ 8086:10D3│ Intel 82574L PCIe Ethernet (Network)           │
// │ VendorDevice │ 1000:0030│ LSI Logic Fusion-MPT SCSI (Storage)           │
// │ VendorDevice │ 1000:005x│ LSI Logic Fusion-MPT SAS (Storage)            │
// │ VendorDevice │ 1AF4:1004│ VirtIO SCSI (transitional)                    │
// │ VendorDevice │ 1AF4:1048│ VirtIO SCSI (modern)                          │
// │ VendorDevice │ 15AD:07C0│ VMware Paravirtual SCSI (Storage)             │
// │ VendorDevice │ 80EE:4E56│ VirtualBox NVMe (Storage)                     │
// │ VendorDevice │ 80EE:CAFE│ VirtualBox VMMDev (Guest Integration)         │
// │ VendorDevice │ 1AF4:1005│ VirtIO RNG (transitional)                    │
// │ VendorDevice │ 1AF4:1044│ VirtIO RNG (modern)                          │
// │ VendorDevice │ 1AF4:1000│ VirtIO Net (transitional)                    │
// │ VendorDevice │ 1AF4:1041│ VirtIO Net (modern)                          │
// │ VendorDevice │ 1AF4:1002│ VirtIO Balloon (transitional)                │
// │ VendorDevice │ 1AF4:1045│ VirtIO Balloon (modern)                      │
// │ VendorDevice │ 8086:25AB│ Intel i6300ESB Watchdog Timer                │
// ├──────────────┼──────────┼────────────────────────────────────────────────┤
// │ Class        │ 01:01    │ IDE Controller (Storage)                       │
// │ Class        │ 01:06    │ AHCI SATA Controller (Storage)                │
// │ Class        │ 01:08    │ NVMe Controller (Storage)                     │
// │ Revision     │ 10EC:8139│ RTL8139C+ Ethernet (revision 20–FE)           │
// │ Class        │ 03:00    │ Generic VGA (Display, fallback)               │
// │ Class        │ 04:01    │ Intel AC'97 Audio                             │
// │ Class        │ 04:03    │ Intel HDA Audio                               │
// │ Class        │ 0C:03    │ USB Controller (UHCI/OHCI/EHCI/xHCI)         │
// │ Class        │ 0C:05    │ SMBus Controller                              │
// └──────────────┴──────────┴────────────────────────────────────────────────┘
// ──────────────────────────────────────────────────────────────────────────────

pub(super) static PCI_DRIVER_TABLE: &[PciDriverEntry] = &[
    // ── Vendor/Device matches (specificity 2) ──
    // Match Intel cAVS before the class 04:01 AC97 fallback. Use the same
    // predicate here and for analog codec discovery in the HDA driver.
    PciDriverEntry {
        match_rule: PciMatch::Predicate(crate::drivers::audio::hda::is_cavs),
        factory: |pci| crate::drivers::audio::hda::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1234,
            device: 0x1111,
        },
        factory: |pci| crate::drivers::gpu::bochs_probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x80EE,
            device: 0xBEEF,
        },
        factory: |pci| crate::drivers::gpu::vbox_probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x15AD,
            device: 0x0405,
        },
        factory: |pci| crate::drivers::gpu::vmware_svga::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1050,
        },
        factory: |pci| crate::drivers::gpu::virtio_gpu::probe(pci),
        specificity: 2,
    },
    // VirtIO Serial/Console (transitional + modern)
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1003,
        },
        factory: |pci| crate::drivers::virtio::serial::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1043,
        },
        factory: |pci| crate::drivers::virtio::serial::probe(pci),
        specificity: 2,
    },
    // VirtIO Input (mouse/keyboard/tablet) — modern + transitional
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1052,
        },
        factory: |pci| crate::drivers::virtio::input::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1040,
        },
        factory: |pci| crate::drivers::virtio::input::probe(pci),
        specificity: 2,
    },
    #[cfg(target_arch = "x86_64")]
    PciDriverEntry {
        match_rule: PciMatch::Predicate(crate::drivers::comet::matches),
        factory: crate::drivers::comet::probe,
        specificity: 2,
    },
    #[cfg(target_arch = "x86_64")]
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice { vendor: 0x10EC, device: 0x522A },
        factory: crate::drivers::rts522a::native::probe,
        specificity: 2,
    },
    #[cfg(target_arch = "x86_64")]
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice { vendor: 0x10EC, device: 0x525A },
        factory: crate::drivers::rts522a::native::probe,
        specificity: 2,
    },
    #[cfg(target_arch = "x86_64")]
    PciDriverEntry {
        match_rule: PciMatch::Predicate(crate::drivers::network::i219::matches),
        factory: crate::drivers::network::i219::probe,
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x100E,
        },
        factory: |pci| crate::drivers::network::e1000::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x100F,
        },
        factory: |pci| crate::drivers::network::e1000::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x10D3,
        },
        factory: |pci| crate::drivers::network::e1000::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1000,
            device: 0x0030,
        },
        factory: |pci| crate::drivers::storage::scsi::probe_mpt(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1000,
            device: 0x0050,
        },
        factory: |pci| crate::drivers::storage::scsi::probe_mpt(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1000,
            device: 0x0054,
        },
        factory: |pci| crate::drivers::storage::scsi::probe_mpt(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1000,
            device: 0x0058,
        },
        factory: |pci| crate::drivers::storage::scsi::probe_mpt(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1004,
        },
        factory: |pci| crate::drivers::storage::scsi::probe_virtio(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1048,
        },
        factory: |pci| crate::drivers::storage::scsi::probe_virtio(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x15AD,
            device: 0x07C0,
        },
        factory: |pci| crate::drivers::storage::scsi::probe_pvscsi(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x80EE,
            device: 0x4E56,
        },
        factory: |pci| crate::drivers::storage::nvme::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x80EE,
            device: 0xCAFE,
        },
        factory: |pci| crate::drivers::vmmdev::probe(pci),
        specificity: 2,
    },
    // VirtIO RNG (transitional + modern)
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1005,
        },
        factory: |pci| crate::drivers::virtio::rng::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1044,
        },
        factory: |pci| crate::drivers::virtio::rng::probe(pci),
        specificity: 2,
    },
    // VirtIO Net (transitional + modern)
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1000,
        },
        factory: |pci| crate::drivers::network::virtio_net::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1041,
        },
        factory: |pci| crate::drivers::network::virtio_net::probe(pci),
        specificity: 2,
    },
    // VirtIO Balloon (transitional + modern)
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1002,
        },
        factory: |pci| crate::drivers::virtio::balloon::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1AF4,
            device: 0x1045,
        },
        factory: |pci| crate::drivers::virtio::balloon::probe(pci),
        specificity: 2,
    },
    // Intel i6300ESB Watchdog Timer
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x25AB,
        },
        factory: |pci| crate::drivers::watchdog::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x1022,
            device: 0x2000,
        },
        factory: |pci| crate::drivers::network::pcnet::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::Revision {
            vendor: 0x10EC,
            device: 0x8139,
            min: 0x20,
            max: 0xfe,
        },
        factory: |pci| crate::drivers::network::rtl8139cp::probe(pci),
        specificity: 3,
    },
    // ── Aquantia and Marvell AQtion, up to 10 Gbit/s ──
    PciDriverEntry {
        match_rule: PciMatch::Family {
            vendor: 0x1d6a,
            devices: crate::drivers::network::aquantia::IDS,
        },
        factory: crate::drivers::network::aquantia::probe,
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::Family {
            vendor: 0x1d6a,
            devices: crate::drivers::network::aquantia::SECOND_IDS,
        },
        factory: crate::drivers::network::aquantia::probe,
        specificity: 2,
    },
    // ── Atheros and Killer wired network, on gaming boards ──
    PciDriverEntry {
        match_rule: PciMatch::Family {
            vendor: 0x1969,
            devices: crate::drivers::network::atheros::IDS,
        },
        factory: crate::drivers::network::atheros::probe,
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::Family {
            vendor: 0x1969,
            devices: crate::drivers::network::atheros::EARLY_IDS,
        },
        factory: crate::drivers::network::atheros::probe,
        specificity: 2,
    },
    // ── Broadcom wired network, in many notebooks and office computers ──
    PciDriverEntry {
        match_rule: PciMatch::Family {
            vendor: 0x14E4,
            devices: crate::drivers::network::broadcom::IDS,
        },
        factory: crate::drivers::network::broadcom::probe,
        specificity: 2,
    },
    // ── NVIDIA nForce, part of the chipset until 2010 ──
    PciDriverEntry {
        match_rule: PciMatch::Family {
            vendor: 0x10DE,
            devices: crate::drivers::network::nforce::IDS,
        },
        factory: crate::drivers::network::nforce::probe,
        specificity: 2,
    },
    // ── Marvell Yukon 2, on many boards and in many notebooks until 2011 ──
    PciDriverEntry {
        match_rule: PciMatch::Family {
            vendor: 0x11AB,
            devices: crate::drivers::network::yukon::IDS,
        },
        factory: crate::drivers::network::yukon::probe,
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::Family {
            vendor: 0x1186,
            devices: crate::drivers::network::yukon::DLINK_IDS,
        },
        factory: crate::drivers::network::yukon::probe,
        specificity: 2,
    },
    // ── Realtek network adapters, on most consumer boards ──
    PciDriverEntry {
        match_rule: PciMatch::Family {
            vendor: 0x10EC,
            devices: crate::drivers::network::realtek::GIGABIT_IDS,
        },
        factory: crate::drivers::network::realtek::probe,
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::Family {
            vendor: 0x10EC,
            devices: crate::drivers::network::realtek::MULTIGIG_IDS,
        },
        factory: crate::drivers::network::realtek::probe,
        specificity: 2,
    },
    // ── Intel I225/I226/I210/I211 Ethernet ──
    PciDriverEntry {
        match_rule: PciMatch::Family {
            vendor: 0x8086,
            devices: crate::drivers::network::igc::PCI_IDS,
        },
        factory: |pci| crate::drivers::network::igc::probe(pci),
        specificity: 2,
    },
    // ── Intel WiFi (AX200, AX201, AX210, AX211, BE200, AC 9260/9560, AC 8265) ──
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x2723,
        },
        factory: |pci| crate::drivers::network::iwl_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x2725,
        },
        factory: |pci| crate::drivers::network::iwl_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x06F0,
        },
        factory: |pci| crate::drivers::network::iwl_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0xA0F0,
        },
        factory: |pci| crate::drivers::network::iwl_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x51F0,
        },
        factory: |pci| crate::drivers::network::iwl_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x54F0,
        },
        factory: |pci| crate::drivers::network::iwl_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x272B,
        },
        factory: |pci| crate::drivers::network::iwl_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x2526,
        },
        factory: |pci| crate::drivers::network::iwl_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x9DF0,
        },
        factory: |pci| crate::drivers::network::iwl_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0xA370,
        },
        factory: |pci| crate::drivers::network::iwl_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x8086,
            device: 0x24FD,
        },
        factory: |pci| crate::drivers::network::iwl_wifi::probe(pci),
        specificity: 2,
    },
    // ── Qualcomm Atheros WiFi (QCA6174, QCA9377, QCA6390, WCN6855) ──
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x168C,
            device: 0x003E,
        },
        factory: |pci| crate::drivers::network::ath_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x168C,
            device: 0x0042,
        },
        factory: |pci| crate::drivers::network::ath_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x168C,
            device: 0x0046,
        },
        factory: |pci| crate::drivers::network::ath_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x17CB,
            device: 0x1101,
        },
        factory: |pci| crate::drivers::network::ath_wifi::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::VendorDevice {
            vendor: 0x17CB,
            device: 0x1103,
        },
        factory: |pci| crate::drivers::network::ath_wifi::probe(pci),
        specificity: 2,
    },
    // Drives that the firmware hides behind Rapid Storage
    PciDriverEntry {
        match_rule: PciMatch::Family {
            vendor: 0x8086,
            devices: crate::drivers::storage::vmd::PCI_IDS,
        },
        factory: |pci| crate::drivers::storage::vmd::probe(pci),
        specificity: 2,
    },
    PciDriverEntry {
        match_rule: PciMatch::Predicate(crate::drivers::storage::vmd::is_raid_ahci),
        factory: |pci| crate::drivers::storage::ahci::probe(pci),
        specificity: 2,
    },
    // ── Class-based matches (specificity 1) ──
    PciDriverEntry {
        match_rule: PciMatch::Class {
            class: 0x01,
            subclass: 0x01,
        },
        factory: |pci| crate::drivers::storage::ide_probe(pci),
        specificity: 1,
    },
    PciDriverEntry {
        match_rule: PciMatch::Class {
            class: 0x01,
            subclass: 0x06,
        },
        factory: |pci| crate::drivers::storage::ahci::probe(pci),
        specificity: 1,
    },
    PciDriverEntry {
        match_rule: PciMatch::Class {
            class: 0x01,
            subclass: 0x08,
        },
        factory: |pci| crate::drivers::storage::nvme::probe(pci),
        specificity: 1,
    },
    // Ethernet class 02:00 has no shared register layout. Unknown IDs must
    // remain unbound for KDRV packages instead of trying an unrelated NIC.
    // WiFi controllers (PCI class 02:80 = Network controller: Other)
    PciDriverEntry {
        match_rule: PciMatch::Class {
            class: 0x02,
            subclass: 0x80,
        },
        factory: |pci| {
            match pci.vendor_id {
                0x8086 => crate::drivers::network::iwl_wifi::probe(pci),
                0x168C | 0x17CB => crate::drivers::network::ath_wifi::probe(pci),
                _ => None, // Unknown WiFi vendor
            }
        },
        specificity: 1,
    },
    PciDriverEntry {
        match_rule: PciMatch::Predicate(crate::drivers::gpu::intel_fb::owns_non_vga_display),
        factory: crate::drivers::gpu::intel_fb::probe,
        specificity: 1,
    },
    PciDriverEntry {
        match_rule: PciMatch::Class {
            class: 0x03,
            subclass: 0x00,
        },
        factory: |pci| {
            // Try vendor-specific GPU drivers before generic VGA
            match pci.vendor_id {
                0x8086 => crate::drivers::gpu::intel_fb::probe(pci),
                0x1002 => crate::drivers::gpu::amd_fb::probe(pci),
                0x10DE => crate::drivers::gpu::nvidia_fb::probe(pci),
                _ => crate::drivers::gpu::generic_vga_probe(pci),
            }
        },
        specificity: 1,
    },
    PciDriverEntry {
        match_rule: PciMatch::Class {
            class: 0x04,
            subclass: 0x01,
        },
        factory: |pci| crate::drivers::audio::ac97::probe(pci),
        specificity: 1,
    },
    PciDriverEntry {
        match_rule: PciMatch::Class {
            class: 0x04,
            subclass: 0x03,
        },
        factory: |pci| crate::drivers::audio::hda::probe(pci),
        specificity: 1,
    },
    PciDriverEntry {
        match_rule: PciMatch::Class {
            class: 0x0C,
            subclass: 0x03,
        },
        factory: |pci| crate::drivers::usb::probe(pci),
        specificity: 1,
    },
    PciDriverEntry {
        match_rule: PciMatch::Class {
            class: 0x0C,
            subclass: 0x05,
        },
        factory: |pci| crate::drivers::usb::smbus_probe(pci),
        specificity: 1,
    },
    // SD Host Controller (class 08:05) — SD/SDHC/SDXC card readers
    PciDriverEntry {
        match_rule: PciMatch::Class {
            class: 0x08,
            subclass: 0x05,
        },
        factory: |pci| crate::drivers::storage::sdhci::probe(pci),
        specificity: 1,
    },
];
