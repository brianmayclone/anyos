//! Boot protocol, address validation and unpublished DMA ownership.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../kernel/src/boot_info.rs"]
mod boot_info;
#[cfg(target_arch = "x86_64")]
#[path = "../../kernel/src/drivers/gpu/video/dma.rs"]
mod dma;
#[path = "../../kernel/src/drivers/gpu/video/boot_layout.rs"]
mod layout;
use boot_info::*;
use layout::*;

fn boot() -> BootInfo {
    // All BootInfo fields are integers or arrays of integers.
    let mut b: BootInfo = unsafe { core::mem::zeroed() };
    b.magic = BOOT_INFO_MAGIC;
    b.boot_mode = 1;
    b.framebuffer_addr64 = 0x10_0080_0000;
    b.framebuffer_height = 1024;
    b.framebuffer_pitch = 4096;
    b.kernel_phys_end = 0x800000;
    b
}

fn region(base_addr: u64, length: u64, acpi_extended: u32) -> E820Entry {
    E820Entry {
        base_addr,
        length,
        entry_type: E820_TYPE_RESERVED,
        acpi_extended,
    }
}

#[test]
fn one_boot_choice_only() {
    assert_eq!(mode(b"verbose"), Mode::Normal);
    assert_eq!(mode(b"foo=gpu=amd"), Mode::Normal);
    assert_eq!(mode(b" verbose gpu=amd\0gpu=nvidia"), Mode::Amd);
    assert_eq!(mode(b"gpu=nvidia verbose"), Mode::Nvidia);
    assert_eq!(mode(b"verbose\tgpu=stage"), Mode::Stage);
    for line in [
        "gpu=",
        "gpu=amd gpu=amd",
        "gpu=amd gpu=stage",
        "gpu=nvidiax",
        "gpu=off",
    ] {
        assert_eq!(mode(line.as_bytes()), Mode::Off);
    }
}

#[test]
fn handoff_keeps_layout_and_distinguishes_legacy_gop() {
    assert_eq!(core::mem::size_of::<BootInfo>(), 248);
    assert_eq!(core::mem::offset_of!(BootInfo, framebuffer_addr64), 240);
    let mut b = boot();
    assert_eq!(b.gop_owner(), None);
    b.gop_pci = [0xb7, 0, 0];
    assert_eq!(b.gop_owner(), Some((0, 0, 0)));
    b.gop_pci = [0xb7, 12, 0xff];
    assert_eq!(b.gop_owner(), Some((12, 31, 7)));
    b.boot_mode = 0;
    assert_eq!(b.gop_owner(), None);
    b.boot_mode = 1;
    b.magic = 0;
    assert_eq!(b.gop_owner(), None);
}

#[test]
fn bar_width_flags_and_apertures() {
    let mut bars = [0xc, 0x10, 0x1001, 0, 0, 0xe0000000];
    assert_eq!(memory_bar(&bars, 0), Some(0x10_0000_0000));
    assert_eq!(memory_bar(&bars, 1), None);
    assert_eq!(memory_bar(&bars, 2), None);
    assert_eq!(memory_bar(&bars, 6), None);
    assert_eq!(
        register_page(0x1002, 0x13c0, &bars, 5, 0x7f000),
        Some(0xe007f000)
    );
    assert_eq!(register_page(0x1002, 0x13c0, &bars, 5, 0x80000), None);
    bars[5] |= 4;
    assert_eq!(memory_bar(&bars, 5), None);
    assert_eq!(register_page(0x10de, 0x2b85, &bars, 0, 0), None);
    bars[0] = 4;
    assert_eq!(
        register_page(0x10de, 0x2b85, &bars, 0, 0xfff000),
        Some(0x10_00ff_f000)
    );
    assert_eq!(register_page(0x10de, 0x2b85, &bars, 0, 0x1000000), None);
    assert_eq!(register_page(0x10de, 0x2b85, &bars, 0, 1), None);
    assert_eq!(register_page(0x10de, 0x2b86, &bars, 0, 0), None);
    bars[0] = 0x1004;
    assert_eq!(register_page(0x10de, 0x2b85, &bars, 0, 0), None);
}

