// SPDX-License-Identifier: MIT
//! Host-only QuZ model. The real microcode is verified and staged but never
//! run by the host. Simulated hardware releases each reply on its doorbell.
use super::*;
use crate::{verify, Family, Run};
use std::{cell::Cell, collections::BTreeMap};

struct Device {
    csr: BTreeMap<u32, u32>,
    prph: BTreeMap<u32, u32>,
    status: *mut u8,
    master: bool,
    started: bool,
    reset: usize,
    hipm: Vec<u32>,
    commands: Vec<u32>,
    scenario: usize,
}
impl Bus for Device {
    fn read(&self, reg: u32) -> u32 {
        if reg == 0x450 {
            let address = self.csr[&0x448];
            return *self.prph.get(&address).unwrap_or(&0);
        }
        *self.csr.get(&reg).unwrap_or(&0)
    }
    fn write(&mut self, reg: u32, mut val: u32) {
        match reg {
            0x44c => {
                let address = self.csr[&0x444];
                if address == 0x03005c44 {
                    assert!(self.master);
                    assert_eq!(self.prph[&0x0300348c], 15);
                    assert_eq!(self.prph[&0x03003480], 0x88fa88fa);
                    assert_eq!(self.csr[&0] & 0xff8f, 0x9001);
                    assert_eq!(self.reset, 2);
                    self.started = true;
                    self.csr.insert(INTA, 1);
                } else {
                    assert!(!self.master);
                    if address == 0x03003458 {
                        self.hipm.push(val)
                    }
                    if self.scenario == 1 && address == 0x03003480 {
                        return;
                    }
                    self.prph.insert(address, val);
                }
            }
            0 if self.scenario == 15 && self.reset > 0 => val &= !OWN,
            GP if self.scenario != 13 => val |= CLOCK,
            0x448 => assert_eq!(
                self.read(GP) & (CLOCK | 8 | RF_ON | SLEEP),
                CLOCK | 8 | RF_ON
            ),
            INTA => val = self.read(INTA) & !val,
            RESET if val & 0x200 != 0 => val |= 0x100,
            RESET if val & 0x80 != 0 => {
                self.reset += 1;
                self.csr.insert(0, 0);
                self.csr.insert(GP, RF_ON);
                val = 0;
            }
            0x1c80 => {
                assert!(self.master && self.started);
                assert_eq!(val, POSTED as u32);
                if self.scenario == 16 {
                    self.csr.insert(0, 0);
                }
                unsafe {
                    self.status
                        .write_volatile(if self.scenario == 4 { 2 } else { 1 })
                }
            }
            0x460 => {
                assert!(self.master && self.started);
                self.commands.push(val);
                assert_eq!(val, self.commands.len() as u32);
                let closed = match val {
                    1 => 2,
                    2 if self.scenario == 8 => 3,
                    2 => 4,
                    3 => 5,
                    _ => unreachable!(),
                };
                unsafe { self.status.write_volatile(closed) }
            }
            _ => {}
        }
        self.csr.insert(reg, val);
    }
    fn delay(&self, _: u64) {}
    fn master(&mut self, on: bool) -> bool {
        self.master = on;
        true
    }
}

fn init<'a>(sections: &Sections<'_>, live: &'a Cell<usize>) -> Context<Run<'a>> {
    Context::build(0x351, sections, |n| {
        let base = 0x140000000 + live.get() as u64 * 32768;
        live.set(live.get() + 1);
        Some(Run {
            base,
            live,
            data: vec![0xaa; n * 4096],
        })
    })
    .unwrap()
}

