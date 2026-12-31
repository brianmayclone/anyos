// SPDX-License-Identifier: MIT
//! Native platform driver with simulated PCI configuration and MMIO.
//! rustc --edition 2021 --test tests/drivers/intel_platform.rs -o /tmp/intel-platform-test
#![allow(dead_code)]
extern crate alloc;
use std::sync::Mutex;

#[path = "../../drivers/platform/comet.rs"]
mod comet;

mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self {
                Self(std::sync::Mutex::new(value))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}

mod drivers {
    pub mod pci {
        #[derive(Clone)]
        pub struct PciDevice {
            pub bus: u8,
            pub device: u8,
            pub function: u8,
            pub vendor_id: u16,
            pub device_id: u16,
            pub class_code: u8,
            pub subclass: u8,
            pub prog_if: u8,
            pub header_type: u8,
            pub bars: [u32; 6],
        }

        pub fn pci_config_read32(bus: u8, dev: u8, fun: u8, reg: u8) -> u32 {
            let guard = crate::MODEL.lock().unwrap();
            let m = guard.as_ref().unwrap();
            if (bus, dev, fun) != (m.pci.bus, m.pci.device, m.pci.function) {
                return u32::MAX;
            }
            m.config[usize::from(reg) / 4]
        }
    }
    pub mod hal {
        #[derive(Debug, PartialEq, Eq)]
        pub enum DriverError {
            IoError,
            NotSupported,
        }
        pub enum DriverType {
            Char,
            Sensor,
        }
        pub trait Driver: Send {
            fn name(&self) -> &str;
            fn driver_type(&self) -> DriverType;
            fn init(&mut self) -> Result<(), DriverError>;
            fn read(&self, offset: usize, buf: &mut [u8]) -> Result<usize, DriverError>;
            fn write(&self, offset: usize, data: &[u8]) -> Result<usize, DriverError>;
            fn ioctl(&mut self, cmd: u32, arg: u32) -> Result<u32, DriverError>;
        }
    }
    pub mod thermal {
        pub fn read_package_dts() -> Option<i32> {
            Some(420)
        }
    }
}

mod arch {
    pub mod x86 {
        pub mod pad_host {
            pub struct DeviceMapping(u64);
            impl DeviceMapping {
                pub fn new(phys: u64, len: usize) -> Option<Self> {
                    let mut guard = crate::MODEL.lock().unwrap();
                    let m = guard.as_mut().unwrap();
                    m.mappings.push((phys, len));
                    let offset = usize::try_from(phys.checked_sub(m.physical_base)?).ok()?;
                    if !m.mapping_enabled
                        || len == 0
                        || offset & 4095 != 0
                        || len & 4095 != 0
                        || offset.checked_add(len)? > m.mmio.len() * 4
                    {
                        return None;
                    }
                    Some(Self(m.mmio.as_mut_ptr() as u64 + offset as u64))
                }
                pub fn base(&self) -> u64 {
                    self.0
                }
            }
        }
    }
}

use drivers::{
    hal::{Driver, DriverError},
    pci::PciDevice,
};
const PHYS: u64 = 0x8000_0000;
static SERIAL: Mutex<()> = Mutex::new(());
static MODEL: Mutex<Option<Model>> = Mutex::new(None);

struct Model {
    pci: PciDevice,
    config: [u32; 64],
    // Tests are serialized. Retain backing because the driver has static slots.
    mmio: &'static mut [u32],
    physical_base: u64,
    mapping_enabled: bool,
    mappings: Vec<(u64, usize)>,
}

fn setup(id: u16) -> PciDevice {
    let (device, function, class_code, subclass) = match id {
        0x51a4 | 0x02a4 => (0x1f, 5, 0x0c, 0x80),
        0x5a9a | 0x319a => (0x0f, 0, 7, 0x80),
        0xa71d => (4, 0, 0x11, 0x80),
        _ => (0x16, 0, 7, 0x80),
    };
    let pci = PciDevice {
        bus: 0,
        device,
        function,
        class_code,
        subclass,
        vendor_id: 0x8086,
        device_id: id,
        prog_if: 0,
        header_type: 0,
        bars: [PHYS as u32, 0, 0, 0, 0, 0],
    };
    let mut config = [0; 64];
    config[0] = u32::from(id) << 16 | 0x8086;
    config[1] = 2;
    config[2] = u32::from(class_code) << 24 | u32::from(subclass) << 16;
    config[4] = pci.bars[0];
    config[0x40 / 4] = 0x1234_5675;
    let mmio = Box::leak(vec![0u32; 0x6000 / 4].into_boxed_slice());
    mmio[0x04 / 4] = 0x1234_c027;
    mmio[0x5978 / 4] = 0x1234_563a;
    mmio[0x599c / 4] = 0x1264_5678;
    *MODEL.lock().unwrap() = Some(Model {
        pci: pci.clone(),
        config,
        mmio,
        physical_base: PHYS,
        mapping_enabled: true,
        mappings: vec![],
    });
    pci
}