#[test]
fn config_snapshot_requires_memory_decode_d0_and_an_intact_capability_list() {
    let bars = [4, 16, 0, 0, 0, 0];
    let mut regs = [0u32; 64];
    regs[0] = 0x2b8510de;
    regs[1] = 0x100002;
    regs[4] = 4;
    regs[5] = 16;
    regs[0x34 / 4] = 0x40;
    regs[0x40 / 4] = 0x5005;
    regs[0x50 / 4] = 1;
    let live = |r: &[u32; 64]| live_bar(0x10de, 0x2b85, &bars, 0, |i| r[i as usize / 4]);
    assert!(live(&regs));
    for (offset, mutated) in [
        (0, u32::MAX),
        (4, 0x100000),
        (0x10, 0x1004),
        (0x14, 17),
        (0x34, 0x20),
        (0x40, 0x4005),
        (0x50, 0x4005),
        (0x54, 3),
        (0x50, u32::MAX),
    ] {
        let mut bad = regs;
        bad[offset / 4] = mutated;
        assert!(!live(&bad), "config offset {offset:x}");
    }
}

#[test]
fn uma_needs_explicit_continuous_reservation() {
    let base = 0x80000000;
    let regions = [
        region(base + 4096, 4096, UEFI_RESERVED),
        region(base, 4096, UEFI_RESERVED),
    ];
    let mut b = boot();
    let m = Map::from_boot(&b, &regions, 48).unwrap();
    assert!(m.uma(base, 8192));
    assert!(!m.uma(base, 12288));
    assert!(!m.uma(base + 1, 4096));
    assert!(!m.uma(base, 0));
    for tag in [0, UEFI_MMIO, 1] {
        let conflicting = [regions[0], regions[1], region(base + 4096, 4096, tag)];
        assert!(!Map::from_boot(&b, &conflicting, 48)
            .unwrap()
            .uma(base, 8192));
    }
    let hole = [
        region(base, 4096, UEFI_RESERVED),
        region(base + 8192, 4096, UEFI_RESERVED),
    ];
    assert!(!Map::from_boot(&b, &hole, 48).unwrap().uma(base, 12288));
    b.boot_mode = 0;
    b.framebuffer_addr = 0xd0000000;
    assert!(!Map::from_boot(&b, &regions, 48).unwrap().uma(base, 8192));
}

#[test]
fn mmio_excludes_ram_runtime_loader_and_scanout() {
    let mut regions = [
        region(0x2000000, 4096, 0),
        region(0x3000000, 4096, UEFI_MMIO),
        region(0x4000000, 4096, 0),
    ];
    regions[0].entry_type = E820_TYPE_USABLE;
    let m = Map::from_boot(&boot(), &regions, 48).unwrap();
    assert!(m.mmio(0x3000000, 4096));
    assert!(m.mmio(0x5000000, 4096));
    for addr in [
        0x100000,
        0x700000,
        0x2000000,
        0x4000000,
        0x10_0080_0000,
        1 << 48,
        u64::MAX,
    ] {
        assert!(!m.mmio(addr, 4096));
    }
    assert!(Map::from_boot(&boot(), &[], 48).is_none());
    assert!(Map::from_boot(&boot(), &[region(u64::MAX, 1, 0)], 48).is_none());
    assert!(Map::from_boot(&boot(), &[regions[0]; 1024], 48).is_none());
}

