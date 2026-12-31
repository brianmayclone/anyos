//! Present confirmed capabilities separately from the product name.
use super::{t, Device};
use alloc::format;
use anyos_std::{fs, sys::PciDeviceInfo};
use libdevices::products;
use libgpu::adapters;

pub(super) fn add(d: &mut Device, p: &PciDeviceInfo) {
    use anyos_std::net;
    let radios = (0..8).map_while(|i| Some((net::wifi_intel_location(i)?, net::wifi_intel_status(i)?)));
    // The AC 9260 is only identified, no driver of ours can start it.
    let status = products::at(p, radios).filter(|s| s.0 != 9260);
    if status.is_some() || products::intel_wifi(p) {
        let mut buf = [0; 192];
        let reason = net::wifi_ax201_reason(&mut buf).map(crate::wireless::reason);
        let runs = status.is_some_and(|s| s.3 != 0);
        if !runs {
            d.idle = Some(reason.clone().unwrap_or_default());
        }
        // A Windows driver has nothing to do with the errors of ours.
        if let Some(reason) = reason.filter(|_| runs || p.driver.is_empty()) {
            d.add(t("Last error", "Letzter Fehler"), reason);
        }
        if let Some((_, checked, blocked, phase, beacons)) = status {
            if runs {
                d.add(t("Firmware file", "Firmwaredatei"), if checked {
                    t("Verified", "Geprüft")
                } else {
                    t("Unverified", "Ungeprüft")
                });
            }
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
            if !runs {
                return;
            }
            d.add(t("Radio startup", "Funkstart"), match phase {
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
    if (p.vendor, p.product, p.bus, p.device, p.function) == (0x8086, 0x9b41, 0, 2, 0) && p.driver == "Intel firmware display" {
        if let Some(reason) = adapters::intel_fallback(&mut [0; 192]) {
            d.add(t("2D fallback", "2D-Diagnose"), reason);
        }
    }
    if (p.vendor, p.class[0]) == (0x10de, 3) {
        if products::gap(p) == Some(products::Gap::InventoryOnly) {
            d.add(t("3D acceleration", "3D-Beschleunigung"), t("Not supported", "Nicht unterstützt"));
        }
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
    let me = p.driver == "Intel ME firmware status";
    if !(me || matches!(p.product, 0x02a4 | 0x51a4 | 0x02f9 | 0x1903 | 0xa71d)) || !p.path.starts_with("/dev/char") {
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
        _ if me => {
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
