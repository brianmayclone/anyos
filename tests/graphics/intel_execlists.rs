// SPDX-License-Identifier: MIT
//! Host-only transaction tests. This is a scripted CSB responder, not a GPU.
use super::*;
use crate::{CARD, SCREEN};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

fn probe(dev: &PciDevice, fb: &FramebufferInfo, io: Mock) -> Result<Box<dyn Blitter>, &'static str> {
    super::probe(dev, fb, io, false)
}

const DEV: PciDevice = PciDevice {
    bus: 0,
    device: 2,
    function: 0,
    vendor_id: 0x8086,
    device_id: 0x5916,
    bars: [0, 0, 0x8000000c, 1, 0, 0],
    ..CARD
};
const FB: FramebufferInfo = FramebufferInfo {
    gop_owner: Some((0, 2, 0)),
    addr: 0x1_8020_0000,
    ..SCREEN
};

struct State {
    regs: BTreeMap<u32, u32>,
    mem: Vec<u32>,
    gtt: Vec<u64>,
    fifo: Vec<u32>,
    submissions: u32,
    lost_ack: bool,
    wrong_context: bool,
    timeout: bool,
    bad_readback: bool,
    retained: bool,
    micros: u64,
    writes: usize,
    expected_ring: u32,
    flushed: [u32; PAGES],
}

#[derive(Clone)]
struct Mock(Arc<Mutex<State>>);
impl Mock {
    fn new(bdw: bool) -> Self {
        let mut gtt = vec![0; PTE_COUNT];
        for i in 512..512 + (FB.height * FB.pitch).div_ceil(PAGE) as usize {
            gtt[i] = 0x2_0000_0001 + i as u64 * 4096;
        }
        let regs = BTreeMap::from([
            (MI, 0x200),
            (PRIVATE_PAT, 7),
            (MASK, 0x1234),
            (0x70180, if bdw { 0x98000000 } else { 0x84000000 }),
            (0x70188, if bdw { FB.pitch } else { FB.pitch / 64 }),
            (0x70190, (FB.height - 1) << 16 | (FB.width - 1)),
            (0x7019c, 0x200000),
            (0x701ac, 0x200000),
        ]);
        Self(Arc::new(Mutex::new(State {
            regs,
            expected_ring: 0x101000,
            mem: vec![0; PAGES * 1024],
            gtt,
            fifo: Vec::new(),
            submissions: 0,
            lost_ack: false,
            wrong_context: false,
            timeout: false,
            bad_readback: false,
            retained: false,
            micros: 0,
            writes: 0,
            flushed: [0; PAGES],
        })))
    }
}
impl Hardware for Mock {
    fn read(&self, reg: u32) -> u32 {
        let m = self.0.lock().unwrap();
        if reg == CSB {
            assert!(matches!(m.regs[&MODE], RUN | DISABLE_LEGACY));
        }
        *m.regs.get(&reg).unwrap_or(&0)
    }
    fn write(&mut self, reg: u32, v: u32) {
        let mut m = self.0.lock().unwrap();
        m.writes += 1;
        if let Some(&(_, ack)) = WAKE.iter().chain(ICL_WAKE.iter()).find(|&&(r, _)| r == reg) {
            if !m.lost_ack {
                m.regs.insert(ack, v & 1);
            }
            return;
        }
        match reg {
            MODE | CSB => {
                let old = *m.regs.get(&reg).unwrap_or(&0);
                let mask = v >> 16;
                m.regs.insert(reg, (old & !mask) | (v & mask));
            }
            BLT_MOCS => {
                assert_ne!(*m.regs.get(&MODE).unwrap_or(&0), 0);
                m.regs.insert(reg, v);
            }
            PRIVATE_PAT => {
                // Only the spare entry, while the engine is ours
                assert_ne!(*m.regs.get(&MODE).unwrap_or(&0), 0);
                assert_eq!((m.regs[&reg] ^ v) & 0xff_ffff, 0);
                m.regs.insert(reg, v);
            }
            MASK | HWS | INVALIDATE => {
                m.regs.insert(reg, v);
            }
            r if (ELSQ..ELSQ + 16).contains(&r) => {
                assert_eq!(m.regs[&MODE], DISABLE_LEGACY);
                m.regs.insert(r, v);
            }
            ELSP | LOAD => {
                let ice = reg == LOAD;
                let (tag, v) = if ice {
                    assert_eq!(v, 1);
                    assert_eq!(m.regs[&MODE], DISABLE_LEGACY);
                    assert_eq!(m.regs[&(ELSQ + 8)] | m.regs[&(ELSQ + 12)], 0);
                    let tag = m.regs[&(ELSQ + 4)];
                    assert_eq!(tag >> 29, 3);
                    assert_eq!(tag & 31, 0);
                    assert_ne!(tag & 0xffe0, 0);
                    (tag, m.regs[&ELSQ])
                } else {
                    assert_eq!(m.regs[&MODE] & RUN, RUN);
                    m.fifo.push(v);
                    if m.fifo.len() != 4 {
                        return;
                    }
                    assert_eq!(&m.fifo[..2], &[0, 0]);
                    (m.fifo[2], v)
                };
                let ring = m.expected_ring;
                assert_eq!(v & !4095, ring + 0x3000);
                assert_eq!(
                    v & 4095,
                    if m.regs[&0x70180] == 0x98000000 {
                        0x13f
                    } else {
                        0x11f
                    }
                );
                assert_eq!(m.regs[&HWS], ring + 0x1000);
                m.fifo.clear();
                m.submissions += 1;
                if m.timeout {
                    return;
                }
                let entries = if ice { 12 } else { 6 };
                let start = (m.regs[&CSB] & 15) as usize;
                if m.submissions == 1 {
                    assert_eq!(start, entries - 1);
                }
                let first = (start + 1) % entries;
                let last = (start + 2) % entries;
                let size = (m.mem[0] & 255) as usize + 2;
                assert_eq!(m.mem[size], 0x13004002);
                assert_eq!(m.mem[size + 1], ring + 0x2044);
                assert_eq!(m.mem[4 * 1024 + 9], ring);
                assert_eq!(m.mem[4 * 1024 + 11], 1);
                assert_eq!(m.mem[4 * 1024 + 51], 0x40005000);
                assert_eq!(m.mem[4 * 1024 + 7], if size == 7 { 48 } else { 56 });
                let dest = (m.mem[2] & 0xffff) as usize;
                if !m.bad_readback && m.mem[4] == ring + 0x2000 {
                    m.mem[2048 + dest] = if size == 7 {
                        m.mem[6]
                    } else {
                        m.mem[2048 + (m.mem[6] & 0xffff) as usize]
                    };
                }
                m.mem[2048 + 16] = m.mem[size + 3];
                m.mem[1024 + 16 + first * 2] = 1;
                m.mem[1024 + 16 + last * 2] = 0x18;
                m.mem[1024 + 17 + last * 2] = tag + m.wrong_context as u32;
                m.regs.insert(CSB, (start as u32) << 8 | last as u32);
            }
            _ => panic!("unexpected MMIO write to {reg:#x}"),
        }
    }
    fn micros(&self) -> u64 {
        let mut m = self.0.lock().unwrap();
        m.micros += 100;
        m.micros
    }
    fn physical(&self) -> u64 {
        0x40000000
    }
    fn valid(&self) -> bool {
        true
    }
    fn command(&mut self, _: usize, _: u32) {
        panic!("legacy queue")
    }
    fn scratch(&self, i: usize) -> u32 {
        self.load(2, i)
    }
    fn retain_pages(&mut self) {
        self.0.lock().unwrap().retained = true;
    }
}
impl LogicalIo for Mock {
    fn extend_ggtt(&mut self) -> bool {
        self.0.lock().unwrap().gtt.len() == 2 * PTE_COUNT
    }

