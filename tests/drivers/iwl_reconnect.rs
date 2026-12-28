//! Offline fake register mappings for WLAN restart. No real device I/O.
extern crate alloc;
#[path = "../../kernel/src/arch/x86/vtd/layout.rs"]
#[allow(dead_code)]
pub mod vtd_layout;
mod arch {
    pub mod x86 {
        pub mod vtd {
            pub use crate::vtd_layout::*;
            struct Page(u64);
            impl Window for Page {
                fn read(&self, offset: usize) -> u32 {
                    unsafe { ((self.0 as usize + offset) as *const u32).read_volatile() }
                }
                fn write(&self, _: usize, _: u32) {
                    panic!("only the start of the computer writes here")
                }
                fn wait(&self, ready: impl Fn() -> bool) -> bool {
                    ready()
                }
            }
            pub fn status(mapping: &super::pad_host::DeviceMapping) -> u32 {
                crate::vtd_layout::status(&Page(mapping.base()))
            }
        }
        pub mod acpi {
            pub struct Unit {
                pub registers: u64,
            }
            pub struct Scope {
                pub unit: Unit,
            }
            #[derive(Default)]
            pub struct AcpiInfo {
                pub dma_tables_complete: bool,
                pub dmar_registers: Option<Result<Vec<u64>, &'static str>>,
                pub ivrs: Option<Result<Scope, &'static str>>,
            }
        }
        pub mod pad_host {
            use std::sync::atomic::{AtomicU64, Ordering};
            pub static STATUS: AtomicU64 = AtomicU64::new(0);
            pub struct DeviceMapping(Box<[u64; 512]>);
            impl DeviceMapping {
                pub fn new(base: u64, n: usize) -> Option<Self> {
                    assert_eq!(n, 4096);
                    let mut page = Box::new([0; 512]);
                    let status = STATUS.load(Ordering::SeqCst);
                    match base {
                        0x1000 => page[3] = status << 32,
                        0x2000 => page[3] = status,
                        _ => return None,
                    }
                    Some(Self(page))
                }
                pub fn base(&self) -> u64 {
                    self.0.as_ptr() as u64
                }
            }
        }
    }
}
#[path = "../../drivers/network/dma_domain.rs"]
mod dma_domain;
use arch::x86::{acpi::*, pad_host::STATUS};
use dma_domain::{identity_dma_available, Remappers};
use std::sync::atomic::Ordering;
#[test]
fn reconnect_rechecks_live_remapping_after_acpi_dropped() {
    let mut info = AcpiInfo::default();
    assert!(!identity_dma_available(None));
    assert!(!identity_dma_available(Some(&info)));
    info.dma_tables_complete = true;
    info.dmar_registers = Some(Err("malformed"));
    assert!(!identity_dma_available(Some(&info)));
    info.dmar_registers = Some(Ok(vec![0x1000, 0x3000]));
    assert!(!identity_dma_available(Some(&info)));
    info.dmar_registers = Some(Ok(vec![0x1000]));
    info.ivrs = Some(Ok(Scope {
        unit: Unit { registers: 0x2000 },
    }));
    let watch = Remappers::new(Some(&info)).unwrap().into_owned();
    drop(info);
    assert!(watch.idle());
    for state in [1 << 31, 1 << 25, 1, u64::MAX] {
        STATUS.store(state, Ordering::SeqCst);
        assert!(!watch.idle());
    }
    // The queue for commands alone changes nothing for devices.
    for state in [1 << 26, 0] {
        STATUS.store(state, Ordering::SeqCst);
        assert!(watch.idle());
    }
}