fn run(sections: &Sections<'_>, scenario: usize) -> (Result<Option<Info>>, Vec<u32>) {
    let live = Cell::new(0);
    let mut c = init(sections, &live);
    let payload = &c.pins[DATA + POSTED];
    for (i, (cmd, group, flags)) in [(3, 2, 2), (0, 12, 0), (2, 12, 0)].into_iter().enumerate() {
        let tfd = &c.pins[CMD].data[i * 256..][..256];
        assert_eq!(&tfd[..4], &[1, 0, 12, 0]);
        assert_eq!(&tfd[4..12], &(payload.base + (i * 64) as u64).to_le_bytes());
        assert!(tfd[12..].iter().all(|&b| b == 0));
        assert_eq!(
            &payload.data[i * 64..][..12],
            &[cmd, group, i as u8, 0, 4, 0, 0, 0, flags, 0, 0, 0]
        );
    }
    for (i, hdr) in [
        [148, 0, 0, 0, 1, 0, 0, 128, 0xfe, 0xca, 0, 0],
        [4, 0, 0, 0, 3, 2, 0, 0, 0, 0, 0, 0],
        [4, 0, 0, 0, 0, 12, 1, 0, 0, 0, 0, 0],
        [4, 0, 0, 0, 4, 0, 0, 128, 0, 0, 0, 0],
        [216, 1, 0, 0, 2, 12, 2, 0, 0, 0, 0, 0],
    ]
    .into_iter()
    .enumerate()
    {
        c.pins[USED].data[i * 4] = (i + 1) as u8;
        c.pins[DATA + i].data[..12].copy_from_slice(&hdr);
    }
    let nvm = &mut c.pins[DATA + 4].data;
    for (i, val) in [(12, 1), (16, 3), (20, 3), (24, 3), (32, 51)] {
        nvm[i] = val
    }
    let mut prph = BTreeMap::new();
    match scenario {
        2 => {
            prph.insert(0x03003440, 1 << 12);
        }
        3 => c.pins[DATA].data[0] = 132,
        5 => c.pins[DATA + 1].data[6] = 1,
        6 => nvm[32] = 111,
        7 => nvm[8] = 1,
        9 => c.pins.swap(DATA + 2, DATA + 3),
        10 => nvm[0] = 4,
        11 => c.pins[DATA].data[10] = 1,
        12 => c.pins[DATA + 1].data[4] = 0,
        14 => {
            prph.insert(0x03003440, u32::MAX);
        }
        _ => {}
    }
    let mut dev = Device {
        csr: BTreeMap::from([(GP, RF_ON), (0x28, 0x351)]),
        prph,
        status: c.pins[STATUS].data.as_mut_ptr(),
        master: false,
        started: false,
        reset: 0,
        hipm: Vec::new(),
        commands: Vec::new(),
        scenario,
    };
    let blocks = c.blocks();
    let result = diagnose(&mut dev, c);
    assert!(!dev.master);
    if scenario == 16 {
        assert_eq!(result, Err("AX201 lost ownership, DMA pages quarantined"));
        assert_eq!(dev.reset, 2);
        assert!(dev.commands.is_empty());
        assert_eq!(live.get(), blocks);
        return (result, dev.commands);
    }
    assert_eq!(live.get(), 0);
    assert_eq!(dev.read(0) & OWN, 0);
    if scenario == 15 {
        assert_eq!(dev.reset, 1);
        assert_eq!(dev.read(RESET), 0);
        assert!(dev.hipm.is_empty())
    } else if matches!(scenario, 2 | 13 | 14) {
        assert_eq!(dev.read(GP) & 8, 0);
        if scenario == 13 {
            assert_eq!(dev.read(0x448), 0)
        }
        assert_eq!(dev.reset, 0)
    } else {
        assert_eq!(dev.hipm, [1024, 1027, 3]);
        assert_eq!(dev.reset, 3);
    }
    assert_eq!(dev.started, !matches!(scenario, 1 | 2 | 13 | 14 | 15));
    (result, dev.commands)
}

#[test]
fn reject_repeated_alive_and_rf_kill_before_command() {
    let mut state = ax201::Init::default();
    let mut device = Device {
        csr: BTreeMap::from([(GP, RF_ON | CLOCK)]),
        prph: BTreeMap::new(),
        status: std::ptr::null_mut(),
        master: false,
        started: false,
        reset: 0,
        hipm: Vec::new(),
        commands: Vec::new(),
        scenario: 0,
    };
    assert_eq!(state.timeout(), "AX201 ALIVE timeout");
    let alive = [148, 0, 0, 0, 1, 0, 0, 128, 0xfe, 0xca, 0, 0];
    assert!(state.consume(alive, 148, || panic!()).unwrap());
    assert!(state.consume(alive, 148, || panic!()).is_err());
    device.csr.insert(GP, 0);
    assert!(state.advance(&mut device).is_err());
    assert!(device.commands.is_empty());
}

#[test]
#[ignore = "uses the pinned QuZ-HR API 77 image in ANYOS_WIFI_DIR"]
fn quz_hr_dqa_boot_and_failure_paths() {
    let dir = std::path::PathBuf::from(std::env::var_os("ANYOS_WIFI_DIR").unwrap());
    let bytes = std::fs::read(dir.join(Family::Ax201.file().0)).unwrap();
    let parts = verify(Family::Ax201, &bytes).unwrap().sections.unwrap();
    for scenario in 0..=16 {
        let (result, sent) = run(&parts, scenario);
        if matches!(scenario, 0 | 9) {
            assert_eq!(
                result,
                Ok(Some(Info {
                    version: 1,
                    tx: 3,
                    rx: 3,
                    channels: 51
                }))
            );
            assert_eq!(sent, [1, 2, 3])
        } else {
            assert!(result.is_err(), "case {scenario}");
            if matches!(scenario, 1..=4 | 11) {
                assert!(sent.is_empty())
            }
            if scenario == 8 {
                assert_eq!(result, Err("AX201 INIT_COMPLETE timeout"));
                assert_eq!(sent, [1, 2]);
            }
        }
    }
}