    fn pte(&self, i: usize) -> u64 {
        self.0.lock().unwrap().gtt[i]
    }
    fn map(&mut self, i: usize, v: u64) {
        self.0.lock().unwrap().gtt[i] = v;
    }
    fn store(&mut self, page: usize, i: usize, v: u32) {
        self.0.lock().unwrap().mem[page * 1024 + i] = v;
    }
    fn load(&self, page: usize, i: usize) -> u32 {
        self.0.lock().unwrap().mem[page * 1024 + i]
    }
    fn flush(&self, page: usize) {
        self.0.lock().unwrap().flushed[page] += 1;
    }
}

#[test]
fn desktop_mobile_and_uhd_use_logical_rings_and_private_translations() {
    for id in [
        0x1616, 0x1916, 0x5916, 0x3e92, 0x9b41, 0x9bc4, 0x8a52, 0x8a56,
    ] {
        let bdw = id == 0x1616;
        let io = Mock::new(bdw);
        let mut blit = probe(
            &PciDevice {
                device_id: id,
                ..DEV
            },
            &FB,
            io.clone(),
        )
        .unwrap();
        assert_eq!(io.load(REGS, 1), if bdw { 0x11000015 } else { 0x1100101b });
        assert_eq!(io.load(REGS, 33), if bdw { 0x11000011 } else { 0x11001011 });
        assert_eq!(io.load(ROOT, 0), 0x40006003);
        assert_eq!(io.load(PT, 257 * 2), 0);
        assert_eq!(io.load(PT, 259 * 2), 0x40002003);
        assert_eq!(io.load(PT + 1, 0), 0x20001b);
        assert_eq!(io.load(PT + 1, 1), 2);
        for _ in 0..16 {
            assert!(blit.copy(10, 10, 20, 20, 5, 5));
        }
        assert!(blit.fill(40, 40, 1, 1, 0xff00ff00));
        drop(blit);
        let m = io.0.lock().unwrap();
        assert_eq!(m.submissions, 20);
        assert_eq!(m.regs[&MASK], 0x1234);
        assert_eq!(m.regs[&HWS], 0);
        assert_eq!(m.regs[&MODE], 0);
        assert!(m.gtt[256..263].iter().all(|&pte| pte == 0));
        assert!(!m.retained);
    }
}

