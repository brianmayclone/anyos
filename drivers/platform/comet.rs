// SPDX-License-Identifier: MIT
//! Read-only platform telemetry. Never change cooling policy, start a flash
//! cycle, or take ownership of an ME mailbox from the firmware.
fn pch_temp(enable: u8, raw: u16) -> Option<i32> {
    if enable == 0xff || enable & 1 == 0 || raw > 0x1ff {
        return None;
    }
    let value = i32::from(raw) * 5 - 500;
    (-500..=1500).contains(&value).then_some(value)
}

fn flash_status(raw: u32) -> Option<u32> {
    // HSFSTS. Expose descriptor validity, lock and busy, no flash data.
    (raw != u32::MAX && raw & 0x4000 != 0).then_some(raw & 0xc020)
}

/// Main ME functions of mobile and desktop chipsets since Haswell. All have the
/// first status word at 0x40 of their configuration space. The second function
/// and the one for touch screens (iTouch) are left out, and so are servers.
/// The list of IDs follows hw-me-regs.h of Linux 6.18.
const ME: [u16; 31] = [
    0x8c3a, 0x8cba, 0x9c3a, 0x9cba, // Lynx Point, Wildcat Point
    0x9d3a, 0xa13a, 0xa2ba, // Sunrise Point, Kaby Point
    0x9de0, 0xa360, // Cannon Point
    0x02e0, 0x06e0, 0xa3ba, // Comet Point
    0x34e0, 0x38e0, 0x4de0, // Ice Lake, Jasper Lake
    0xa0e0, 0x43e0, // Tiger Lake
    0x51e0, 0x54e0, 0x7a60, 0x7ae8, 0x7a68, // Alder Lake, Raptor Lake
    0x7e70, 0x7f68, 0x7770, // Meteor Lake, Arrow Lake
    0xa870, 0xe370, 0xe470, 0x4d70, // Lunar Lake, Panther Lake, Wildcat Lake
    0x5a9a, 0x319a, // Apollo Lake, Gemini Lake
];
/// Device number of the ME on bus 0, or None if the ID is not one.
fn me_slot(id: u16) -> Option<u8> {
    ME.contains(&id).then_some(if matches!(id, 0x5a9a | 0x319a) { 0x0f } else { 0x16 })
}

fn firmware_status(raw: u32) -> Option<u32> {
    // HFSTS1 working state, operation state, error code and mode.
    (!matches!(raw, 0 | u32::MAX)).then_some(raw & 0x000f_ff0f)
}

// Raptor Lake processor thermal participant BAR0 contains the package's
// absolute temperature at 0x5978 and Tjmax at 0x599c. Both fields are
// unsigned degrees Celsius (see Linux processor_thermal_device_pci.c).
fn processor_temp(raw: u32, target: u32) -> Option<i32> {
    if raw == u32::MAX || target == u32::MAX {
        return None;
    }
    let temp = (raw & 0xff) as i32;
    let tjmax = (target >> 16) & 0xff;
    if !(60..=125).contains(&tjmax) || !(1..=125).contains(&temp) {
        return None;
    }
    Some(temp * 10)
}

pub use native::*;

mod native {
    use super::*;
    use crate::arch::x86::pad_host::DeviceMapping;
    use crate::drivers::{
        hal::{Driver, DriverError, DriverType},
        pci::{pci_config_read32, PciDevice},
        thermal,
    };
    use crate::sync::spinlock::Spinlock;
    use alloc::boxed::Box;

    const PROCESSOR_PAGE: u64 = 0x5000;
    const PROCESSOR_TEMP: u64 = 0x5978 - PROCESSOR_PAGE;
    const PROCESSOR_TJMAX: u64 = 0x599c - PROCESSOR_PAGE;

    struct Registers {
        pci: PciDevice,
        map: Option<DeviceMapping>,
    }