// A synthetic completion is only visible after the device publishes the
// status pointer. Check repeated scans across both command and RX wraps.
#[derive(Default)]
struct Scanner {
    txwrite: Option<u32>,
    write: u8,
    closed: usize,
    blocked: bool,
    returned: usize,
    lost_at: Option<usize>,
    reads: Cell<usize>,
}

impl Bus for Scanner {
    fn read(&self, reg: u32) -> u32 {
        if reg == 0 {
            self.reads.set(self.reads.get() + 1);
            return if self.lost_at == Some(self.reads.get()) {
                0
            } else {
                OWN
            };
        }
        if reg == GP && !self.blocked {
            RF_ON | CLOCK
        } else {
            0
        }
    }
    fn write(&mut self, reg: u32, val: u32) {
        match reg {
            0x460 if val >> 16 != 0 => self.txwrite = Some(val),
            0x460 => self.write = val as u8,
            0x1c80 => {
                self.returned += 8;
                assert_eq!(val as usize, (POSTED + self.returned) % 256);
            }
            _ => panic!(),
        }
    }
    fn delay(&self, _: u64) {}
    fn master(&mut self, _: bool) -> bool {
        panic!()
    }
}
impl Scanner {
    fn reply(&mut self, rx: &Receiver, id: u8, group: u8, seq: u16, data: &[u8]) {
        let buffer = self.closed % POSTED;
        unsafe {
            let p = rx.buffers[buffer];
            p.cast::<u32>().write_unaligned(4 + data.len() as u32);
            p.add(4).write(id);
            p.add(5).write(group);
            p.add(6).cast::<u16>().write_unaligned(seq);
            core::ptr::copy_nonoverlapping(data.as_ptr(), p.add(8), data.len());
            rx.used
                .cast::<u32>()
                .add(self.closed % 256)
                .write_volatile(buffer as u32 + 1);
            self.closed += 1;
            rx.status
                .cast::<u16>()
                .write_volatile((self.closed % 256) as u16);
        }
    }
    fn command(&self, rx: &Receiver, id: u8, len: usize) -> Vec<u8> {
        self.wire(rx, id, len, 1, 0)
    }
    fn wire(&self, rx: &Receiver, id: u8, len: usize, group: u8, version: u8) -> Vec<u8> {
        let index = self.write.wrapping_sub(1);
        let desc = unsafe {
            core::slice::from_raw_parts(rx.commands.add(256 * (index as usize % 32)), 256)
        };
        assert_eq!(desc[0], if len > 12 { 2 } else { 1 });
        let mut bytes = Vec::new();
        for i in 0..desc[0] as usize {
            let off = 2 + 10 * i;
            let size = u16::from_le_bytes(desc[off..off + 2].try_into().unwrap()) as usize;
            let addr = u64::from_le_bytes(desc[off + 2..off + 10].try_into().unwrap());
            let start = (addr - rx.payload_address) as usize;
            assert!(start + size <= 4096);
            bytes.extend_from_slice(unsafe {
                core::slice::from_raw_parts(rx.payload.add(start), size)
            });
        }
        assert_eq!(
            &bytes[..8],
            &[id, group, index, 0, len as u8, (len >> 8) as u8, 0, version]
        );
        assert_eq!(bytes.len(), len + 8);
        bytes[8..].to_vec()
    }
    fn ack(&mut self, rx: &Receiver, id: u8, data: &[u8]) {
        self.reply(rx, id, 1, u16::from(self.write.wrapping_sub(1)), data);
    }
}
fn scanner_context(live: &Cell<usize>, lar: bool) -> Context<Run<'_>> {
    let parts = Sections {
        lmac: vec![&[1; 4]],
        umac: vec![&[2; 4]],
        paging: vec![&[3; 4]],
    };
    let mut ctx = init(&parts, live);
    let mut prefix = [0; 28];
    prefix[8] = 3;
    prefix[20] = lar as u8;
    prefix[24] = 51;
    ctx.quz.as_mut().unwrap().channels =
        scan::Channels::nvm(&prefix, |i| if i == 5 { 0x101 } else { 0 });
    ctx
}