#[test]
fn incomplete_csb_and_wrong_context_quarantine_pages_even_if_fence_matches() {
    for stall in [true, false] {
        let io = Mock::new(false);
        io.0.lock().unwrap().timeout = stall;
        io.0.lock().unwrap().wrong_context = !stall;
        assert_eq!(
            probe(&DEV, &FB, io.clone()).err(),
            Some("scratch fill did not complete")
        );
        let m = io.0.lock().unwrap();
        assert!(m.retained);
        assert_eq!(m.submissions, 1);
        assert_eq!(m.gtt[257], 0x40000001);
    }
}

#[test]
fn rejects_active_engine_foreign_mappings_bad_pixels_and_bad_power_before_acceleration() {
    for fault in 0..8 {
        let io = Mock::new(false);
        {
            let mut m = io.0.lock().unwrap();
            match fault {
                0 => m.lost_ack = true,
                1 => {
                    m.regs.insert(MODE, RUN);
                }
                2 => {
                    m.regs.insert(0x70180, 0x84000400);
                }
                3 => m.gtt[512] = 0,
                4 => m.gtt[513] = m.gtt[512],
                5 => m.gtt[0] = 0x40000001,
                6 => {
                    m.regs.insert(PRIVATE_PAT, u32::MAX);
                }
                _ => m.bad_readback = true,
            }
        }
        let reason = probe(&DEV, &FB, io.clone()).err().unwrap();
        assert_eq!(
            reason,
            [
                "GT forcewake unavailable",
                "engine busy or already configured",
                "firmware picture is tiled or compressed",
                "invalid scanout GGTT entry",
                "duplicate scanout frames",
                "GGTT unreadable or aliases DMA pages",
                "unreadable private PAT",
                "scratch fill readback mismatch",
            ][fault]
        );
        let m = io.0.lock().unwrap();
        assert!(!m.retained);
        assert_eq!(m.submissions, if fault == 7 { 1 } else { 0 });
        assert!(m.gtt[256..263].iter().all(|&pte| pte == 0));
    }
}

#[test]
fn unrelated_devices_and_foreign_panel_do_not_touch_registers() {
    for dev in [
        PciDevice {
            device_id: 0x0166,
            ..DEV
        },
        PciDevice {
            device_id: 0x9a49,
            ..DEV
        },
        PciDevice {
            vendor_id: 0x1002,
            ..DEV
        },
    ] {
        let io = Mock::new(false);
        assert!(probe(&dev, &FB, io.clone()).is_err());
        assert_eq!(io.0.lock().unwrap().writes, 0);
    }
    let io = Mock::new(false);
    assert!(probe(&DEV, &SCREEN, io.clone()).is_err());
    assert_eq!(io.0.lock().unwrap().writes, 0);
}

#[test]
fn ownership_loss_never_restores_someone_elses_mappings() {
    for fault in 0..3 {
        let io = Mock::new(false);
        let mut engine = probe(&DEV, &FB, io.clone()).unwrap();
        {
            let mut m = io.0.lock().unwrap();
            match fault {
                0 => m.gtt[258] = 0x12345001,
                1 => {
                    m.regs.insert(MODE, u32::MAX);
                }
                _ => {
                    m.regs.insert(CSB, 0x500);
                }
            }
        }
        assert!(!engine.fill(1, 1, 1, 1, 1));
        drop(engine);
        let m = io.0.lock().unwrap();
        assert_eq!(m.submissions, 3);
        assert!(m.retained);
        if fault == 0 {
            assert_eq!(m.gtt[258], 0x12345001);
        }
    }
}

#[test]
fn unreadable_mode_and_incompatible_gpus_are_never_programmed() {
    let io = Mock::new(false);
    io.0.lock().unwrap().regs.insert(MODE, u32::MAX);
    assert!(probe(&DEV, &FB, io.clone()).is_err());
    let m = io.0.lock().unwrap();
    assert_eq!(m.regs[&MODE], u32::MAX);
    assert_eq!(m.regs[&MASK], 0x1234);
    assert_eq!(m.submissions, 0);
    assert!(!m.retained);
}

#[test]
fn live_plane_change_releases_power_before_next_submission() {
    let io = Mock::new(false);
    crate::BOOT_FB.set(Some(&FB));
    assert!(crate::firmware::register_2d(
        &DEV,
        "Intel firmware framebuffer",
        "intel",
        "Intel",
        |pci, fb| probe(pci, fb, io.clone()).ok(),
    ));
    crate::ACTIVE.with_borrow_mut(|g| {
        let gpu = g.as_mut().unwrap();
        assert!(gpu.has_accel());
        {
            let mut m = io.0.lock().unwrap();
            m.regs.insert(0x7019c, 0x200000);
            m.regs.insert(0x701ac, 0x400000);
        }
        assert!(!gpu.has_accel());
        assert_eq!(
            super::super::fallback_reason(),
            Some("BCS queue or scanout ownership lost")
        );
        assert!(!gpu.accel_fill_rect(1, 1, 1, 1, 1));
        let m = io.0.lock().unwrap();
        assert_eq!(m.submissions, 3);
        assert!(m.retained);
        for (_, ack) in WAKE {
            assert_eq!(m.regs[&ack], 0);
        }
    });
}