#[test]
fn high_framebuffer_alias_and_arithmetic_bounds() {
    let mut b = boot();
    let regions = [region(0x10_0000_0000, 0x1000000, UEFI_RESERVED)];
    let m = Map::from_boot(&b, &regions, 48).unwrap();
    assert!(m.outside_scanout(0x10_0000_0000, 0x1000000, 0, 0x800000));
    assert!(!m.outside_scanout(0x10_0000_0000, 0x1000000, 0x7ff000, 8192));
    assert!(!m.uma(0x10_0080_0000, 4096));
    assert!(!m.outside_scanout(u64::MAX, 4096, 0, 4096));
    assert!(!m.outside_scanout(0, u64::MAX, u64::MAX, 1));
    b.framebuffer_addr64 = 0;
    let m = Map::from_boot(&b, &regions, 48).unwrap();
    assert!(!m.outside_scanout(0, 4096, 0, 4096));
    assert!(!m.uma(0x10_0000_0000, 4096));
}

#[cfg(target_arch = "x86_64")]
mod memory {
    use std::{cell::RefCell, collections::BTreeMap};
    pub const FRAME_SIZE: usize = 4096;
    pub mod address {
        #[derive(Copy, Clone)]
        pub struct PhysAddr(pub u64);
        impl PhysAddr {
            pub fn new(a: u64) -> Self {
                Self(a)
            }
            pub fn as_u64(self) -> u64 {
                self.0
            }
        }
    }
    use address::PhysAddr;
    thread_local! {
        static BLOCKS:RefCell<BTreeMap<u64,Box<[u8]>>>=RefCell::new(BTreeMap::new());
    }
    pub mod physical {
        use super::*;
        pub enum FrameAllocPolicy {
            Any,
        }
        pub fn alloc_contiguous_with(n: usize, _: FrameAllocPolicy) -> Option<PhysAddr> {
            if n > 4 {
                return None;
            }
            let base = match n {
                3 => 1 << 32,
                4 => 1 << 40,
                _ => 0x200000,
            };
            BLOCKS.with_borrow_mut(|b| {
                assert!(b
                    .insert(base, vec![0xdb; n * FRAME_SIZE].into_boxed_slice())
                    .is_none())
            });
            Some(PhysAddr(base))
        }
        pub fn free_frame(p: PhysAddr) {
            BLOCKS.with_borrow_mut(|b| {
                let mut block = b.remove(&p.0).unwrap().into_vec();
                if block.len() > FRAME_SIZE {
                    b.insert(
                        p.0 + FRAME_SIZE as u64,
                        block.split_off(FRAME_SIZE).into_boxed_slice(),
                    );
                }
            });
        }
    }
    pub mod physmap {
        use super::*;
        pub fn limit() -> u64 {
            1 << 40
        }
        pub fn phys_to_virt(p: PhysAddr) -> Option<*mut u8> {
            BLOCKS.with_borrow_mut(|b| Some(b.get_mut(&p.0)?.as_mut_ptr()))
        }
    }
    pub fn empty() -> bool {
        BLOCKS.with_borrow(|b| b.is_empty())
    }
}

#[test]
#[cfg(target_arch = "x86_64")]
fn staging_releases_partial_runs_and_zeros_tail_bytes() {
    use dma::{outstanding_pages, Pages};
    for (count, bits) in [
        (0, 48),
        (1, 30),
        (usize::MAX, 48),
        (3, 32),
        (4, 48),
        (5, 48),
    ] {
        assert!(Pages::new(count, bits).is_none());
        assert_eq!(outstanding_pages(), 0);
        assert!(memory::empty());
    }
    {
        let mut pages = Pages::new(2, 48).unwrap();
        assert_eq!(outstanding_pages(), 2);
        pages.bytes_mut()[..5].copy_from_slice(b"image");
        assert_eq!(pages.bytes().len(), 8192);
        assert!(pages.bytes()[5..].iter().all(|v| *v == 0));
    }
    assert!(memory::empty());
    assert_eq!(outstanding_pages(), 0);
}

#[path = "../../drivers/gpu/amd/vcn.rs"]
mod vcn;
#[path = "../../kernel/src/drivers/gpu/video/vfct.rs"]
mod vfct;

fn finish_table(t: &mut [u8]) {
    let n = t.len() as u32;
    t[4..8].copy_from_slice(&n.to_le_bytes());
    t[9] = 0;
    t[9] = t.iter().fold(0u8, |a, b| a.wrapping_sub(*b));
}