#[test]
fn api77_scan_respects_board_and_mcc_checks_completion_and_wraps() {
    let live = Cell::new(0);
    let mut ctx = scanner_context(&live, true);
    let rx = ctx.receiver().unwrap();
    let mut bus = Scanner::default();
    let mut rings = scan::Transport::new(&rx, &ctx, &mut bus).unwrap();
    rings.station(Some([2, 0, 0, 0, 0, 1]));
    rings
        .configure(
            &mut bus,
            Info {
                channels: 51,
                tx: 1,
                rx: 3,
                version: 1,
            },
        )
        .unwrap();
    assert_eq!(
        bus.command(&rx, 12, 12),
        [0, 0, 0, 0, 1, 0, 0, 0, 3, 0, 0, 0]
    );
    bus.ack(&rx, 12, &[]);
    rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
    for _ in 0..150 {
        rings.begin(&mut bus).unwrap();
        assert_eq!(&bus.command(&rx, 0xc8, 28)[..3], b"ZZ\x10");
        let mut profile = [0u8; 20 + 51 * 4];
        profile[16] = 51;
        for i in [5, 14, 18] {
            profile[20 + i * 4..24 + i * 4].copy_from_slice(&0x101u32.to_le_bytes());
        }
        bus.ack(&rx, 0xc8, &profile);
        rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
        let body = bus.command(&rx, 13, 1940);
        assert_eq!(&body[8..10], &[2, 8]); // pass all + force passive
        assert_eq!(body[45], 2);
        assert_eq!(&body[52..56], &[6, 1, 1, 0]);
        assert_eq!(&body[60..64], &[36, 0, 1, 0]);
        assert_eq!(body[586], 1);
        assert!(body[596..].iter().all(|&b| b == 0));
        bus.ack(&rx, 13, &[]);
        let mut payload = [0u8; 48 + 39];
        payload[0] = 39;
        payload[12] = 3;
        payload[32..35].copy_from_slice(&[50, 39, 6]);
        payload[48] = 0x80;
        payload[52..58].fill(0xff);
        payload[84..].copy_from_slice(&[3, 1, 6]);
        bus.reply(&rx, 0xc1, 0, 0x8000, &payload);
        payload[12] = 0;
        bus.reply(&rx, 0xc1, 0, 0x8000, &payload);
        payload[12] = 3;
        payload[34] = 52;
        bus.reply(&rx, 0xc1, 0, 0x8000, &payload);
        let mut count = 0;
        rings
            .pump(&mut bus, |f, r, ch| {
                assert_eq!((f.len(), r, ch), (39, -39, 6));
                count += 1
            })
            .unwrap();
        assert_eq!(count, 1);
        assert!(rings.busy());
        let mut end = [0u8; 16];
        end[6] = 1;
        bus.reply(&rx, 15, 0, 0x8000, &end);
        rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
        assert!(!rings.busy());
    }
    assert_eq!(bus.returned, bus.closed / 8 * 8);
}

#[test]
fn reject_forbidden_channel_wrong_uid_bad_sequence_or_rfkill() {
    for case in 0..6 {
        let live = Cell::new(0);
        let mut ctx = scanner_context(&live, case < 2);
        let rx = ctx.receiver().unwrap();
        let mut bus = Scanner::default();
        let mut rings = scan::Transport::new(&rx, &ctx, &mut bus).unwrap();
        rings.begin(&mut bus).unwrap();
        match case {
            0 => bus.ack(&rx, 0xc8, &[0; 19]),
            1 => {
                let mut empty = [0; 24];
                empty[16] = 1;
                bus.ack(&rx, 0xc8, &empty)
            }
            2 => bus.reply(&rx, 13, 1, 9, &[]),
            3 => {
                let mut end = [0; 16];
                end[6] = 1;
                end[0] = 1;
                bus.reply(&rx, 15, 1, 0x8000, &end)
            }
            4 => bus.blocked = true,
            5 => bus.reply(&rx, 15, 1, 0x8000, &[0; 16]),
            _ => unreachable!(),
        }
        assert!(rings.pump(&mut bus, |_, _, _| panic!()).is_err());
        assert_eq!(bus.write, 4)
    }
}