#[test]
fn ice_lake_respects_fuses_and_foreign_queue_contents() {
    let dev = PciDevice {
        device_id: 0x8a5a,
        ..DEV
    };
    for (reg, value) in [
        (MEDIA_FUSES, 1),
        (MEDIA_FUSES, 1 << 16),
        (0x1d003c, 1),
        (0x1c829c, DISABLE_LEGACY),
        (0x70180, 0x84800000),
        (ELSQ + 4, 0x60000020),
        (ELSQ + 8, 0x101000),
        (MODE, DISABLE_LEGACY),
    ] {
        let io = Mock::new(false);
        io.0.lock().unwrap().regs.insert(reg, value);
        assert!(probe(&dev, &FB, io.clone()).is_err());
        let m = io.0.lock().unwrap();
        assert_eq!(m.regs[&reg], value);
        assert_eq!(m.submissions, 0);
        assert!(!m.retained);
        assert!(m.gtt[256..263].iter().all(|&pte| pte == 0));
    }
    let io = Mock::new(false);
    {
        let mut m = io.0.lock().unwrap();
        m.regs.insert(MEDIA_FUSES, 4);
        m.regs.insert(0x1d003c, u32::MAX);
    }
    let mut blit = probe(&dev, &FB, io.clone()).unwrap();
    // Exercise every pointer, including the 11-bit tag wrap.
    for _ in 0..2049 {
        assert!(blit.fill(4, 4, 1, 1, 1));
    }
    drop(blit);
    let m = io.0.lock().unwrap();
    assert_eq!(m.submissions, 2052);
    assert!(!m.regs.contains_key(&0xa548));
    assert!(!m.regs.contains_key(&0xa270));
    assert!(!m.retained);
    assert_eq!(
        m.regs[&CSB] | m.regs[&MODE] | m.regs[&ELSQ] | m.regs[&(ELSQ + 4)],
        0
    );
}

#[test]
fn ice_lake_foreign_slot_after_probe_quarantines_context() {
    let dev = PciDevice {
        device_id: 0x8a52,
        ..DEV
    };
    let io = Mock::new(false);
    let mut blit = probe(&dev, &FB, io.clone()).unwrap();
    io.0.lock().unwrap().regs.insert(ELSQ, 0xabc000);
    assert!(!blit.fill(0, 0, 1, 1, 0));
    drop(blit);
    let m = io.0.lock().unwrap();
    assert_eq!(m.regs[&ELSQ], 0xabc000);
    assert_eq!(m.submissions, 3);
    assert!(m.retained);
}

const COMET: PciDevice = PciDevice {
    device_id: 0x9b41,
    ..DEV
};

#[test]
fn comet_lake_rebuilds_full_non_render_context_before_reuse() {
    let mut io = Mock::new(false);
    let mut engine = probe(&COMET, &FB, io.clone()).unwrap();
    // Simulate old engine-save data in the tail beyond the first five lines.
    for i in 80..=170 {
        io.store(REGS, i, 0xffff_ffff);
    }
    assert!(engine.fill(2, 2, 3, 3, 0xff00ff00));
    assert_eq!(io.load(REGS, 80), 0);
    assert_eq!(io.load(REGS, 81), 0x11001057);
    assert_eq!(io.load(REGS, 82), 0x22028);
    assert_eq!(io.load(REGS, 84), 0x2209c);
    assert_eq!(io.load(REGS, 85), 0x01000000);
    assert_eq!(io.load(REGS, 102), 0x2241c);
    for i in 0..32 {
        assert_eq!(io.load(REGS, 104 + 2 * i), 0x22600 + 4 * i as u32);
        assert_eq!(io.load(REGS, 105 + 2 * i), 0);
    }
    assert_eq!(io.load(REGS, 168), 0x22068);
    assert_eq!(io.load(REGS, 169), 0);
    assert_eq!(io.load(REGS, 170), 0x05000000);
}