#[test]
fn vfct_accepts_only_a_unique_exact_device_match() {
    let mut t = vec![0; 76];
    t[..4].copy_from_slice(b"VFCT");
    t[52] = 76;
    for bus in [4u32, 12] {
        for word in [bus, 0, 0, 0x13c01002, 0x11223344, 1, 512] {
            t.extend_from_slice(&word.to_le_bytes());
        }
        t.extend_from_slice(&[0x5a; 512]);
    }
    t.extend_from_slice(&[0; 28]);
    finish_table(&mut t);
    let select = |s: &[u8]| vfct::vbios(s, [12, 0, 0], 0x13c01002, 0x11223344);
    assert_eq!(select(&t), Ok(Some(644..1156)));
    assert_eq!(
        vfct::vbios(&t, [12, 0, 1], 0x13c01002, 0x11223344),
        Ok(None)
    );
    assert!(vfct::vbios(&t, [12, 0, 0], 0x13c01002, 0x11223355).is_err());
    assert!(vfct::vbios(&t, [12, 0, 0], 0x13c01003, 0x11223344).is_err());
    for (i, val) in [
        (52, 0),
        (56, 60),
        (76, 12),
        (80, 32),
        (84, 8),
        (100, 0xffffffff),
        (640, 1024),
    ] {
        let mut bad = t.clone();
        bad[i..i + 4].copy_from_slice(&u32::to_le_bytes(val));
        finish_table(&mut bad);
        assert!(select(&bad).is_err(), "offset {i}");
    }
    t[970] ^= 1;
    assert!(select(&t).is_err());
    for n in 0..t.len() {
        assert!(select(&t[..n]).is_err());
    }
}

#[test]
#[ignore = "read a local Granite Ridge ACPI VFCT from stdin without accessing any registers"]
fn granite_ridge_vfct() {
    use std::io::Read;
    use vcn::bootstrap::{candidate_with_vfct, Framebuffer};
    let mut t = Vec::new();
    std::io::stdin()
        .take(256 * 1024 + 1)
        .read_to_end(&mut t)
        .unwrap();
    let range = vfct::vbios(&t, [12, 0, 0], 0x13c01002, 0).unwrap().unwrap();
    let rom = &t[range];
    // Synthetic controller bases test only the relative allocation.
    let fb = Framebuffer {
        mc: 1 << 32,
        pa: 2 << 32,
        size: 2048 << 20,
    };
    let area = candidate_with_vfct(fb, &[], Some(rom)).unwrap();
    println!(
        "VFCT={} ROM={} candidate offset={} MiB (offline)",
        t.len(),
        rom.len(),
        area.offset >> 20
    );
    assert_eq!(area.offset, 2016 << 20);
}

#[test]
fn radeon_inventory_has_only_three_fixed_mmio_pages() {
    let mut bars = [0u32; 6];
    bars[5] = 0xe000_0000;
    for offset in (0..0x90000).step_by(4096) {
        let addr = radeon_inventory_page(&bars, offset);
        assert_eq!(addr.is_some(), matches!(offset, 0 | 0x3000 | 0x58000));
    }
    assert!(radeon_inventory_page(&bars, 3).is_none());
    for bar in [0, 0xe0000001, 0xe0000004, 0xe0000008, 0xe0001000] {
        bars[5] = bar;
        assert!(radeon_inventory_page(&bars, 0).is_none());
    }
    bars[5] = 0xe0000000;
    bars[4] = 4;
    assert!(radeon_inventory_page(&bars, 0).is_none());
}

#[path = "../../drivers/gpu/nvidia/identity.rs"]
mod geforce;