#[test]
fn loss_before_descriptor_or_doorbell_aborts_without_publication() {
    for step in [1, 2, 3] {
        let live = Cell::new(0);
        let mut ctx = scanner_context(&live, false);
        let rx = ctx.receiver().unwrap();
        let mut bus = Scanner {
            lost_at: Some(step),
            ..Default::default()
        };
        let mut rings = scan::Transport::new(&rx, &ctx, &mut bus).unwrap();
        assert_eq!(rings.begin(&mut bus), Err(scan::LOST));
        assert_eq!(bus.write, 0);
        if step < 3 {
            assert_eq!(unsafe { rx.commands.add(3 * 256).read_volatile() }, 0)
        }
    }
    for step in [1, 2, 10] {
        let live = Cell::new(0);
        let mut ctx = scanner_context(&live, false);
        let rx = ctx.receiver().unwrap();
        let mut bus = Scanner {
            lost_at: Some(step),
            ..Default::default()
        };
        let mut rings = scan::Transport::new(&rx, &ctx, &mut bus).unwrap();
        for _ in 0..8 {
            bus.reply(&rx, 0x77, 0, 0x8000, &[])
        }
        assert_eq!(rings.pump(&mut bus, |_, _, _| panic!()), Err(scan::LOST));
        assert_eq!(bus.returned, 0);
        if step < 3 {
            assert_eq!(unsafe { rx.free.add(POSTED).read_volatile() }, 0)
        }
    }
}

#[test]
fn station_candidate_requires_both_active_profiles_and_expires_on_chub() {
    for case in 0..10 {
        let live = Cell::new(0);
        let mut ctx = scanner_context(&live, true);
        let mut prefix = [0; 28];
        prefix[8] = 3;
        prefix[20] = 1;
        prefix[24] = 51;
        ctx.quz.as_mut().unwrap().channels =
            scan::Channels::nvm(&prefix, |_| if case == 1 { 0x101 } else { 0x109 });
        let rx = ctx.receiver().unwrap();
        let mut bus = Scanner::default();
        let mut rings = scan::Transport::new(&rx, &ctx, &mut bus).unwrap();
        if case != 2 {
            rings.station(Some([2, 0, 0, 0, 0, 1]));
        }
        rings.begin(&mut bus).unwrap();
        let mut profile = [0u8; 20 + 51 * 4];
        profile[16] = 51;
        profile[12] = if case == 3 { 8 } else { 2 };
        profile[4..6].copy_from_slice(match case {
            4 => b"00",
            5 => b"ZZ",
            _ => b"ED",
        });
        let mask: u32 = match case {
            6 => 0x101,
            7 => 0x119,
            8 => 0x129,
            _ => 0x109,
        };
        for i in [5, 11, 14] {
            profile[20 + i * 4..24 + i * 4].copy_from_slice(&mask.to_le_bytes());
        }
        bus.ack(&rx, 0xc8, &profile);
        rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
        assert!(!rings.active_candidate(6));
        bus.ack(&rx, 13, &[]);
        let mut end = [0u8; 16];
        end[6] = 1;
        if case == 9 {
            bus.reply(&rx, 0xc9, 0, 0x8000, &[0; 4])
        }
        bus.reply(&rx, 15, 0, 0x8000, &end);
        rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
        assert_eq!(rings.active_candidate(6), case == 0);
        for ch in [0, 1, 12, 36, 255] {
            assert!(!rings.active_candidate(ch))
        }
        bus.reply(&rx, 0xc9, 0, 0x8000, &[0; 4]);
        rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
        assert!(!rings.active_candidate(6));
    }
}

#[test]
fn station_setup_binds_exact_fresh_bss_after_acknowledged_power_phy_and_mac() {
    run_station(&[130], &[], 0, 0..19);
}

#[test]
fn station_uses_bss_basic_rate_in_tx_v9() {
    run_station(&[0x8c, 18, 0x98, 36, 0xb0], &[], 0x100, 0..1);
    run_station(&[12, 18, 0x98, 36], &[], 0x102, 0..1);
    run_station(&[2, 4, 11, 0x96], &[0x8c], 0x100, 0..1);
    run_station(&[2, 0x84, 11, 22], &[], 1, 0..1);
}