#[test]
fn comet_lake_reports_refusal_stage_without_submitting_work() {
    for (reg, value, reason) in [
        (0x7019c, 0x400000, "firmware picture is about to change or protected"),
        (0x7019c, 0x200004, "firmware picture is about to change or protected"),
        (0x701ac, 0x200024, "firmware picture is about to change or protected"),
        (0x701ac, 0x201020, "firmware picture is about to change or protected"),
        (0x43208, 1 << 31, "display compression is on"),
        (0x6f800, 1 << 31, "panel self refresh is on"),
        (0x6f900, 1 << 31, "panel self refresh is on"),
        (MI, 0x300, "engine busy or already configured"),
        (PRIVATE_PAT, u32::MAX, "unreadable private PAT"),
    ] {
        let io = Mock::new(false);
        io.0.lock().unwrap().regs.insert(reg, value);
        assert_eq!(probe(&COMET, &FB, io.clone()).err(), Some(reason));
        let m = io.0.lock().unwrap();
        assert_eq!(m.submissions, 0);
        assert!(m.gtt[256..263].iter().all(|&pte| pte == 0));
        assert!(!m.retained);
    }
}

#[test]
fn only_the_address_of_the_live_surface_counts() {
    // As a ThinkPad P15s shows it: SURF 0, SURFLIVE 0x20, self refresh prepared but off
    for (live, good) in [(0x200000, true), (0x200fe0, true), (0x200024, false), (0x201020, false)] {
        let io = Mock::new(false);
        io.0.lock().unwrap().regs.extend([
            (0x701ac, 0x200020), (0x6f800, 0x100001), (0x6f900, 0x2811), (0x68180, 0x9080_0000),
        ]);
        let mut blit = probe(&COMET, &FB, io.clone()).unwrap();
        assert!(blit.ready());
        io.0.lock().unwrap().regs.insert(0x701ac, live);
        assert_eq!(blit.ready(), good, "{live:x}");
    }
}

#[test]
fn a_refused_picture_names_the_reason_and_the_values() {
    let same = |v| [(0x7019c, v), (0x701ac, v)];
    for (changes, reason, shown) in [
        (vec![(0x70180, 0x8400_0400)], "is tiled or compressed", "ctl=84000400"),
        (vec![(0x70188, 0x7ff & !(FB.pitch / 64))], "has another row length", "plane 1: ctl=84000000 stride="),
        (vec![(0x70180, 0x8200_0000)], "has another pixel format", "ctl=82000000"),
        (vec![(0x701a4, 16)], "does not start at its first pixel", "offset=10"),
        (same(0x60_0000).to_vec(), "lies at another address", "surf=600000 live=600000"),
        (same(0x800_0000).to_vec(), "lies at another address", "page=not read"),
        (vec![(0x70180, 0)], "is on", "wanted: start=200000"),
    ] {
        let io = Mock::new(false);
        io.0.lock().unwrap().regs.extend(changes);
        let found = probe(&COMET, &FB, io.clone()).err().unwrap();
        assert!(found.starts_with(if reason == "is on" { "no firmware picture" } else { "firmware picture" }));
        assert!(found.ends_with(reason), "{found}");
        let report = super::super::TEST_REPORT.take();
        assert!(report.iter().any(|line| line.contains(shown)), "{report:?}");
        assert!(report.iter().all(|line| !line.contains("9b41")));
        assert_eq!(io.0.lock().unwrap().submissions, 0);
    }
    // The fence over the picture is named, others are not.
    let io = Mock::new(false);
    io.0.lock().unwrap().regs.extend([
        (0x70180, 0x8400_0400), (0x100008, 0x20_0001), (0x10000c, 0x9f_f01d), (0x100010, 0x200_0001), (0x100014, 0x2ff_f01d),
    ]);
    assert!(probe(&COMET, &FB, io).is_err());
    let report = super::super::TEST_REPORT.take();
    assert_eq!(report.iter().filter(|l| l.contains("fence")).count(), 1, "{report:?}");
    assert!(report.iter().any(|l| l == "Intel fence: 00200001/009ff01d"), "{report:?}");
}

#[test]
fn pending_flip_stops_blits_before_live_address_changes() {
    let io = Mock::new(false);
    let mut blit = probe(&COMET, &FB, io.clone()).unwrap();
    io.0.lock().unwrap().regs.insert(0x7019c, 0x400000);
    assert!(!blit.ready());
    assert_eq!(
        super::super::fallback_reason(),
        Some("BCS queue or scanout ownership lost")
    );
    io.0.lock().unwrap().regs.insert(0x7019c, 0x200000);
    assert!(!blit.ready());
    assert!(!blit.copy(10, 10, 20, 20, 5, 5));
    assert_eq!(io.0.lock().unwrap().submissions, 3);
}

fn occupied_prefix() -> Mock {
    let io = Mock::new(false);
    {
        let mut m = io.0.lock().unwrap();
        m.gtt.resize(2 * PTE_COUNT, 0);
        // Model fully reserved low memory plus 8 MiB beyond the prefix.
        // Leave the test's live plane PTEs and their own backing intact.
        for (i, pte) in m.gtt[..PTE_COUNT + 2048].iter_mut().enumerate() {
            if *pte == 0 {
                *pte = 0x3_0000_0001 + i as u64 * 4096;
            }
        }
        m.expected_ring = 0x04801000;
    }
    io
}