#[test]
fn geforce_pci_boot_and_register_geometry_must_agree() {
    let count = (0..=u16::MAX).filter_map(geforce::family).count();
    assert_eq!(count, 226);
    for (device, chip, reg, raw, mib) in [
        (0x1b06, 0x132, 0x100ce0, 11 << 4 | 10, Some(11264)),
        (0x1c20, 0x136, 0x100ce0, 6 << 4 | 10, Some(6144)),
        (0x1d34, 0x138, 0x100ce0, 2 << 4 | 10, Some(2048)),
        (0x1f92, 0x167, 0x100ce0, 4 << 4 | 10, Some(4096)),
        (0x1e04, 0x162, 0x100ce0, 1 << 30 | 8 << 4 | 10, Some(7680)),
        (0x249c, 0x174, 0x1183a4, 8192, Some(8192)),
        (0x2717, 0x193, 0x1183a4, 16384, Some(16384)),
        (0x27b0, 0x194, 0x1183a4, 20480, Some(20480)),
        (0x2b85, 0x1b2, 0x1183a4, 32768, Some(32768)),
        (0x2c18, 0x1b3, 0x1183a4, 24576, Some(24576)),
        (0x2d98, 0x1b7, 0x1183a4, 8192, Some(8192)),
        (0x2f06, 0x1b5, 0x1183a4, 8192, Some(8192)),
    ] {
        let boot = chip << 20 | 0xa1;
        let mut size_reads = 0;
        let (part, bytes) = geforce::inspect(device, |addr| {
            assert!(geforce::family(device).unwrap().allows_page(addr & !4095));
            if addr == 0 {
                return Some(boot);
            }
            assert_eq!(addr, reg);
            size_reads += 1;
            Some(raw)
        })
        .unwrap();
        assert_eq!(size_reads, 2);
        assert_eq!(bytes, mib.map(|m: u64| m << 20));
        assert!(!part.allows_page(0x1000));
        assert!(geforce::inspect(device, |addr| {
            assert_eq!(addr, 0);
            Some(boot ^ (1 << 20))
        })
        .is_none());
    }
    assert!(geforce::inspect(0x2b86, |_| panic!()).is_none());
    assert!(geforce::inspect(0x1404, |_| panic!()).is_none());
    let bars = [0xe0000000, 0, 0, 0, 0, 0];
    assert_eq!(nvidia_inventory_page(&bars, 0x118000), Some(0xe0118000));
    for offset in [1, 0x1000, 0x100ce0, 0xfff000, usize::MAX] {
        assert_eq!(nvidia_inventory_page(&bars, offset), None);
    }
    for invalid in [0, 0xe0000001, 0xe0000008, 0xe0001000] {
        assert_eq!(nvidia_inventory_page(&[invalid; 6], 0), None);
    }
}

#[test]
fn geforce_ignores_stale_boot_and_unreliable_memory_samples() {
    let boot = 0x1b2000a1;
    for samples in [[boot, 0], [boot, boot ^ 1], [0, 0], [u32::MAX; 2]] {
        let mut sample = samples.into_iter();
        assert!(geforce::inspect(0x2b85, |_| sample.next()).is_none());
    }
    let mut stale = [boot, boot, 32768, 32768, boot + 1, boot + 1].into_iter();
    assert!(geforce::inspect(0x2b85, |_| stale.next()).is_none());
    for memory in [[0, 0], [1, 1], [65537; 2], [u32::MAX; 2], [8192, 16384]] {
        let mut sample = memory.into_iter();
        assert_eq!(
            geforce::inspect(0x2b85, |reg| if reg == 0 {
                Some(boot)
            } else {
                sample.next()
            })
            .unwrap()
            .1,
            None
        );
    }
    assert_eq!(
        geforce::inspect(0x2b85, |reg| (reg == 0).then_some(boot))
            .unwrap()
            .1,
        None
    );
    let bad_pfb = geforce::inspect(0x1b06, |reg| {
        Some(if reg == 0 { 0x132000a1 } else { 0xbadf008a })
    });
    assert_eq!(bad_pfb.unwrap().1, None);
}