fn run_station(rates: &[u8], extended: &[u8], expected: u32, cases: core::ops::Range<usize>) {
    use libwifi::WifiSecurity;
    for case in cases {
        let live = Cell::new(0);
        let parts = Sections {
            lmac: vec![&[1; 4]],
            umac: vec![&[2; 4]],
            paging: vec![&[3; 4]],
        };
        let mut ctx = Context::stage_mode(0x351, &parts, None, true, |n| {
            let base = 0x140000000 + live.get() as u64 * 65536;
            live.set(live.get() + 1);
            Some(Run {
                base,
                live: &live,
                data: vec![0xaa; n * 4096],
            })
        })
        .unwrap();
        let mut prefix = [0; 28];
        prefix[8] = 3;
        prefix[20] = 1;
        prefix[24] = 51;
        ctx.quz.as_mut().unwrap().channels = scan::Channels::nvm(&prefix, |_| 0x109);
        let rx = ctx.receiver().unwrap();
        let mut bus = Scanner::default();
        let mut rings = scan::Transport::new(&rx, &ctx, &mut bus).unwrap();
        let local = [2, 0, 0, 0, 0, 1];
        let peer = [2, 0, 0, 0, 0, 2];
        rings.station(Some(local));
        rings.rescan(&mut bus, Some(peer)).unwrap();
        let mut profile = [0u8; 20 + 51 * 4];
        profile[16] = 51;
        profile[12] = 2;
        profile[4..6].copy_from_slice(b"ED");
        profile[40..44].copy_from_slice(&0x109u32.to_le_bytes());
        bus.ack(&rx, 0xc8, &profile);
        rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
        bus.ack(&rx, 13, &[]);
        let mut mpdu = vec![0u8; 48 + 36];
        mpdu[12] = 3;
        mpdu[34] = 6;
        mpdu[36..40].copy_from_slice(&(u32::MAX - 1000).to_le_bytes());
        mpdu[48] = 0x80;
        mpdu[52..58].fill(255);
        mpdu[58..64].copy_from_slice(&peer);
        mpdu[64..70].copy_from_slice(&peer);
        mpdu[80] = 100;
        mpdu[82] = if case == 1 { 17 } else { 1 };
        mpdu.extend_from_slice(&[0, 2, b'a', b'p', 1, rates.len() as u8]);
        mpdu.extend_from_slice(rates);
        mpdu.extend_from_slice(&[3, 1, 6, 5, 4, 1, 2, 0, 0]);
        if !extended.is_empty() {
            mpdu.extend_from_slice(&[50, extended.len() as u8]);
            mpdu.extend_from_slice(extended);
        }
        if rates == [130] {
            for invalid in [2, 0xff] {
                let mut bad = mpdu[48..].to_vec();
                bad[42] = invalid;
                assert!(client::Target::parse(&bad, 6, 0).is_none());
            }
        }
        mpdu[0] = (mpdu.len() - 48) as u8;
        bus.reply(&rx, 0xc1, 0, 0x8000, &mpdu);
        let mut end = [0u8; 16];
        end[6] = 1;
        bus.reply(&rx, 15, 0, 0x8000, &end);
        rings.pump(&mut bus, |_, _, _| {}).unwrap();
        let before = bus.write;
        let info = Info {
            version: 1,
            tx: 1,
            rx: 3,
            channels: 51,
        };
        assert_eq!(rings.advertisement().unwrap().ssid, Some(b"ap".as_slice()));
        assert!(!rings.selected_profile(peer, 6, b"ap", WifiSecurity::Wpa2Personal));
        let result = rings.prepare_station(
            &mut bus,
            info,
            if case == 2 { [0; 10] } else { [42; 10] },
            peer,
            6,
            if case == 3 { b"xx" } else { b"ap" },
            WifiSecurity::Open,
        );
        if matches!(case, 1..=3) {
            assert!(result.is_err());
            assert_eq!(before, bus.write);
            continue;
        }
        result.unwrap();
        for (i, (cmd, n, group, version)) in [
            (0x98, 4, 1, 0),
            (0x9f, 44, 1, 0),
            (8, 32, 1, 0),
            (8, 32, 5, 2),
            (0x28, 148, 1, 0),
            (0x2b, 28, 1, 0),
            (0x18, 48, 1, 0),
            (4, 20, 4, 0),
            (0x1d, 24, 1, 0),
            (0x1d, 24, 1, 0),
        ]
        .into_iter()
        .enumerate()
        {
            let bytes = bus.wire(&rx, cmd, n, group, version);
            match i {
                0 => assert_eq!(bytes, [1, 0, 0, 0]),
                1 => {
                    assert_eq!(bytes[0], 2);
                    assert_eq!(&bytes[16..36], &[42, 0].repeat(10))
                }
                2 => assert_eq!(&bytes[8..13], &[6, 0, 0, 0, 1]),
                3 => assert_eq!(&bytes[4..6], &[6, 40]),
                4 => {
                    assert_eq!(&bytes[16..22], &local);
                    assert_eq!(&bytes[24..30], &peer);
                    assert_eq!(bytes[116], 100);
                    assert_eq!(bytes[124], 200)
                }
                5 => assert_eq!(&bytes[12..20], &[255; 8]),
                6 => assert_eq!(&bytes[8..14], &peer),
                7 => assert_eq!(bytes, [0; 20]),
                8 | 9 => assert_eq!(bytes[1], if i == 8 { 15 } else { 0 }),
                _ => unreachable!(),
            }
            let err = case <= 10 && case == i + 4 || case == 11 && i == 3 || case == 12 && i == 5;
            let status = if case <= 10 && case == i + 4 {
                2
            } else {
                u8::from(i == 6)
            };
            let index = bus.write;
            let response = if i >= 8 {
                vec![i as u8, 0, 0, 0, 255, 0, 0, 0]
            } else {
                vec![status, 0, 0, 0]
            };
            bus.reply(
                &rx,
                cmd,
                if case == 11 && i == 3 { 1 } else { group },
                u16::from(index - 1),
                &response,
            );
            if case == 12 && i == 5 {
                bus.reply(&rx, 0xc9, 0, 0x8000, &[0; 4])
            }
            let pumped = rings.pump(&mut bus, |_, _, _| panic!());
            if err {
                assert!(pumped.is_err());
                assert_eq!(index, bus.write);
                break;
            }
            pumped.unwrap();
        }
        if case == 0 || case >= 13 {
            assert!(!rings.busy());
            assert!(rings.begin(&mut bus).is_err());
            use crate::wifi::{
                open_station::{Event, Station},
                BssInfo,
            };
            let mut ssid = [0; 32];
            ssid[..2].copy_from_slice(b"ap");
            let (mut client, auth) = Station::start(
                local,
                BssInfo {
                    bssid: peer,
                    ssid,
                    ssid_len: 2,
                    channel: 6,
                    rssi: -41,
                    security: WifiSecurity::Open,
                },
            )
            .unwrap();
            if case == 13 || case == 14 {
                bus.lost_at = Some(bus.reads.get() + case - 12);
                assert_eq!(rings.transmit(&mut bus, &auth), Err(scan::LOST));
                assert_eq!(bus.txwrite, None);
                continue;
            }
            if case == 15 {
                bus.blocked = true;
                assert!(rings.transmit(&mut bus, &auth).is_err());
                assert_eq!(bus.txwrite, None);
                continue;
            }
            rings.transmit(&mut bus, &auth).unwrap();
            assert!(rings.busy());
            assert!(rings.transmit(&mut bus, &auth).is_err());
            assert_eq!(bus.txwrite, Some(8 << 16));
            let mut ack = [0u8; 48];
            ack[0] = 1;
            ack[36] = 8;
            ack[40] = 1;
            if case == 16 {
                ack[36] = 9
            }
            if case == 17 {
                ack[44] = 1
            }
            if case == 18 {
                ack[40] = 2
            }
            bus.reply(&rx, 0x1c, 0, 0x8000, &ack);
            let result = rings.pump(&mut bus, |_, _, _| panic!());
            if case >= 16 {
                assert!(result.is_err());
                continue;
            }
            result.unwrap();
            let mut response = [0u8; 48 + 30];
            response[0] = 30;
            response[12] = 3;
            response[34] = 6;
            response[48] = 0xb0;
            response[52..58].copy_from_slice(&local);
            response[58..64].copy_from_slice(&peer);
            response[64..70].copy_from_slice(&peer);
            response[74] = 2;
            bus.reply(&rx, 0xc1, 0, 0x8000, &response);
            let mut event = Event::Ignore;
            rings
                .pump(&mut bus, |f, _, _| event = client.receive_management(f))
                .unwrap();
            let Event::Associate(request) = event else {
                panic!()
            };
            rings.transmit(&mut bus, &request).unwrap();
            assert_eq!(bus.txwrite, Some((8 << 16) | 1));
            ack[44] = 1;
            bus.reply(&rx, 0x1c, 0, 0x8000, &ack);
            response[48] = 0x10;
            response[74] = 0;
            response[76] = 31;
            bus.reply(&rx, 0xc1, 0, 0x8000, &response);
            let mut event = Event::Ignore;
            rings
                .pump(&mut bus, |f, _, _| event = client.receive_management(f))
                .unwrap();
            let Event::Associated(aid) = event else {
                panic!()
            };
            rings.associate(&mut bus, aid).unwrap();
            let mac = bus.command(&rx, 0x28, 148);
            assert_eq!(mac[4], 2);
            assert_eq!(mac[100], 1);
            assert_eq!(mac[136], 31);
            assert_eq!(
                u32::from_le_bytes(mac[104..108].try_into().unwrap()),
                101399
            );
            bus.ack(&rx, 0x28, &[]);
            rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
            assert!(rings.transmit(&mut bus, &auth).is_err());
            // Neither a neighbour on our channel nor another BSSID
            // sharing the transmitter may reach the link-loss handler.
            let mut foreign = mpdu.clone();
            foreign[64..70].copy_from_slice(&[2, 0, 0, 0, 0, 3]);
            bus.reply(&rx, 0xc1, 0, 0x8000, &foreign);
            foreign[58..64].copy_from_slice(&[2, 0, 0, 0, 0, 3]);
            bus.reply(&rx, 0xc1, 0, 0x8000, &foreign);
            bus.reply(&rx, 0xc1, 0, 0x8000, &mpdu);
            let mut received = 0;
            rings
                .pump(&mut bus, |f, _, _| {
                    assert_eq!(f, &mpdu[48..]);
                    received += 1;
                })
                .unwrap();
            assert_eq!(received, 1);
            let mut ethernet = [0u8; 46];
            ethernet[..6].fill(255);
            ethernet[6..12].copy_from_slice(&local);
            ethernet[12..14].copy_from_slice(&[8, 0]);
            ethernet[14..18].copy_from_slice(&[0x45, 0, 0, 32]);
            let mut data = Vec::new();
            for i in 0..300u32 {
                data = client.transmit(&ethernet).unwrap();
                rings.transmit(&mut bus, &data).unwrap();
                assert_eq!(bus.txwrite, Some((9 << 16) | (i & 255)));
                ack[36] = 9;
                ack[44] = i as u8;
                bus.reply(&rx, 0x1c, 1, 0x8000, &ack);
                rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
            }
            let mut down = [0u8; 112];
            down[0] = 64;
            down[12] = 3;
            down[34] = 6;
            down[48..].copy_from_slice(&data);
            down[49] = 2;
            down[52..58].copy_from_slice(&local);
            down[58..64].copy_from_slice(&peer);
            let original = [2, 0, 0, 0, 0, 4];
            down[64..70].copy_from_slice(&original);
            bus.reply(&rx, 0xc1, 0, 0x8000, &down);
            let mut returned = None;
            rings
                .pump(&mut bus, |f, _, _| returned = client.receive_data(f))
                .unwrap();
            ethernet[..6].copy_from_slice(&local);
            ethernet[6..12].copy_from_slice(&original);
            assert_eq!(returned.unwrap(), ethernet);
            bus.reply(&rx, 0xfe, 4, 0x8000, &[]);
            assert_eq!(
                rings.pump(&mut bus, |_, _, _| panic!()),
                Err("AX201 thermal shutdown")
            );
            drop(rings);
            drop(rx);
            let pins = &ctx.pins[DATA + POSTED + 1..];
            assert_eq!(&pins[3].data[..2], &[16, 0]);
            assert_eq!(&pins[4].data[64..68], &(expected | (1 << 14)).to_le_bytes());
            assert_eq!(&pins[4].data[128..168], &data[24..]);
            assert_eq!(&pins[1].data[..4], &[3, 0, 20, 0]);
        }
    }
}