fn model(f: impl FnOnce(&mut Model)) {
    f(MODEL.lock().unwrap().as_mut().unwrap());
}

fn read_word(driver: &dyn Driver) -> Result<u32, DriverError> {
    let mut bytes = [0; 4];
    assert_eq!(driver.read(0, &mut bytes)?, 4);
    Ok(u32::from_le_bytes(bytes))
}

#[test]
fn spi_reports_masked_status_and_validates_live_bar() {
    let _serial = SERIAL.lock().unwrap();
    for id in [0x02a4, 0x51a4] {
        let pci = setup(id);
        let mut driver = comet::probe(&pci).expect("Intel SPI status");
        assert_eq!(driver.init(), Ok(()));
        assert_eq!(read_word(&*driver), Ok(0xc020));
        let mut partial = [0xff; 4];
        assert_eq!(driver.read(1, &mut partial), Ok(3));
        assert_eq!(partial, [0xc0, 0, 0, 0xff]);
        assert_eq!(driver.read(4, &mut partial), Ok(0));
        assert_eq!(driver.write(0, &[0]), Err(DriverError::NotSupported));
        assert_eq!(driver.ioctl(0, 0), Err(DriverError::NotSupported));
        model(|m| {
            assert_eq!(m.mmio[1], 0x1234_c027);
            assert_eq!(m.mappings, vec![(PHYS, 4096)]);
            m.config[4] += 0x1000;
        });
        assert_eq!(read_word(&*driver), Err(DriverError::IoError));
    }
}

#[test]
fn me_status_never_maps_mmio() {
    let _serial = SERIAL.lock().unwrap();
    let ids = [
        0x02e0, 0x51e0, 0x8c3a, 0x8cba, 0x9c3a, 0x9cba, 0x9d3a, 0xa13a, 0xa2ba, 0x9de0, 0xa360, 0x06e0,
        0xa3ba, 0x34e0, 0x38e0, 0x4de0, 0xa0e0, 0x43e0, 0x54e0, 0x7a60, 0x7ae8, 0x7a68, 0x7e70, 0x7f68,
        0x7770, 0xa870, 0xe370, 0xe470, 0x4d70, 0x5a9a, 0x319a,
    ];
    for id in ids {
        let pci = setup(id);
        model(|m| {
            m.config[1] = 0;
            m.mapping_enabled = false;
        });
        let mut driver = comet::probe(&pci).expect("Intel ME status");
        assert_eq!(read_word(&*driver), Ok(0x45605));
        // These requests reach only the mock. The status interface must
        // reject them even if a caller supplies a valid register offset.
        assert_eq!(driver.write(0, &[0; 4]), Err(DriverError::NotSupported));
        assert_eq!(driver.ioctl(0, 0), Err(DriverError::NotSupported));
        model(|m| {
            assert_eq!(m.config[0x40 / 4], 0x1234_5675);
            m.config[0x40 / 4] = 0;
        });
        assert_eq!(read_word(&*driver), Err(DriverError::IoError));
        model(|m| m.config[0x40 / 4] = 0xffff_fff5);
        assert_eq!(read_word(&*driver), Ok(0x000f_ff05));
        model(|m| {
            assert!(m.mappings.is_empty());
            m.config[0x40 / 4] = u32::MAX;
        });
        assert_eq!(read_word(&*driver), Err(DriverError::IoError));
        assert!(comet::probe(&pci).is_none());
    }
}

#[test]
fn other_me_functions_are_left_alone() {
    let _serial = SERIAL.lock().unwrap();
    // Second function, touch screen, server and an ID in the wrong slot
    for id in [0x9d3b, 0x9d3e, 0x02e4, 0xa1ba] {
        assert!(comet::probe(&setup(id)).is_none(), "{id:#x}");
    }
    let mut moved = setup(0x5a9a);
    moved.device = 0x16;
    assert!(!comet::matches(&moved));
}