#[test]
fn comet_lake_maps_only_scratch_above_a_fully_reserved_prefix() {
    let io = occupied_prefix();
    let before = io.0.lock().unwrap().gtt.clone();
    let mut blit = probe(&COMET, &FB, io.clone()).unwrap();
    // Only the sparse 72 MiB page table is present above the prefix.
    assert_eq!(io.load(PD, 32 * 2), 0);
    assert_eq!(io.load(PD, 36 * 2), 0x40028003);
    assert_eq!(io.load(SCRATCH_PT, 2 * 2), 0);
    assert_eq!(io.load(SCRATCH_PT, 3 * 2), 0x40002003);
    assert_eq!(io.load(SCRATCH_PT, 4 * 2), 0);
    assert!(blit.copy(10, 10, 20, 20, 5, 5));
    drop(blit);
    let m = io.0.lock().unwrap();
    assert_eq!(m.gtt, before);
    assert!(!m.retained);
}

#[test]
fn wide_ggtt_uses_spare_space_without_overwriting_firmware_pages() {
    for device_id in [0x1616, 0x1916, 0x5916, 0x3e92, 0x9b41, 0x8a52] {
        let dev = PciDevice { device_id, ..DEV };
        let io = occupied_prefix();
        let before = {
            let mut m = io.0.lock().unwrap();
            if device_id == 0x1616 {
                m.regs.insert(0x70180, 0x98000000);
                m.regs.insert(0x70188, FB.pitch);
            }
            m.gtt.clone()
        };
        let mut engine = probe(&dev, &FB, io.clone()).unwrap();
        assert!(engine.fill(1, 1, 32, 32, 0xff012345));
        assert!(engine.copy(1, 1, 100, 100, 32, 32));
        assert_eq!(io.load(SCRATCH_PT, 6), 0x40002003);
        drop(engine);
        let m = io.0.lock().unwrap();
        assert_eq!(m.gtt, before);
        assert_eq!(m.submissions, 5);
        assert!(!m.retained);
    }
}

#[test]
fn high_ggtt_extension_is_bounded_and_never_relaxes_scanout_checks() {
    for case in 0..5 {
        let io = occupied_prefix();
        let mut dev = COMET;
        let mut fb = FB;
        {
            let mut m = io.0.lock().unwrap();
            match case {
                0 => m.gtt.truncate(PTE_COUNT),
                1 => m.gtt[PTE_COUNT..].fill(0x3_0000_0001),
                2 => m.gtt[2 * PTE_COUNT - 1] = 0x40000001,
                3 => {
                    dev = DEV;
                    m.gtt.truncate(PTE_COUNT);
                }
                _ => fb.addr += u64::from(PREFIX),
            }
        }
        let before = io.0.lock().unwrap().gtt.clone();
        let reason = probe(&dev, &fb, io.clone()).err().unwrap();
        assert_eq!(
            reason,
            [
                "GGTT extension unavailable",
                "no contiguous GGTT space",
                "GGTT unreadable or aliases DMA pages",
                "GGTT extension unavailable",
                "GOP layout outside linear aperture"
            ][case]
        );
        let m = io.0.lock().unwrap();
        assert_eq!(m.submissions, 0);
        assert_eq!(m.gtt, before);
    }
}

#[test]
fn comet_lake_panel_extents_stride_and_high_gop() {
    // Exercise both the native and firmware-padded pitches. The GOP address
    // and scanout backing are above 4 GiB; BLT operands remain GPU offsets.
    for (width, height, pitch, start, pipe, layer) in [
        (1920, 1080, 7680, 0, 0, 0),
        (1920, 1080, 8192, 0x200000, 1, 0),
        (3840, 2160, 15360, 0x400000, 2, 0),
        (3840, 2160, 16384, 0, 0, 0),
        (1920, 1080, 7680, 0, 0, 1),
        (1920, 1080, 8192, 0x200000, 1, 1),
        (3840, 2160, 16384, 0, 2, 1),
    ] {
        let io = Mock::new(false);
        let fb = FramebufferInfo {
            addr: 0x1_8000_0000 + u64::from(start),
            width,
            height,
            pitch,
            ..FB
        };
        let first = (start / PAGE) as usize;
        let end = first + (pitch * height).div_ceil(PAGE) as usize;
        let plane = 0x70180 + 0x1000 * pipe + layer * 0x100;
        let before = {
            let mut m = io.0.lock().unwrap();
            m.gtt.fill(0);
            for i in first..end {
                m.gtt[i] = 0x2_0000_0001 + i as u64 * 4096;
            }
            if first == 0 {
                m.expected_ring = (end as u32 + 1) * PAGE;
            }
            m.regs.insert(0x70180, 0);
            m.regs.insert(plane, 0x84000000);
            m.regs.insert(plane + 8, pitch / 64);
            m.regs
                .insert(plane + 0x10, (height - 1) << 16 | (width - 1));
            m.regs.insert(plane + 0x1c, start);
            m.regs.insert(plane + 0x2c, start);
            m.gtt.clone()
        };
        let mut engine = probe(&COMET, &fb, io.clone()).unwrap();
        let entry = |i: usize| {
            let page = PT + i / 512;
            let index = 2 * (i % 512);
            u64::from(io.load(page, index)) | (u64::from(io.load(page, index + 1)) << 32)
        };
        assert_eq!(entry(first), before[first] | 0x1a);
        assert_eq!(entry(end - 1), before[end - 1] | 0x1a);
        assert_eq!(entry(end), 0);
        assert!(engine.fill(0, 0, width, height, 0xff012345));
        assert_eq!(io.load(RING, 1) & 0xffff, pitch);
        assert_eq!(io.load(RING, 3), height << 16 | width);
        assert_eq!(io.load(RING, 4), start);
        assert_eq!(io.load(RING, 5), 0);
        assert!(!engine.fill(width - 1, height - 1, 2, 1, 0));
        assert!(engine.copy(0, 0, width - 1, height - 1, 1, 1));
        assert_eq!(io.load(RING, 7), pitch);
        assert_eq!(io.load(RING, 8), start);
        assert_eq!(io.load(RING, 9), 0);
        io.0.lock().unwrap().regs.insert(plane + 8, pitch / 64 + 1);
        assert!(!engine.ready());
        assert!(!engine.fill(0, 0, 1, 1, 0));
        let m = io.0.lock().unwrap();
        assert_eq!(m.submissions, 5);
    }
}