    impl Registers {
        fn config(&self, reg: u8) -> u32 {
            let p = &self.pci;
            pci_config_read32(p.bus, p.device, p.function, reg)
        }

        fn bar(&self) -> Option<u64> {
            let low = self.config(0x10);
            let command = self.config(4) as u16;
            if low != self.pci.bars[0] || command == u16::MAX || command & 2 == 0 {
                return None;
            }
            let high = match low & 15 {
                0 => 0,
                4 if self.config(0x14) == self.pci.bars[1] => self.pci.bars[1],
                _ => return None,
            };
            let base = (u64::from(high) << 32) | u64::from(low & !15);
            // The processor participant uses a BAR aperture that includes
            // the thermal register page. Require at least the corresponding
            // natural alignment before accessing that page.
            let alignment = if self.pci.device_id == 0xa71d {
                65536
            } else {
                4096
            };
            (base >= 0x100000 && base & (alignment - 1) == 0).then_some(base)
        }

        fn validate_identity(&self) -> Option<()> {
            let class = u32::from(self.pci.class_code) << 24
                | u32::from(self.pci.subclass) << 16
                | u32::from(self.pci.prog_if) << 8;
            if self.config(0) != (u32::from(self.pci.device_id) << 16 | 0x8086)
                || self.config(8) & 0xffff_ff00 != class
                || (self.config(0x0c) >> 16) & 0x7f != 0
            {
                return None;
            }
            Some(())
        }

        fn sample(&self) -> Option<u32> {
            self.validate_identity()?;
            match self.pci.device_id {
                id if me_slot(id).is_some() => return firmware_status(self.config(0x40)),
                0x1903 => return thermal::read_package_dts().map(|v| v as u32),
                _ => {}
            }
            self.bar()?;
            let base = self.map.as_ref()?.base();
            // The mapping covers one page. Access only documented register
            // widths in the selected function, with memory decoding enabled.
            unsafe {
                match self.pci.device_id {
                    0x02f9 => pch_temp(
                        ((base + 8) as *const u8).read_volatile(),
                        (base as *const u16).read_volatile(),
                    )
                    .map(|v| v as u32),
                    0x02a4 | 0x51a4 => flash_status(((base + 4) as *const u32).read_volatile()),
                    0xa71d => processor_temp(
                        ((base + PROCESSOR_TEMP) as *const u32).read_volatile(),
                        ((base + PROCESSOR_TJMAX) as *const u32).read_volatile(),
                    )
                    .map(|v| v as u32),
                    _ => None,
                }
            }
        }
    }

    static PCH: Spinlock<Option<Registers>> = Spinlock::new(None);
    static PROCESSOR: Spinlock<Option<Registers>> = Spinlock::new(None);
    pub fn temperature() -> Option<i32> {
        PCH.lock().as_ref()?.sample().map(|t| t as i32)
    }

    pub fn processor_temperature() -> Option<i32> {
        PROCESSOR.lock().as_ref()?.sample().map(|t| t as i32)
    }

