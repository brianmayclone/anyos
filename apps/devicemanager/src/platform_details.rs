//! Present confirmed capabilities separately from the product name.
use super::{t, Device};
use alloc::format;
use anyos_std::{fs, sys::PciDeviceInfo};
use libgpu::adapters;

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

/// Model reported by the wireless driver for boards it can operate. AX211
/// shares its PCI IDs with other modules, so only a match shows details.
fn wifi_model(p: &PciDeviceInfo) -> Option<u16> {
    match (p.vendor, p.product) {
        (0x8086, 0x2723) => Some(200),
        (0x8086, 0x2725) => Some(210),
        (0x8086, 0x51f0 | 0x51f1 | 0x54f0 | 0x7a70 | 0x7af0) => Some(211),
        _ => ax201(p).then_some(201),
    }
}

pub(super) fn product(p: &PciDeviceInfo) -> Option<&'static str> {
    if (p.vendor, p.class[0]) == (0x10de, 3) {
        return Some(libdevices::nvidia::name(p.product)
            .unwrap_or_else(|| t("NVIDIA graphics card", "NVIDIA-Grafikkarte")));
    }
    Some(match (p.vendor, p.product) {
        (0x8086, 0x9b41) => "Intel UHD Graphics",
        // The sound of graphics cards from the GTX 900 series on. Lower numbers are boards.
        (0x10de, 0x0fb0..) if p.class[0] == 4 => "NVIDIA HDMI/DisplayPort Audio",
        (0x8086, 0x51ca) => "Intel Smart Sound Audio",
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
        (0x8086, 0x1911) => "Intel GNA",
        _ => return None,
    })
}

pub(super) fn add(d: &mut Device, p: &PciDeviceInfo) {
    if let Some(model) = wifi_model(p) {
        use anyos_std::net;
        let mut buf = [0; 192];
        if let Some(reason) = net::wifi_ax201_reason(&mut buf) {
            d.add(t("Last error", "Letzter Fehler"), reason);
        }
        if let Some((_, checked, blocked, phase, beacons)) = (0..8)
            .map_while(net::wifi_intel_status).find(|s| s.0 == model)
        {
            d.add(t("Firmware file", "Firmwaredatei"), if checked {
                t("Verified", "Geprüft")
            } else {
                t("Unverified", "Ungeprüft")
            });
            if let Some(blocked) = blocked {
                d.add(t("Radio switch", "Funkschalter"), if blocked {
                    t("Blocked", "Gesperrt")
                } else {
                    t("Unblocked", "Freigegeben")
                });
            }
            if phase == 6 {
                d.add(t("Initial beacons", "Erste Beacons"), format!("{}{}", beacons, if beacons == 511 { "+" } else { "" }));
            }
            d.add(t("Radio startup", "Funkstart"), match phase {
                0 => t("Off", "Aus"),
                1 => t("Hardware checks", "Hardwareprüfung"),
                2 => t("Firmware startup", "Firmwarestart"),
                3 => t("Read NVM", "NVM lesen"),
                4 => t("Scan pending", "Suche ausstehend"),
                5 => t("Scan failed", "Suche fehlgeschlagen"),
                6 => t("Running", "Läuft"),
                _ => t("Unknown", "Unbekannt"),
            });
        }
        return;
    }
    if (p.vendor, p.product, p.bus, p.device, p.function) == (0x8086, 0x9b41, 0, 2, 0) {
        if let Some(reason) = adapters::intel_fallback(&mut [0; 192]) {
            d.add(t("2D fallback", "2D-Diagnose"), reason);
        }
    }
    if (p.vendor, p.class[0]) == (0x10de, 3) {
        let bdf = u16::from_be_bytes([p.bus, p.device << 3 | p.function]);
        if let Some(stats) = adapters::stats(bdf).filter(|s| s.vram_total != adapters::UNKNOWN) {
            d.add(t("Dedicated graphics memory", "Dedizierter Grafikspeicher"),
                  format!("{} MiB", stats.vram_total >> 20));
        }
        return;
    }
    if p.binding != 1 || p.vendor != 0x8086 {
        return;
    }
    if p.class[0] == 3 {
        let bdf = u16::from_be_bytes([p.bus, p.device << 3 | p.function]);
        if let Some(stats) = adapters::stats(bdf) {
            if stats.shared_buffers != adapters::UNKNOWN {
                d.add(
                    t("Shared display buffer", "Gemeinsamer Bildpuffer"),
                    format!("{} KiB", stats.shared_buffers / 1024),
                );
            }
            if p.driver == "Intel firmware display" {
                d.add(
                    t("2D acceleration", "2D-Beschleunigung"),
                    if stats.submissions == adapters::UNKNOWN {
                        t("CPU rendering", "CPU-Darstellung")
                    } else {
                        t("Hardware copy and fill", "Kopieren und Füllen per GPU")
                    },
                );
                if stats.submissions != adapters::UNKNOWN {
                    d.add(
                        t("Completed operations", "Abgeschlossene Vorgänge"),
                        format!("{}", stats.submissions),
                    );
                }
            }
        }
        return;
    }
    if !matches!(p.product, 0x02a4 | 0x51a4 | 0x02e0 | 0x51e0 | 0x02f9 | 0x1903 | 0xa71d) || !p.path.starts_with("/dev/char") {
        return;
    }
    let fd = fs::open(&p.path, 0);
    if fd == u32::MAX {
        return;
    }
    let mut buf = [0; 4];
    let count = fs::read(fd, &mut buf);
    fs::close(fd);
    if count != 4 {
        return;
    }
    let v = u32::from_le_bytes(buf);
    match p.product {
        0x02a4 | 0x51a4 => d.add(
            t("SPI configuration lock", "SPI-Konfigurationssperre"),
            if v & 0x8000 != 0 {
                t("Locked", "Gesperrt")
            } else {
                t("Unlocked", "Entsperrt")
            },
        ),
        0x02e0 | 0x51e0 => {
            d.add(
                t("ME firmware state", "ME-Firmwarezustand"),
                format!("0x{:X}", v & 15),
            );
            d.add(
                t("ME error code", "ME-Fehlercode"),
                format!("0x{:X}", (v >> 12) & 15),
            );
        }
        _ => {
            let temp = v as i32;
            let abs = temp.unsigned_abs();
            d.add(
                t("Temperature", "Temperatur"),
                format!(
                    "{}{}.{:01} °C",
                    if temp < 0 { "−" } else { "" },
                    abs / 10,
                    abs % 10
                ),
            );
        }
    }
}