#[test]
fn gen9_secondary_scanout_rejects_overlays_and_pending_flips() {
    let secondary = || {
        let io = Mock::new(false);
        {
            let mut m = io.0.lock().unwrap();
            for offset in [0, 8, 0x10, 0x1c, 0x2c] {
                let value = m.regs.remove(&(0x70180 + offset)).unwrap();
                m.regs.insert(0x70280 + offset, value);
            }
            m.regs.insert(0x70180, 0);
        }
        io
    };
    for (reg, value) in [
        (0x70180, 1 << 31),
        (0x7028c, 1),
        (0x70280, 0x84200000),
        (0x70280, 0x84000400),
        (0x702ac, 0x300000),
    ] {
        let io = secondary();
        io.0.lock().unwrap().regs.insert(reg, value);
        assert!(probe(&COMET, &FB, io.clone()).is_err());
        assert_eq!(io.0.lock().unwrap().submissions, 0);
    }
    for device_id in [0x1916, 0x5916, 0x3e92, 0x9b41] {
        let io = secondary();
        let mut engine = probe(&PciDevice { device_id, ..DEV }, &FB, io.clone()).unwrap();
        assert!(engine.copy(0, 0, 10, 10, 2, 2));
        io.0.lock().unwrap().regs.insert(0x70180, 1 << 31);
        assert!(!engine.ready());
        io.0.lock().unwrap().regs.insert(0x70180, 0);
        assert!(!engine.fill(0, 0, 1, 1, 0));
        assert_eq!(io.0.lock().unwrap().submissions, 4);
    }
}

#[test]
fn plane_bits_that_do_not_move_pixels_are_accepted() {
    // Pipe gamma and CSC, RGBX order, alpha, gamma off, 180 degrees; then a
    // scaled picture and a flip source bit next to the address.
    for (reg, value) in [
        (0x70180, 0xc4902032),
        (0x70190, 719 << 16 | 1279),
        (0x7019c, 0x200008),
    ] {
        let io = Mock::new(false);
        io.0.lock().unwrap().regs.insert(reg, value);
        if reg == 0x7019c {
            io.0.lock().unwrap().regs.insert(0x701ac, value);
        }
        let mut engine = probe(&COMET, &FB, io.clone()).unwrap();
        assert!(engine.fill(1, 1, 4, 4, 1));
        // Whatever was accepted has to stay.
        io.0.lock().unwrap().regs.insert(reg, value ^ 0x10);
        assert!(!engine.ready());
    }
    // Other layouts of the pixels in memory never pass.
    for (reg, value) in [
        (0x70180, 0x84000400),
        (0x70180, 0x84001000),
        (0x70180, 0x84008000),
        (0x70180, 0x84000001),
        (0x70180, 0x84000200),
        (0x70180, 0x82000000),
        (0x70180, 0x04000000),
        (0x70180, u32::MAX),
        (0x70188, 1),
        (0x701a4, 1),
    ] {
        let io = Mock::new(false);
        io.0.lock().unwrap().regs.insert(reg, value);
        assert!(probe(&COMET, &FB, io.clone()).is_err(), "{reg:x}={value:x}");
        assert_eq!(io.0.lock().unwrap().submissions, 0);
    }
}