#[test]
fn maxwell_counts_only_active_memory_controllers() {
    for (device, chip, total) in [
        (0x139a, 0x117, 1536u64),
        (0x13c0, 0x124, 2560),
        (0x17c8, 0x120, 2560),
    ] {
        let mut used = Vec::new();
        let card = geforce::family(device).unwrap();
        let (_, size) = geforce::inspect(device, |addr| {
            assert!(card.allows_page(addr & !4095));
            assert!(nvidia_inventory_page(&[0xe0000000; 6], addr & !4095).is_some());
            Some(match addr {
                0 => chip << 20 | 0xa1,
                0x22438 => {
                    if chip == 0x117 {
                        2
                    } else {
                        4
                    }
                }
                0x2243c if chip == 0x117 => 4,
                0x22458 if chip != 0x117 => 2,
                0x21d38 if chip != 0x117 => 1 << 2,
                0x21c14 => 1 << 1,
                x => {
                    used.push(x);
                    512
                }
            })
        })
        .unwrap();
        used.dedup();
        assert_eq!(size, Some(total << 20));
        let mut expected = vec![0x11020c, 0x11220c, 0x11320c];
        if chip != 0x117 {
            expected.extend([0x11620c, 0x11720c]);
        }
        assert_eq!(used, expected);
    }
    for (bad, raw) in [
        (0x22438, 0),
        (0x22438, 7),
        (0x22458, 3),
        (0x11020c, 0xbadf0000),
        (0x11020c, 0),
        (0x21c14, 0xff),
        (0x21d38, 0xff),
        (0x11120c, 65536),
    ] {
        let (_, size) = geforce::inspect(0x1401, |reg| {
            Some(if reg == bad {
                raw
            } else {
                match reg {
                    0 => 0x126000a1,
                    0x22438 | 0x22458 => 2,
                    0x21c14 | 0x21d38 => 0,
                    _ => 512,
                }
            })
        })
        .unwrap();
        assert!(size.is_none());
    }
    // Quadro M2200 with 4 GiB
    let (_, size) = geforce::inspect(0x1436, |reg| Some(match reg {
        0 => 0x126000a1,
        0x22438 => 1,
        0x22458 => 2,
        0x21c14 | 0x21d38 => 0,
        _ => 2048,
    }))
    .unwrap();
    assert_eq!(size, Some(4 << 30));
    assert!(geforce::inspect(0x139b, |reg| Some(match reg {
        0 => 0x117000a1,
        0x22438 => 2,
        0x2243c => 3,
        _ => panic!(),
    }))
    .unwrap()
    .1
    .is_none());
}

#[test]
fn secondary_p520_is_only_sampled_in_normal_intel_boot() {
    let owner = Some((0, 2, 0));
    let id = (0x10de, 0x1d34);
    assert!(hybrid_inventory(Mode::Normal, owner, id, 1));
    for mode in [Mode::Stage, Mode::Off, Mode::Amd, Mode::Nvidia] {
        assert!(!hybrid_inventory(mode, owner, id, 1));
    }
    assert!(!hybrid_inventory(Mode::Normal, None, id, 1));
    assert!(!hybrid_inventory(Mode::Normal, owner, id, 0));
    assert!(!hybrid_inventory(Mode::Normal, owner, (0x10de, 0x1d33), 1));
}

#[test]
fn p520_requires_confirmed_d0_for_register_reads() {
    let bars = [0xe0000000, 0, 0, 0, 0, 0];
    let probe = |cmd, head, cap, state| live_bar(0x10de, 0x1d34, &bars, 0, |at| match at {
        0 => 0x1d3410de, 4 => cmd, 0x10 => bars[0], 0x34 => head,
        0x40 => cap, 0x44 => state, _ => u32::MAX,
    });
    assert!(probe(0x100002, 0x40, 1, 0));
    assert!(!probe(2, 0x40, 1, 0));
    assert!(!probe(0x100002, 0, 1, 0));
    assert!(!probe(0x100002, 0x40, 5, 0));
    for state in [1, 2, 3, u32::MAX] {
        assert!(!probe(0x100002, 0x40, 1, state));
    }
}
