//! Present confirmed capabilities separately from the product name.
use super::{t, Device};
use alloc::format;
use anyos_std::{fs, sys::PciDeviceInfo};
use libgpu::adapters;

pub(super) fn product(p: &PciDeviceInfo) -> Option<&'static str> {
    Some(match (p.vendor, p.product) {
        (0x8086, 0x9b41) => "Intel UHD Graphics",
        (0x10de, 0x1d34) => "NVIDIA Quadro P520",
        (0x10ec, 0x522a) => "Realtek RTS522A SD",
        (0x8086, 0x15bf) => "Intel JHL6240 Thunderbolt 3",
        (0x8086, 0x02f0) if p.subsystem == Some([0x8086, 0x0074]) => "Intel Wi-Fi 6 AX201",
        (0x8086, 0x0d4f) => "Intel Ethernet I219-V",
        (0x8086, 0x02ef) => "Intel PCH Shared SRAM",
        (0x8086, 0x02e0) => "Intel Management Engine Interface",
        (0x8086, 0x02a4) => "Intel PCH SPI Flash",
        (0x8086, 0x02f9) => "Intel PCH Thermal",
        (0x8086, 0x1903) => "Intel Processor Thermal",
        (0x8086, 0x1911) => "Intel GNA",
        _ => return None,
    })
}

pub(super) fn add(d: &mut Device, p: &PciDeviceInfo) {
    if (p.vendor, p.product, p.class[0]) == (0x10de, 0x1d34, 3) {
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
    if !matches!(p.product, 0x02a4 | 0x02e0 | 0x02f9 | 0x1903) || !p.path.starts_with("/dev/char") {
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
        0x02a4 => d.add(
            t("SPI configuration lock", "SPI-Konfigurationssperre"),
            if v & 0x8000 != 0 {
                t("Locked", "Gesperrt")
            } else {
                t("Unlocked", "Entsperrt")
            },
        ),
        0x02e0 => {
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