#[test]
fn a_second_mapping_counts_only_with_the_same_memory() {
    for good in [true, false] {
        let io = Mock::new(false);
        {
            let mut m = io.0.lock().unwrap();
            let count = (FB.height * FB.pitch).div_ceil(PAGE) as usize;
            for i in 0..count {
                m.gtt[8192 + i] = m.gtt[512 + i];
            }
            if !good {
                m.gtt[8192 + count - 1] += 4096;
            }
            m.regs.insert(0x7019c, 8192 * PAGE);
            m.regs.insert(0x701ac, 8192 * PAGE);
        }
        // Two entries for one frame are refused inside the picture only.
        assert_eq!(probe(&COMET, &FB, io.clone()).is_ok(), good);
    }
}

#[test]
fn pixels_bypass_caches_and_the_policy_is_restored() {
    for (pat, high, bits) in [(7, 0, 0x18), (0x0700_0007, 0, 8), (0x0707_0707, 0x0700_0707, 0x90)] {
        let io = Mock::new(false);
        {
            let mut m = io.0.lock().unwrap();
            m.regs.insert(PRIVATE_PAT, pat);
            m.regs.insert(PRIVATE_PAT + 4, high);
            m.regs.insert(BLT_MOCS, 0x3b);
        }
        let engine = probe(&COMET, &FB, io.clone()).unwrap();
        assert_eq!(io.load(PT + 1, 0), 0x200003 | bits);
        assert_eq!(io.0.lock().unwrap().regs[&BLT_MOCS], MOCS_UNCACHED);
        drop(engine);
        assert_eq!(io.0.lock().unwrap().regs[&BLT_MOCS], 0x3b);
    }
    let io = Mock::new(false);
    io.0.lock().unwrap().regs.extend([(PRIVATE_PAT, 0x0707_0707), (PRIVATE_PAT + 4, 0x0707_0707)]);
    assert_eq!(probe(&COMET, &FB, io.clone()).err(), Some(NEEDS_TEST));
    let m = io.0.lock().unwrap();
    assert_eq!((m.submissions, m.regs[&PRIVATE_PAT]), (0, 0x0707_0707));
}

#[test]
fn the_test_entry_uses_the_spare_memory_type_and_gives_it_back() {
    // As a ThinkPad P15s starts: everything cached, blitter follows the page tables
    let start = || {
        let io = Mock::new(false);
        io.0.lock().unwrap().regs.extend([
            (PRIVATE_PAT, 0x0303_0303), (PRIVATE_PAT + 4, 0x0303_0303), (BLT_MOCS, 0x30), (0x701ac, 0x200020),
        ]);
        io
    };
    let pat = |io: &Mock| {
        let m = io.0.lock().unwrap();
        (m.regs[&PRIVATE_PAT], m.regs[&(PRIVATE_PAT + 4)])
    };
    let io = start();
    let mut blit = super::probe(&COMET, &FB, io.clone(), true).unwrap();
    assert_eq!(pat(&io), (0x0003_0303, 0x0303_0303));
    assert_eq!(io.load(PT + 1, 0), 0x200003 | 0x18);
    assert!(blit.fill(1, 1, 4, 4, 1));
    drop(blit);
    assert_eq!(pat(&io), (0x0303_0303, 0x0303_0303));
    assert_eq!(io.0.lock().unwrap().regs[&BLT_MOCS], 0x30);
    // Somebody else changes the table: no further job, and we leave it alone.
    let io = start();
    let mut blit = super::probe(&COMET, &FB, io.clone(), true).unwrap();
    let jobs = io.0.lock().unwrap().submissions;
    io.0.lock().unwrap().regs.insert(PRIVATE_PAT, 0x0503_0303);
    assert!(!blit.ready() && !blit.fill(1, 1, 4, 4, 1));
    drop(blit);
    assert_eq!((pat(&io).0, io.0.lock().unwrap().submissions), (0x0503_0303, jobs));
    // A failed self-test gives it back, a table with a free entry is not touched.
    let io = start();
    io.0.lock().unwrap().bad_readback = true;
    assert_eq!(super::probe(&COMET, &FB, io.clone(), true).err(), Some("scratch fill readback mismatch"));
    assert_eq!(pat(&io).0, 0x0303_0303);
    let io = start();
    io.0.lock().unwrap().regs.insert(PRIVATE_PAT, 0x0003_0303);
    let blit = super::probe(&COMET, &FB, io.clone(), true).unwrap();
    assert_eq!(pat(&io).0, 0x0003_0303);
    drop(blit);
    assert_eq!(pat(&io).0, 0x0003_0303);
}

#[test]
fn without_shared_caches_every_job_is_written_back() {
    for (pat, coherent) in [(7, true), (0, false)] {
        let io = Mock::new(false);
        io.0.lock().unwrap().regs.insert(PRIVATE_PAT, pat);
        let mut engine = probe(&COMET, &FB, io.clone()).unwrap();
        let before = io.0.lock().unwrap().flushed;
        assert!(before.iter().all(|&n| n > 0));
        assert!(engine.fill(1, 1, 4, 4, 1));
        let after = io.0.lock().unwrap().flushed;
        for page in [RING, REGS, STATUS, SCRATCH] {
            assert_eq!(after[page] == before[page], coherent, "page {page}");
        }
    }
}
