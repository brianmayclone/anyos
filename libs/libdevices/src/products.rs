//! Names of PCI devices for people, and what a device without a driver means.
//! Device Manager and Settings show the same.
use crate::{model::{self, Binding, Class}, names, nvidia, t};
use alloc::{format, string::String};
use anyos_std::sys::PciDeviceInfo;

/// Boards that pair the integrated controller of 10th and 11th generation
/// Core and related Atom platforms with an AX201.
fn ax201(p: &PciDeviceInfo) -> bool {
    p.vendor == 0x8086 && match (p.product, p.subsystem) {
        (0x02f0 | 0x06f0 | 0x34f0 | 0x3df0 | 0x4df0 | 0x43f0 | 0xa0f0,
            Some([0x8086, 0x0070 | 0x0074 | 0x0078 | 0x007c | 0x2074 | 0x4070])) => true,
        (0x02f0 | 0x06f0 | 0x34f0 | 0x3df0 | 0x4df0, Some([0x8086, 0x0310])) => true,
        (0x02f0 | 0x4df0 | 0xa0f0, Some([0x8086, 0x6074])) => true,
        (0xa0f0, Some([0x8086, 0x0a10])) => true,
        _ => false,
    }
}

/// Adapters that the built-in Intel driver is made for. The status is shown
/// for them even if the driver declined the radio on the board.
pub fn intel_wifi(p: &PciDeviceInfo) -> bool {
    match (p.vendor, p.product) {
        (0x8086, 0x2723 | 0x2725 | 0x51f0 | 0x51f1 | 0x54f0 | 0x7a70 | 0x7af0) => true,
        _ => ax201(p),
    }
}

/// What a driver reports about this very adapter. The PCI ID is no help: an
/// AX201 and an AX211 can have the same one, and a computer can have two.
pub fn at<T>(p: &PciDeviceInfo, mut reports: impl Iterator<Item = ([u8; 3], T)>) -> Option<T> {
    reports.find(|(place, _)| *place == [p.bus, p.device, p.function]).map(|(_, report)| report)
}

/// The model, for devices that many computers have
pub fn product(p: &PciDeviceInfo) -> Option<&'static str> {
    if (p.vendor, p.class[0]) == (0x10de, 3) {
        return Some(nvidia::name(p.product)
            .unwrap_or_else(|| t("NVIDIA graphics card", "NVIDIA-Grafikkarte")));
    }
    Some(match (p.vendor, p.product) {
        (0x8086, 0x9b41) => "Intel UHD Graphics",
        // The sound of graphics cards from the GTX 900 series on. Lower numbers are boards.
        (0x10de, 0x0fb0..) if p.class[0] == 4 => "NVIDIA HDMI/DisplayPort Audio",
        (0x8086, 0x51ca) => "Intel Smart Sound Audio",
        (0x10ec, 0xd723) => "Realtek Wi-Fi 4 RTL8723DE",
        (0x10ec, 0xb821 | 0xc821) => "Realtek Wi-Fi 5 RTL8821CE",
        (0x10ec, 0xb822) => "Realtek Wi-Fi 5 RTL8822BE",
        (0x10ec, 0xc822 | 0xc82f) => "Realtek Wi-Fi 5 RTL8822CE",
        (0x10ec, 0xb851) => "Realtek Wi-Fi 6 RTL8851BE",
        (0x10ec, 0x8852 | 0xa85a) => "Realtek Wi-Fi 6 RTL8852AE",
        (0x10ec, 0xb520) => "Realtek Wi-Fi 6 RTL8852BTE",
        (0x10ec, 0xb852) => "Realtek Wi-Fi 6 RTL8852BE",
        (0x10ec, 0x522a) => "Realtek RTS522A SD",
        (0x8086, 0x15bf) => "Intel JHL6240 Thunderbolt 3",
        (0x8086, 0x2723) => "Intel Wi-Fi 6 AX200",
        (0x8086, 0x2725) => "Intel Wi-Fi 6E AX210",
        (0x8086, _) if ax201(p) => "Intel Wi-Fi 6 AX201",
        (0x8086, 0x0d4f) => "Intel Ethernet I219-V",
        (0x8086, 0x02ef | 0x51ef) => "Intel PCH Shared SRAM",
        (0x8086, _) if p.class[..2] == [7, 0x80] && [p.bus, p.device] == [0, 0x16] => "Intel Management Engine Interface",
        (0x8086, 0x02a4 | 0x51a4) => "Intel PCH SPI Flash",
        (0x8086, 0x02f9) => "Intel PCH Thermal",
        (0x8086, 0x1903 | 0xa71d) => "Intel Processor Thermal",
        (0x8086, 0xa77d) => "Intel Platform Monitoring Technology",
        (0x8086, _) if gna(p) => "Intel GNA",
        _ => return None,
    })
}

