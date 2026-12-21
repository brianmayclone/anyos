//! Simulated IQK register sequencing and failure containment.
extern crate alloc;
#[path = "../../kernel/src/crypto/sha256.rs"]
pub mod sha256;
mod crypto {
    pub use crate::sha256;
}
mod arch {
    pub mod x86 {
        pub mod pit {
            use std::sync::atomic::{AtomicU64, Ordering};
            static TIME: AtomicU64 = AtomicU64::new(0);
            pub fn elapsed_100ns() -> u64 {
                TIME.fetch_add(100_000, Ordering::Relaxed)
            }
        }
    }
}
mod pci {
    use std::collections::BTreeMap;
    pub struct Transport {
        pub mmio: BTreeMap<u32, u32>,
        pub rf: [[u32; 256]; 2],
        pub command: usize,
        pub fail_at: Option<usize>,
        pub timeout_at: Option<usize>,
        pub last_failed: bool,
        pub pending: bool,
    }
    pub struct RxPacket {
        pub packet_type: u8,
        pub bytes: Vec<u8>,
    }
    impl Transport {
        pub fn chip_cut(&self) -> Option<u8> {
            Some(1)
        }
        pub fn new() -> Self {
            let mut rf = [[0; 256]; 2];
            for path in 0..2 {
                rf[path][0x58] = (8 << 15) | (8 << 10);
                rf[path][0xa] = (8 << 14) | (8 << 4);
                rf[path][5] = 7;
                rf[path][0] = 0x30000;
            }
            Self {
                mmio: BTreeMap::new(),
                rf,
                command: 0,
                fail_at: None,
                timeout_at: None,
                last_failed: false,
                pending: false,
            }
        }
        pub fn read8(&self, a: u32) -> u8 {
            self.read32(a) as u8
        }
        pub fn read16(&self, a: u32) -> u16 {
            self.read32(a) as u16
        }
        pub fn read32(&self, a: u32) -> u32 {
            match a {
                0x270 => self.mmio.get(&a).copied().unwrap_or(0) & !(1 << 31),
                0x1174c => {
                    let cmd = *self.mmio.get(&0x10378).unwrap_or(&0);
                    (1 << 26) | self.rf[((cmd >> 8) & 1) as usize][(cmd & 255) as usize]
                }
                0x1bff8 => {
                    if self.pending && self.timeout_at != Some(self.command) {
                        0x55
                    } else {
                        0
                    }
                }
                0x18008 if self.last_failed => 1 << 26,
                _ => *self.mmio.get(&a).unwrap_or(&0),
            }
        }
        pub fn write8(&mut self, a: u32, v: u8) {
            self.write32(a, v as u32)
        }
        pub fn write16(&mut self, a: u32, v: u16) {
            self.write32(a, v as u32)
        }
        pub fn write32(&mut self, a: u32, v: u32) {
            self.mmio.insert(a, v);
            if a == 0x10370 {
                let path = ((v >> 28) & 1) as usize;
                let reg = ((v >> 20) & 255) as usize;
                let mask = if v >> 31 == 1 {
                    self.mmio[&0x10374] & 0xfffff
                } else {
                    0xfffff
                };
                self.rf[path][reg] = (self.rf[path][reg] & !mask) | (v & mask);
            }
            if a == 0x18000 {
                self.command += 1;
                self.pending = true;
                self.last_failed = self.fail_at == Some(self.command);
            }
            if a == 0x18010 && v & 0xff == 0 {
                self.pending = false;
            }
        }
        pub fn update32(&mut self, a: u32, c: u32, s: u32) {
            self.write32(a, (self.read32(a) & !c) | s)
        }
        pub fn tx_firmware(&mut self, _: &[u8], _: bool) -> bool {
            false
        }
        pub fn rx_frame(&mut self) -> Option<RxPacket> {
            None
        }
    }
}
#[path = "../../kernel/src/drivers/network/rtw89/efuse.rs"]
mod efuse;
#[path = "../../kernel/src/drivers/network/rtw89/firmware.rs"]
mod firmware;
#[path = "../../kernel/src/drivers/network/rtw89/rf.rs"]
mod rf;
#[test]
fn bounded_success_and_restore() {
    let mut t = pci::Transport::new();
    t.mmio.insert(0x12344, 0x1234);
    t.mmio.insert(0x15800, 0xabcdef);
    t.mmio.insert(0x1e014, 0x152);
    t.mmio.insert(0x1f014, 0x252);
    assert_eq!(rf::calibrate_iqk(&mut t, 6), Some(()));
    assert_eq!(t.command, 26);
    assert_eq!(t.rf[0][5], 7);
    assert_eq!(t.rf[1][5], 7);
    assert_eq!(t.read32(0x12344), 0x1234);
    assert_eq!(t.read32(0x15800), 0xabcdef);
    assert_eq!(t.read32(0x1e014), 0x152);
    assert_eq!(t.read32(0x1f014), 0x252);
}
#[test]
fn failed_or_timed_out_command_never_accepts() {
    for failure in [false, true] {
        let mut t = pci::Transport::new();
        if failure {
            t.fail_at = Some(3)
        } else {
            t.timeout_at = Some(3)
        };
        assert!(rf::calibrate_iqk(&mut t, 1).is_none());
        assert_eq!(t.command, 4);
        assert_eq!(t.read32(0x18124) & 0xf0f, 0);
        assert_eq!(t.rf[0][5], 7);
        assert_eq!(t.read32(0x18088), 0x80000000);
    }
}
#[test]
fn refuses_live_scheduler() {
    let mut t = pci::Transport::new();
    t.mmio.insert(0xc348, 1);
    assert!(rf::calibrate_iqk(&mut t, 1).is_none());
    assert_eq!(t.command, 0);
}

#[test]
fn passive_dwell_tunes_both_chains_and_refuses_live_scheduler() {
    let mut t = pci::Transport::new();
    t.write16(0xce00, 1 << 11);
    t.rf[0][0xc5] = 0x8000;
    for chain in &mut t.rf {
        chain[0x93] = 32;
    }
    for channel in 1..=13 {
        assert!(rf::set_passive_channel(&mut t, channel).is_some());
        for path in 0..2 {
            assert_eq!(t.rf[path][0x18] as u8, channel);
            assert_eq!(t.read32(0x1e060 + path as u32 * 0x1000) as u8, channel);
        }
        assert_eq!(t.read16(0xc348), 0);
        assert_eq!(t.read32(0x10734) >> 16 & 255, u32::from(channel));
    }
    assert!(rf::set_passive_channel(&mut t, 14).is_none());
    t.write16(0xc348, 1);
    assert!(rf::set_passive_channel(&mut t, 12).is_none());
    assert_eq!(t.rf[0][0x18] as u8, 13);
}