#[test]
fn processor_temperature_is_absolute_and_sampled_again() {
    let _serial = SERIAL.lock().unwrap();
    let pci = setup(0xa71d);
    let driver = comet::probe(&pci).expect("Raptor Lake processor thermal");
    assert_eq!(read_word(&*driver), Ok(580));
    assert_eq!(comet::processor_temperature(), Some(580));
    model(|m| {
        assert_eq!(m.mappings, vec![(PHYS + 0x5000, 4096)]);
        m.mmio[0x5978 / 4] = 0x1234_5649;
    });
    assert_eq!(read_word(&*driver), Ok(730));
    assert_eq!(comet::processor_temperature(), Some(730));
    model(|m| m.mmio[0x5978 / 4] = u32::MAX);
    assert_eq!(read_word(&*driver), Err(DriverError::IoError));
    assert_eq!(comet::processor_temperature(), None);
}

#[test]
fn processor_probe_refuses_invalid_registers_and_mapping() {
    let _serial = SERIAL.lock().unwrap();
    let pci = setup(0xa71d);
    model(|m| m.mmio[0x599c / 4] = u32::MAX);
    assert!(comet::probe(&pci).is_none());
    model(|m| m.mmio[0x599c / 4] = 0);
    assert!(comet::probe(&pci).is_none());
    model(|m| {
        m.mmio[0x599c / 4] = 100 << 16;
        m.mapping_enabled = false;
    });
    assert!(comet::probe(&pci).is_none());
    model(|m| {
        m.mapping_enabled = true;
        m.config[1] = 0;
    });
    assert!(comet::probe(&pci).is_none());
}

#[test]
fn pci_identity_and_function_must_match() {
    let _serial = SERIAL.lock().unwrap();
    for id in [0x51a4, 0x51e0, 0x9d3a, 0x5a9a, 0xa71d] {
        let pci = setup(id);
        assert!(comet::matches(&pci));
        for changed in [
            PciDevice {
                vendor_id: 0xffff,
                ..pci.clone()
            },
            PciDevice {
                device_id: 0xffff,
                ..pci.clone()
            },
            PciDevice {
                function: pci.function ^ 1,
                ..pci.clone()
            },
            PciDevice {
                class_code: pci.class_code ^ 1,
                ..pci.clone()
            },
            PciDevice {
                subclass: pci.subclass ^ 1,
                ..pci.clone()
            },
            PciDevice {
                bus: 1,
                ..pci.clone()
            },
            PciDevice {
                header_type: 1,
                ..pci.clone()
            },
        ] {
            assert!(!comet::matches(&changed));
            assert!(comet::probe(&changed).is_none());
        }
        model(|m| m.config[0] = u32::MAX);
        assert!(comet::probe(&pci).is_none());
        model(|m| {
            m.config[0] = u32::from(id) << 16 | 0x8086;
            m.config[2] ^= 1 << 24;
        });
        assert!(comet::probe(&pci).is_none());
    }
}

#[test]
fn processor_above_four_gib_rechecks_upper_bar_and_command() {
    let _serial = SERIAL.lock().unwrap();
    let mut pci = setup(0xa71d);
    pci.bars[0] |= 4;
    pci.bars[1] = 1;
    let high_base = PHYS | (1 << 32);
    model(|m| {
        m.physical_base = high_base;
        m.config[4] = pci.bars[0];
        m.config[5] = pci.bars[1];
    });
    let driver = comet::probe(&pci).expect("64-bit processor thermal BAR");
    assert_eq!(read_word(&*driver), Ok(580));
    model(|m| {
        assert_eq!(m.mappings, vec![(high_base + 0x5000, 4096)]);
        m.config[5] = 0;
    });
    assert_eq!(comet::processor_temperature(), None);
    model(|m| {
        m.config[5] = 1;
        m.config[1] = u32::MAX;
    });
    assert_eq!(read_word(&*driver), Err(DriverError::IoError));
}

#[test]
fn stale_functions_are_rejected_before_mapping() {
    let _serial = SERIAL.lock().unwrap();
    for id in [0x02a4, 0x51a4, 0xa71d] {
        for (index, mask) in [(0, 1), (0, 1 << 16), (2, 1 << 8), (3, 1 << 16)] {
            let pci = setup(id);
            model(|m| m.config[index] ^= mask);
            assert!(comet::probe(&pci).is_none());
            model(|m| assert!(m.mappings.is_empty()));
        }
    }
}