/// The arithmetic unit for speech recognition in Intel processors. Nothing in
/// anyOS has work for it.
fn gna(p: &PciDeviceInfo) -> bool {
    p.vendor == 0x8086 && p.class[..2] == [8, 0x80]
        && matches!(p.product, 0x1911 | 0x3190 | 0x4511 | 0x4c11 | 0x4e11 | 0x464f | 0x5a11 | 0x8a11 | 0x9a11 | 0xa74f)
}

/// The model, or else the maker and what the device is
pub fn name(p: &PciDeviceInfo) -> String {
    if let Some(product) = product(p) {
        return product.into();
    }
    let (english, german) = names::role(p.class);
    let role = t(english, german);
    match names::maker(p.vendor) {
        Some(maker) => format!("{maker} {role}"),
        None => format!("{role} · {:04X}:{:04X}", p.vendor, p.product),
    }
}

/// The same for a list that has the number elsewhere
pub fn spoken(p: &PciDeviceInfo) -> String {
    if product(p).is_some() || names::maker(p.vendor).is_some() {
        return name(p);
    }
    let (english, german) = names::role(p.class);
    let role = t(english, german);
    // Alone it begins a line.
    let first = role.chars().next().map_or(0, char::len_utf8);
    format!("{}{}", role[..first].to_uppercase(), &role[first..])
}

pub fn class(p: &PciDeviceInfo) -> Class {
    match (p.vendor, p.product) {
        (0x8086, 0x02ef) => Class::System,
        // Management Engine
        (0x8086, _) if p.class[..2] == [7, 0x80] => Class::System,
        (0x10ec, 0x522a) => Class::Storage,
        _ => model::pci(p.class),
    }
}

/// Like the state in the kernel, but nobody has to look for a driver for a
/// device that anyOS has no use for.
pub fn binding(p: &PciDeviceInfo) -> Binding {
    match Binding::from(p.binding) {
        Binding::Missing if gna(p) => Binding::Detected,
        binding => binding,
    }
}

/// Why a device has no driver
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gap {
    /// It works without one.
    NotNeeded,
    /// It would bring nothing.
    NotUsed,
    /// Only read-only identification and optional firmware checks are available.
    InventoryOnly,
    /// The driver is there, but switched off.
    SwitchedOff,
    Thunderbolt,
    Failed,
    Unsupported,
}

/// `None` for a device with a driver, and for bridges, which every computer has.
pub fn gap(p: &PciDeviceInfo) -> Option<Gap> {
    Some(match binding(p) {
        Binding::Bound => return None,
        Binding::Detected if gna(p) => Gap::NotUsed,
        Binding::Detected if p.class[0] == 6 || !p.driver.is_empty() => return None,
        Binding::Detected => Gap::NotNeeded,
        Binding::Failed => Gap::Failed,
        Binding::Missing if (p.vendor, p.product, p.class[0]) == (0x10de, 0x1d34, 3) => Gap::InventoryOnly,
        Binding::Missing if (p.vendor, p.class[0]) == (0x10de, 3) && nvidia::name(p.product).is_some() => Gap::SwitchedOff,
        Binding::Missing if (p.vendor, p.product) == (0x8086, 0x15bf) || p.class == [0x0c, 3, 0x40] => Gap::Thunderbolt,
        Binding::Missing => Gap::Unsupported,
    })
}