    enum Monitor {
        Chipset,
        Processor,
        Local(Registers),
    }
    impl Driver for Monitor {
        fn name(&self) -> &str {
            match self {
                Self::Chipset => "Intel PCH thermal sensor",
                Self::Processor => "Intel processor thermal participant",
                Self::Local(r) => match r.pci.device_id {
                    0x1903 => "Intel package thermal sensor",
                    0x02a4 | 0x51a4 => "Intel SPI lock monitor",
                    _ => "Intel ME firmware status",
                },
            }
        }
        fn driver_type(&self) -> DriverType {
            DriverType::Char
        }
        fn init(&mut self) -> Result<(), DriverError> {
            Ok(())
        }
        // Single little-endian word. Thermal readings are signed tenths of
        // a degree Celsius. Other devices expose the masked status above.
        fn read(&self, offset: usize, buf: &mut [u8]) -> Result<usize, DriverError> {
            if offset >= 4 || buf.is_empty() {
                return Ok(0);
            }
            let sample = match self {
                Self::Chipset => temperature().map(|v| v as u32),
                Self::Processor => processor_temperature().map(|v| v as u32),
                Self::Local(r) => r.sample(),
            }
            .ok_or(DriverError::IoError)?;
            let n = (4 - offset).min(buf.len());
            buf[..n].copy_from_slice(&sample.to_le_bytes()[offset..offset + n]);
            Ok(n)
        }
        fn write(&self, _: usize, _: &[u8]) -> Result<usize, DriverError> {
            Err(DriverError::NotSupported)
        }
        fn ioctl(&mut self, _: u32, _: u32) -> Result<u32, DriverError> {
            Err(DriverError::NotSupported)
        }
    }
    pub fn matches(p: &PciDevice) -> bool {
        p.vendor_id == 0x8086
            && p.bus == 0
            && p.prog_if == 0
            && p.header_type & 0x7f == 0
            && (matches!(
                (p.device_id, p.device, p.function, p.class_code, p.subclass),
                (0x02f9, 0x12, 0, 0x11, 0x80)
                    | (0x1903, 4, 0, 0x11, 0x80)
                    | (0xa71d, 4, 0, 0x11, 0x80)
                    | (0x02a4 | 0x51a4, 0x1f, 5, 0x0c, 0x80)
            ) || (me_slot(p.device_id) == Some(p.device)
                && (p.function, p.class_code, p.subclass) == (0, 7, 0x80)))
    }

    pub fn probe(p: &PciDevice) -> Option<Box<dyn Driver>> {
        if !matches(p) {
            return None;
        }
        let mut r = Registers {
            pci: p.clone(),
            map: None,
        };
        if matches!(p.device_id, 0x02f9 | 0x02a4 | 0x51a4 | 0xa71d) {
            // Enumeration may be stale. Check the live function before mapping it.
            r.validate_identity()?;
            let offset = if p.device_id == 0xa71d {
                PROCESSOR_PAGE
            } else {
                0
            };
            r.map = Some(DeviceMapping::new(r.bar()?.checked_add(offset)?, 4096)?);
        }
        r.sample()?;
        if p.device_id == 0x02f9 {
            *PCH.lock() = Some(r);
            Some(Box::new(Monitor::Chipset))
        } else if p.device_id == 0xa71d {
            *PROCESSOR.lock() = Some(r);
            Some(Box::new(Monitor::Processor))
        } else {
            Some(Box::new(Monitor::Local(r)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn half_degrees_and_invalid_sources() {
        assert_eq!(pch_temp(0x81, 181), Some(405));
        assert_eq!(pch_temp(1, 99), Some(-5));
        assert_eq!(pch_temp(0x80, 181), None);
        assert_eq!(pch_temp(0xff, 181), None);
        assert_eq!(pch_temp(1, 0xffff), None);
    }
    #[test]
    fn status_masks_hide_control_bits() {
        assert_eq!(flash_status(0x1234c027), Some(0xc020));
        assert_eq!(flash_status(u32::MAX), None);
        assert_eq!(flash_status(0), None);
        assert_eq!(firmware_status(0x12345675), Some(0x45605));
        assert_eq!(firmware_status(u32::MAX), None);
    }
    #[test]
    fn processor_temperature_uses_absolute_degrees() {
        assert_eq!(processor_temp(0x1234_5629, 100 << 16), Some(410));
        assert_eq!(processor_temp(105, 100 << 16), Some(1050));
        assert_eq!(processor_temp(0, 100 << 16), None);
        assert_eq!(processor_temp(126, 100 << 16), None);
        assert_eq!(processor_temp(40, 0), None);
        assert_eq!(processor_temp(40, 126 << 16), None);
        assert_eq!(processor_temp(40, u32::MAX), None);
        assert_eq!(processor_temp(u32::MAX, 100 << 16), None);
    }
}