#[test]
fn station_data_requires_matching_security() {
    use libwifi::WifiSecurity::*;
    let mut packet = [0u8; 1549];
    packet[0] = 8;
    packet[1] = 1;
    packet[24..32].copy_from_slice(&[0xaa, 0xaa, 3, 0, 0, 0, 0x08, 0]);
    assert!(scan::permitted(Open, &packet[..64]));
    assert!(!scan::permitted(Wpa2Personal, &packet[..64]));
    packet[30..32].copy_from_slice(&[0x88, 0x8e]);
    assert!(scan::permitted(Wpa2Personal, &packet[..64]));
    assert!(!scan::permitted(Wpa2Personal, &packet[..35]));
    packet[1] = 0x41;
    assert!(!scan::permitted(Open, &packet[..64]));
    assert!(scan::permitted(Wpa2Personal, &packet[..1548]));
    assert!(!scan::permitted(Wpa2Personal, &packet));
    assert!(!scan::permitted(Protected, &packet[..64]));
}

#[test]
fn padded_software_qos_keeps_ccmp_envelope() {
    let mut bytes = [0u8; 48 + 26 + 2 + 32 + 4];
    bytes[0] = 64;
    bytes[2] = 0x20;
    bytes[3] = 0x20;
    bytes[12] = 3;
    bytes[48] = 0x88;
    bytes[49] = 0x42;
    bytes[74..76].fill(0xff);
    bytes[76..108].fill(0x12);
    let mut copy = bytes;
    let f = scan::downlink(&mut copy).unwrap();
    assert_eq!(f.len(), 58);
    assert_eq!(f[26..], [0x12; 32]);
    for (where_, val) in [
        (0, 31),
        (0, 65),
        (3, 0x60),
        (12, 2),
        (13, 8),
        (13, 2),
        (49, 0x46),
        (72, 128),
    ] {
        let mut bad = bytes;
        bad[where_] = val;
        assert!(scan::downlink(&mut bad).is_none());
    }
}
