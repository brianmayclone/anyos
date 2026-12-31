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
    revision: u32,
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
                    if self.revision != 0x340 {
                        assert_eq!(self.prph[&0x0300348c], 15);
                        assert_eq!(self.prph[&0x03003480], 0x88fa88fa);
                        assert_eq!(self.csr[&0] & 0xff8f, 0x9000 | self.revision & 15);
                        assert_eq!(self.reset, 2);
                    } else {
                        // No CNVi power gating and no HPM on a card.
                        assert!(self.prph.keys().eq(&[0x03005c00]) && self.hipm.is_empty());
                        assert_eq!(self.csr[&0xd4], 0x88fa88fa);
                        assert_eq!(self.csr[&0] & 0xff8f, 0x9000);
                        assert_eq!(self.reset, 1);
                    }
                    assert_eq!(self.prph[&0x03005c00], 1 << 24);
                    self.started = true;
                    self.csr.insert(INTA, 1);
                } else {
                    assert!(!self.master);
                    if address == 0x03003458 {
                        self.hipm.push(val)
                    }
                    self.prph.insert(address, val);
                }
            }
            0 if self.scenario == 15 && self.reset > 0 => val &= !OWN,
            // The management engine lets go only when it is asked to.
            0 if self.scenario == 19 && val & 1 << 27 == 0 => val &= !OWN,
            // The clock needs the end of the initialization, not just a request.
            GP if self.scenario != 13 && val & 4 != 0 => val |= CLOCK,
            0x448 if !matches!(val, 0x03003440 | 0x03004d00) => assert_eq!(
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
                    2 if matches!(self.scenario, 8 | 17) => 3,
                    3 if self.scenario == 17 => 4,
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
    init_mac(sections, live, 0x351)
}
fn init_mac<'a>(sections: &Sections<'_>, live: &'a Cell<usize>, rev: u32) -> Context<Run<'a>> {
    Context::stage_mode(rev, sections, None, Mode::Scan, |n| {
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

fn run(
    sections: &Sections<'_>,
    scenario: usize,
    revision: u32,
) -> (Result<Option<Info>>, Vec<u32>) {
    let live = Cell::new(0);
    let mut c = init_mac(sections, &live, revision);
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
            prph.insert(0x03004d00, 1 << 12);
        }
        18 => {
            prph.insert(0x03003440, 1 << 12 | 5);
        }
        3 => c.pins[DATA].data[0] = 132,
        5 => c.pins[DATA + 1].data[6] = 1,
        6 => nvm[32] = 111,
        7 => nvm[8] = 1,
        9 => c.pins.swap(DATA + 2, DATA + 3),
        // NVM_ACCESS_COMPLETE and INIT_COMPLETE arrive in one buffer.
        17 => {
            let second: [u8; 12] = c.pins[DATA + 3].data[..12].try_into().unwrap();
            c.pins[DATA + 2].data[64..76].copy_from_slice(&second);
            let page = c.pins[DATA + 4].data.clone();
            c.pins[DATA + 3].data.copy_from_slice(&page);
        }
        10 => nvm[0] = 4,
        11 => c.pins[DATA].data[10] = 1,
        12 => c.pins[DATA + 1].data[4] = 0,
        14 => {
            prph.insert(0x03003440, 0xa5a5a5a2); // the clock is off
        }
        _ => {}
    }
    let mut dev = Device {
        csr: BTreeMap::from([(GP, RF_ON), (0x28, revision)]),
        prph,
        status: c.pins[STATUS].data.as_mut_ptr(),
        master: false,
        started: false,
        reset: 0,
        hipm: Vec::new(),
        commands: Vec::new(),
        scenario,
        revision,
    };
    if scenario == 1 {
        // The firmware of the computer used the radio before the start.
        dev.csr.extend([(0, OWN), (GP, RF_ON | CLOCK | 4 | 8), (MASK, 0x80000001), (INTA, 1)]);
    }
    let blocks = c.blocks();
    let result = diagnose(&mut dev, c);
    assert!(!dev.master);
    if revision == 0x340 {
        // Firmware and queue protocol are shared, only the reset count and
        // the power path differ.
        assert!(dev.started && dev.hipm.is_empty() && dev.prph.len() == 1);
        if scenario != 16 {
            assert_eq!((dev.reset, live.get(), dev.read(0) & OWN), (2, 0, 0));
        }
        return (result, dev.commands);
    }
    if scenario == 16 {
        assert_eq!(result, Err("Intel WLAN lost ownership, DMA pages quarantined"));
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
    } else if scenario == 2 {
        assert_eq!((dev.read(GP) & 8, dev.reset), (0, 0));
        assert_eq!(dev.prph[&0x03003440], 1 << 12);
    } else if scenario == 13 {
        assert_eq!(dev.reset, 2);
    } else {
        assert_eq!(dev.hipm, [1024, 1027, 3]);
        assert_eq!(dev.reset, 3);
    }
    if scenario == 18 {
        assert_eq!(dev.prph[&0x03003440], 5);
    }
    assert_eq!(dev.started, !matches!(scenario, 2 | 13 | 15));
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
        revision: 0x351,
    };
    assert_eq!(state.timeout(), "Intel WLAN ALIVE timeout");
    let alive = [148, 0, 0, 0, 1, 0, 0, 128, 0xfe, 0xca, 0, 0];
    assert!(state.consume(alive, 148, || panic!()).unwrap());
    assert!(state.consume(alive, 148, || panic!()).is_err());
    device.csr.insert(GP, 0);
    assert!(state.advance(&mut device).is_err());
    assert!(device.commands.is_empty());
}

#[test]
#[ignore = "uses the pinned QuZ-HR API 77 image in ANYOS_WIFI_DIR"]
fn qu_steps_share_the_cnvi_boot_sequence() {
    let dir = std::path::PathBuf::from(std::env::var_os("ANYOS_WIFI_DIR").unwrap());
    for (family, revision) in [
        (Family::Ax201QuB, 0x331), (Family::Ax201QuC, 0x332), (Family::Ac9560, 0x351),
        (Family::Ac9560QuB, 0x331), (Family::Ac9560QuC, 0x332),
    ] {
        let bytes = std::fs::read(dir.join(family.file().0)).unwrap();
        let parts = verify(family, &bytes).unwrap().sections.unwrap();
        for scenario in 0..=19 {
            let (result, _) = run(&parts, scenario, revision);
            assert_eq!(result.is_ok(), matches!(scenario, 0 | 1 | 9 | 14 | 17..=19), "case {scenario}");
        }
    }
}

#[test]
#[ignore = "uses the pinned QuZ-HR API 77 image in ANYOS_WIFI_DIR"]
fn quz_hr_dqa_boot_and_failure_paths() {
    let dir = std::path::PathBuf::from(std::env::var_os("ANYOS_WIFI_DIR").unwrap());
    let bytes = std::fs::read(dir.join(Family::Ax201.file().0)).unwrap();
    let parts = verify(Family::Ax201, &bytes).unwrap().sections.unwrap();
    for scenario in 0..=19 {
        let (result, sent) = run(&parts, scenario, 0x351);
        if matches!(scenario, 0 | 1 | 9 | 14 | 17..=19) {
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
            if matches!(scenario, 2..=4 | 11) {
                assert!(sent.is_empty())
            }
            if scenario == 8 {
                assert_eq!(result, Err("Intel WLAN INIT_COMPLETE timeout"));
                assert_eq!(sent, [1, 2]);
            }
        }
    }
}

#[test]
fn discrete_ax200_shares_boot_protocol_without_cnvi_power_path() {
    let name = Family::Ax200.file().0;
    let bytes = std::fs::read(format!("sysroot/System/Drivers/wifi/{name}")).unwrap();
    let parts = verify(Family::Ax200, &bytes).unwrap().sections.unwrap();
    for scenario in [0, 3, 5, 6, 8, 10, 11, 16] {
        let (result, sent) = run(&parts, scenario, 0x340);
        assert_eq!(result.is_ok(), scenario == 0, "case {scenario}");
        if scenario == 0 {
            assert_eq!(sent, [1, 2, 3]);
            assert_eq!(result.unwrap().unwrap().channels, 51);
        }
    }
    // The plain boot diagnostic keeps its own notification path.
    let live = Cell::new(0);
    let plain = Context::build(0x340, &parts, |n| {
        live.set(live.get() + 1);
        Some(Run {
            base: 0x140000000 + live.get() as u64 * 32768,
            live: &live,
            data: vec![0; n * 4096],
        })
    });
    assert!(!plain.unwrap().is_station());
}

#[test]
fn discrete_card_reports_itself_in_soc_configuration() {
    let live = Cell::new(0);
    let mut ctx = scanner_context(&live, true);
    ctx.soc = crate::preflight::soc(0x2723);
    let rx = ctx.receiver().unwrap();
    let mut bus = Scanner::default();
    let mut rings = scan::Transport::new(&rx, &ctx, &mut bus).unwrap();
    let info = Info {
        channels: 51,
        tx: 3,
        rx: 3,
        version: 1,
    };
    rings.configure(&mut bus, info).unwrap();
    bus.ack(&rx, 0x9b, &[]);
    rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
    assert_eq!(bus.wire(&rx, 1, 8, 2, 0), [1, 0, 0, 0, 0, 0, 0, 0]);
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
    /// Append another packet to the most recently published buffer.
    fn append(&mut self, rx: &Receiver, id: u8, group: u8, seq: u16, data: &[u8]) {
        let page = rx.buffers[(self.closed - 1) % POSTED];
        let mut offset = 0;
        unsafe {
            while let Some((_, _, next)) = packet(page, offset).unwrap() {
                offset = next;
            }
            let p = page.add(offset);
            p.cast::<u32>().write_unaligned(4 + data.len() as u32);
            p.add(4).write(id);
            p.add(5).write(group);
            p.add(6).cast::<u16>().write_unaligned(seq);
            core::ptr::copy_nonoverlapping(data.as_ptr(), p.add(8), data.len());
        }
        self.finish(page);
    }
    /// The device terminates the packets of a buffer with a marker.
    fn finish(&self, page: *mut u8) {
        unsafe {
            let length = |at: usize| page.add(at).cast::<u32>().read_unaligned() as usize & 0x3fff;
            let mut at = 0;
            loop {
                let next = at + (length(at) + 4).next_multiple_of(64);
                if next > 4096 - 12 {
                    return;
                }
                let status = page.add(next).cast::<u32>().read_unaligned();
                if status == 0x55550000 || status == 0 || status == 0xaaaaaaaa {
                    page.add(next).cast::<u32>().write_unaligned(0x55550000);
                    return;
                }
                at = next;
            }
        }
    }
    fn reply(&mut self, rx: &Receiver, id: u8, group: u8, seq: u16, data: &[u8]) {
        // Tests describe frames with the version 1 descriptor.
        let mut newer = Vec::new();
        let data = if rx.gen3 && id == 0xc1 {
            newer.resize(64, 0);
            newer[..16].copy_from_slice(&data[..16]);
            newer[40..48].copy_from_slice(&data[32..40]);
            newer.extend_from_slice(&data[48..]);
            &newer[..]
        } else {
            data
        };
        let buffer = self.closed % POSTED;
        unsafe {
            let p = rx.buffers[buffer];
            p.cast::<u32>().write_unaligned(4 + data.len() as u32);
            p.add(4).write(id);
            p.add(5).write(group);
            p.add(6).cast::<u16>().write_unaligned(seq);
            core::ptr::copy_nonoverlapping(data.as_ptr(), p.add(8), data.len());
            let end = (8 + data.len()).next_multiple_of(64);
            p.add(end).cast::<u32>().write_unaligned(0x55550000);
            if rx.gen3 {
                let entry = rx.used.add(self.closed % 256 * 32);
                entry.add(4).cast::<u16>().write_volatile(buffer as u16 + 1);
                entry.add(6).write_volatile(0);
            } else {
                rx.used
                    .cast::<u32>()
                    .add(self.closed % 256)
                    .write_volatile(buffer as u32 + 1);
            }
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
            let slots = if rx.gen3 { 128 } else { 32 };
            core::slice::from_raw_parts(rx.commands.add(256 * (index as usize % slots)), 256)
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
    ctx.soc = crate::preflight::soc(0x02f0);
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
    assert_eq!(bus.command(&rx, 0x9b, 8), [1, 0, 0, 0, 0x15, 0, 0, 0]);
    bus.ack(&rx, 0x9b, &[]);
    rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
    assert_eq!(bus.wire(&rx, 1, 8, 2, 0), [4, 0, 0, 0, 0xf4, 1, 0, 0]);
    let sequence = u16::from(bus.write - 1);
    bus.reply(&rx, 1, 2, sequence, &[]);
    rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
    assert!(rings.begin(&mut bus).is_err());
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
fn packed_receive_buffer_delivers_every_packet_once() {
    let live = Cell::new(0);
    let mut ctx = scanner_context(&live, false);
    let rx = ctx.receiver().unwrap();
    let mut bus = Scanner::default();
    let mut rings = scan::Transport::new(&rx, &ctx, &mut bus).unwrap();
    rings.begin(&mut bus).unwrap();
    let mut beacon = [0u8; 48 + 39];
    beacon[0] = 39;
    beacon[12] = 3;
    beacon[32..35].copy_from_slice(&[50, 39, 6]);
    beacon[48] = 0x80;
    beacon[52..58].fill(0xff);
    beacon[84..].copy_from_slice(&[3, 1, 6]);
    // Reply, two beacons and the completion share a single buffer.
    bus.ack(&rx, 13, &[]);
    bus.append(&rx, 0xc1, 0, 0x8000, &beacon);
    bus.append(&rx, 0xc1, 0, 0x8000, &beacon);
    let mut end = [0u8; 16];
    end[6] = 1;
    bus.append(&rx, 15, 0, 0x8000, &end);
    let mut seen = 0;
    rings.pump(&mut bus, |_, _, _| seen += 1).unwrap();
    assert_eq!(seen, 2);
    assert!(!rings.busy());
    // Stale bytes behind the last packet end the walk without an error,
    // while a broken first packet is a fault.
    let mut page = vec![0u8; 4096];
    page[0] = 4;
    page[64..68].copy_from_slice(&0x3fffu32.to_le_bytes());
    unsafe {
        let (_, size, next) = packet(page.as_ptr(), 0).unwrap().unwrap();
        assert_eq!((size, next), (4, 64));
        assert_eq!(packet(page.as_ptr(), 64), Ok(None));
        page[0] = 3;
        assert!(packet(page.as_ptr(), 0).is_err());
        page[..4].copy_from_slice(&0x55550000u32.to_le_bytes());
        assert!(packet(page.as_ptr(), 0).is_err());
        page[..4].copy_from_slice(&4092u32.to_le_bytes());
        assert_eq!(packet(page.as_ptr(), 0).unwrap().unwrap().1, 4092);
        assert_eq!(packet(page.as_ptr(), 4096), Ok(None));
    }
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
fn station_candidate_follows_active_flags_and_confirms_proposed_country() {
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
        // Country name, source and factory bitmap do not matter, only the
        // current channel flags and a known station address do.
        let usable = !matches!(case, 2 | 6 | 7);
        if case == 9 {
            assert_eq!(&bus.command(&rx, 0xc8, 28)[..4], &[0, 0, 0, 0]);
            assert!(!rings.active_candidate(6));
            bus.ack(&rx, 0xc8, &profile);
            rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
        }
        assert_eq!(rings.active_candidate(6), usable);
        assert_eq!((rings.active_candidate(12), rings.active_candidate(36)), (usable, usable));
        for ch in [0, 1, 13, 14, 40, 52, 255] {
            assert!(!rings.active_candidate(ch))
        }
        // A beacon taught the firmware its location. The host confirms
        // exactly that country and applies the returned channels.
        bus.reply(&rx, 0xc9, 0, 0x8000, b"ED\x05\0");
        rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
        assert_eq!(&bus.command(&rx, 0xc8, 28)[..4], b"ED\x05\0");
        profile[40..44].copy_from_slice(&0x101u32.to_le_bytes());
        // A malformed answer must not replace the profile in force.
        let answer: &[u8] = if case == 0 { &profile[..19] } else { &profile };
        bus.ack(&rx, 0xc8, answer);
        let sent = bus.write;
        rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
        assert_eq!(rings.active_candidate(6), case == 0);
        assert!(!rings.busy());
        assert_eq!(bus.write, sent);
    }
}

#[test]
fn radio_without_location_awareness_uses_factory_channels() {
    let live = Cell::new(0);
    let mut ctx = scanner_context(&live, false);
    let mut prefix = [0; 28];
    prefix[8] = 3;
    prefix[24] = 51;
    ctx.quz.as_mut().unwrap().channels =
        scan::Channels::nvm(&prefix, |i| if i == 5 { 0x109 } else { 0x101 });
    let rx = ctx.receiver().unwrap();
    let mut bus = Scanner::default();
    let mut rings = scan::Transport::new(&rx, &ctx, &mut bus).unwrap();
    rings.station(Some([2, 0, 0, 0, 0, 1]));
    rings.begin(&mut bus).unwrap();
    bus.ack(&rx, 13, &[]);
    let mut end = [0u8; 16];
    end[6] = 1;
    bus.reply(&rx, 15, 0, 0x8000, &end);
    rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
    assert!(rings.active_candidate(6) && !rings.active_candidate(5));
}

#[test]
fn only_clean_stops_are_restarted() {
    assert!(restartable("Intel WLAN TX timeout"));
    assert!(restartable("Intel WLAN firmware fault or blocked during scan"));
    for fatal in [
        scan::LOST,
        "Intel WLAN lost ownership, DMA pages quarantined",
        "Intel WLAN DMA stop unconfirmed, pages quarantined",
        "Intel WLAN thermal shutdown",
    ] {
        assert!(!restartable(fatal));
    }
}

fn board() -> client::Board {
    let mut raw = [42u8; 95];
    raw[22] = 2;
    raw[23..].iter_mut().enumerate().for_each(|(i, b)| *b = i as u8);
    client::Board::from_acpi(&raw)
}

#[test]
fn station_setup_binds_exact_fresh_bss_after_acknowledged_power_phy_and_mac() {
    run_station(&[130], &[], 0, 0..24);
}

/// Releases one more receive buffer whenever the host rings a doorbell.
struct Gen3Device {
    csr: BTreeMap<u32, u32>,
    status: *mut u8,
    closed: u8,
    rings: Vec<u32>,
    limit: u8,
}
impl Bus for Gen3Device {
    fn read(&self, reg: u32) -> u32 {
        *self.csr.get(&reg).unwrap_or(&0)
    }
    fn write(&mut self, reg: u32, mut val: u32) {
        match reg {
            GP => val |= CLOCK,
            0x44c if self.read(0x444) == 0x03d05c44 => {
                self.csr.insert(INTA, 1);
            }
            0x44c if self.read(0x444) == 0x03d05c00 => assert_eq!(val, 1 << 24),
            0x44c | 0x1c80 | 0x460 => {
                self.rings.push(reg);
                // The second command is answered by its reply and, without
                // another doorbell, by INIT_COMPLETE.
                let packets = if reg == 0x460 && val == 2 { 2 } else { 1 };
                self.closed = (self.closed + packets).min(self.limit);
                unsafe { self.status.write_volatile(self.closed) }
            }
            RESET if val & 0x200 != 0 => val |= 0x100,
            0x450.. | 0xd4 if reg != MASK => panic!("unexpected register {reg:x}"),
            _ => {}
        }
        self.csr.insert(reg, val);
    }
    fn delay(&self, _: u64) {}
    fn master(&mut self, _: bool) -> bool {
        true
    }
}

#[test]
#[ignore = "requires Intel images and PNVM staged by the image build"]
fn gen3_continues_from_platform_data_to_nvm() {
    let dir = std::path::PathBuf::from(std::env::var_os("ANYOS_WIFI_DIR").unwrap());
    for (device, subsystem, revision) in [
        (0x2725, 0x00208086, 0x420),
        (0x51f0, 0x00908086, 0x370),
        (0x7f70, 0x16718086, 0x370),
        (0x7f70, 0x16728086, 0x370),
        (0x51f0, 0x00748086, 0x370),
        (0x51f0, 0x00348086, 0x370),
        (0x51f0, 0x02448086, 0x370),
    ] {
        let radio = match subsystem {
            0x00748086 => 0x10a100,
            0x00348086 => 0x105100,
            0x02448086 => 0x10c100,
            _ => 0x10d000,
        };
        let plain = radio != 0x10d000;
        let mut pci = crate::config(device);
        pci[11] = subsystem;
        let card = crate::preflight::loader_candidate(device, |a| pci[a as usize / 4]).unwrap();
        let family =
            crate::preflight::identify(card, |at| match at {
                0x28 => revision,
                _ => radio,
            })
                .unwrap();
        let image = std::fs::read(dir.join(family.file().0)).unwrap();
        // Without platform data only an empty SKU is acceptable.
        let pnvm = match crate::gen3::filename(family) {
            Ok(name) => std::fs::read(dir.join(name)).unwrap(),
            Err(_) => vec![],
        };
        assert_eq!(pnvm.is_empty(), plain);
        let parts = verify(family, &image).unwrap().sections.unwrap();
        let extra = Some((crate::gen3::loader(&image).unwrap(), &pnvm[..]));
        // 0 regular, 1 unprogrammed SKU needs no platform data,
        // 2 unknown SKU, 3 repeated PNVM reply, 4 missing NVM reply
        for case in if plain { 1..3 } else { 0..5 } {
            let live = Cell::new(0);
            let mut c = Context::stage_mode(revision, &parts, extra, Mode::Scan, |n| {
                let base = 0x140000000 + live.get() as u64 * 65536;
                live.set(live.get() + 1);
                Some(Run {
                    base,
                    live: &live,
                    data: vec![0; n * 4096],
                })
            })
            .unwrap();
            c.soc = crate::preflight::soc(device);
            assert!(c.is_station());
            assert_eq!(c.blocks(), live.get());
            let mut replies = vec![
                [148u8, 0, 0, 0, 1, 0, 0, 128, 0xfe, 0xca, 0, 0],
                [8, 0, 0, 0, 0xfe, 12, 0, 128, 0, 0, 0, 0],
                [4, 0, 0, 0, 3, 2, 0, 0, 0, 0, 0, 0],
                [4, 0, 0, 0, 0, 12, 1, 0, 0, 0, 0, 0],
                [4, 0, 0, 0, 4, 0, 0, 128, 0, 0, 0, 0],
                [216, 1, 0, 0, 2, 12, 2, 0, 0, 0, 0, 0],
            ];
            match case {
                1 => drop(replies.remove(1)),
                3 => replies[2] = replies[1],
                _ => {}
            }
            for (i, header) in replies.iter().enumerate() {
                c.pins[USED].data[i * 32 + 4] = i as u8 + 1;
                c.pins[DATA + i].data[..12].copy_from_slice(header);
            }
            if case != 1 {
                let sku = pnvm.get(8..20).unwrap_or(&[7; 12]);
                c.pins[DATA].data[124..136].copy_from_slice(sku);
            }
            if case == 2 {
                c.pins[DATA].data[125] ^= 1;
            }
            let nvm = &mut c.pins[DATA + replies.len() - 1].data;
            for (i, val) in [(12, 1), (16, 3), (20, 3), (24, 3), (32, 51)] {
                nvm[i] = val
            }
            let mut dev = Gen3Device {
                csr: BTreeMap::from([(GP, RF_ON), (0x28, revision)]),
                status: c.pins[STATUS].data.as_mut_ptr(),
                closed: 0,
                rings: vec![],
                limit: replies.len() as u8 - u8::from(case == 4),
            };
            let result = diagnose(&mut dev, c);
            assert_eq!(live.get(), 0);
            let commands = [0x460; 3];
            match case {
                0 => assert_eq!(dev.rings, [&[0x1c80, 0x44c][..], &commands].concat()),
                1 => assert_eq!(dev.rings, [&[0x1c80][..], &commands].concat()),
                2 => assert_eq!(dev.rings, [0x1c80]),
                3 => assert_eq!(dev.rings, [0x1c80, 0x44c, 0x460]),
                _ => assert_eq!(dev.rings.len(), 5),
            }
            match case {
                0 | 1 => assert_eq!(result.unwrap().unwrap().channels, 51),
                2 => assert_eq!(result, Err("Intel PNVM SKU unavailable")),
                3 => assert_eq!(result, Err("Intel WLAN unexpected PNVM completion")),
                _ => assert_eq!(result, Err("Intel WLAN NVM_GET_INFO timeout")),
            }
        }
    }
}

#[test]
fn station_uses_bss_basic_rate_in_tx_v9() {
    run_station(&[0x8c, 18, 0x98, 36, 0xb0], &[], 0x100, 0..1);
    run_station(&[12, 18, 0x98, 36], &[], 0x102, 0..1);
    run_station(&[2, 4, 11, 0x96], &[0x8c], 0x100, 0..1);
    run_station(&[2, 0x84, 11, 22], &[], 1, 0..1);
}

fn run_station(rates: &[u8], extended: &[u8], expected: u32, cases: core::ops::Range<usize>) {
    run_station_on(0x351, None, 6, rates, extended, expected, cases, 8)
}

#[test]
fn jf_station_sends_three_regional_profiles() {
    run_station_on(0x351, None, 6, &[130], &[], 0, 0..24, 3);
    run_station_on(0x331, None, 36, &[0x8c, 18, 0x98, 36, 0xb0], &[], 0x100, 0..1, 3);
}

#[test]
#[ignore = "requires Intel images and PNVM staged by the image build"]
fn gen3_station_uses_newer_descriptors_and_commands() {
    let dir = std::path::PathBuf::from(std::env::var_os("ANYOS_WIFI_DIR").unwrap());
    for (family, revision) in
        [(Family::Ax210, 0x420), (Family::Ax211, 0x370), (Family::Ax201So, 0x370),
            (Family::Ac9560So, 0x370)]
    {
        let regions = family.regions();
        let image = std::fs::read(dir.join(family.file().0)).unwrap();
        let pnvm = match crate::gen3::filename(family) {
            Ok(name) => std::fs::read(dir.join(name)).unwrap(),
            Err(_) => vec![],
        };
        let extra = Some((crate::gen3::loader(&image).unwrap(), &pnvm[..]));
        run_station_on(revision, extra, 6, &[130], &[], 0, 0..24, regions);
        run_station_on(revision, extra, 36, &[0x8c, 18, 0x98, 36, 0xb0], &[], 0x100, 0..1, regions);
    }
}

fn run_station_on(
    revision: u32,
    extra: Option<(&[u8], &[u8])>,
    channel: u8,
    rates: &[u8],
    extended: &[u8],
    expected: u32,
    cases: core::ops::Range<usize>,
    regions: usize,
) {
    let gen3 = extra.is_some();
    // The power tables of HR radios keep the format of the AX201.
    let six = extra.is_some_and(|(_, pnvm)| !pnvm.is_empty());
    let five = channel > 14;
    use libwifi::WifiSecurity;
    for case in cases {
        let live = Cell::new(0);
        let parts = Sections {
            lmac: vec![&[1; 4]],
            umac: vec![&[2; 4]],
            paging: vec![&[3; 4]],
        };
        let mut ctx = Context::stage_mode(revision, &parts, extra, Mode::Client, |n| {
            let base = 0x140000000 + live.get() as u64 * 65536;
            live.set(live.get() + 1);
            Some(Run {
                base,
                live: &live,
                data: vec![0xaa; n * 4096],
            })
        })
        .unwrap();
        ctx.regions = regions;
        let mut prefix = [0; 28];
        prefix[8] = 3;
        prefix[20] = 1;
        prefix[24] = 51;
        ctx.quz.as_mut().unwrap().channels = scan::Channels::nvm(&prefix, |_| 0x109);
        let rx = ctx.receiver().unwrap();
        let staged = ctx.pins[DATA + POSTED + 5].data.as_ptr();
        let rate = |slot: usize| unsafe {
            staged.add(slot * 2048 + 64).cast::<u32>().read_unaligned()
        };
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
        let flags = 20 + 4 * if five { 14 } else { 5 };
        profile[flags..flags + 4].copy_from_slice(&0x109u32.to_le_bytes());
        bus.ack(&rx, 0xc8, &profile);
        rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
        bus.ack(&rx, 13, &[]);
        let mut mpdu = vec![0u8; 48 + 36];
        mpdu[12] = 3;
        mpdu[34] = channel;
        mpdu[36..40].copy_from_slice(&(u32::MAX - 1000).to_le_bytes());
        mpdu[48] = 0x80;
        mpdu[52..58].fill(255);
        mpdu[58..64].copy_from_slice(&peer);
        mpdu[64..70].copy_from_slice(&peer);
        mpdu[80] = 100;
        mpdu[82] = if case == 1 { 17 } else { 1 };
        mpdu.extend_from_slice(&[0, 2, b'a', b'p', 1, rates.len() as u8]);
        mpdu.extend_from_slice(rates);
        mpdu.extend_from_slice(&[3, 1, channel, 5, 4, 1, 2, 0, 0]);
        if !extended.is_empty() {
            mpdu.extend_from_slice(&[50, extended.len() as u8]);
            mpdu.extend_from_slice(extended);
        }
        if rates == [130] {
            for invalid in [2, 0xff] {
                let mut bad = mpdu[48..].to_vec();
                bad[42] = invalid;
                assert!(client::Target::parse(&bad, channel, 0).is_none());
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
            tx: u32::from(case != 2),
            rx: 3,
            channels: 51,
        };
        assert_eq!(rings.advertisement().unwrap().ssid, Some(b"ap".as_slice()));
        assert!(!rings.selected_profile(peer, channel, b"ap", WifiSecurity::Wpa2Personal));
        let result = rings.prepare_station(
            &mut bus,
            info,
            if case == 19 {
                Default::default()
            } else {
                board()
            },
            peer,
            channel,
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
            (0x9f, if six { 112 } else { 44 }, 1, 0),
            (5, if six { 104 } else { 8 + 8 * regions }, 4, 0),
            (8, 32, 1, 0),
            (8, 32, 5, 2),
            (0x28, 148, 1, 0),
            (0x2b, 28, 1, 0),
            (0x18, 48, 1, 0),
            (4, 20, 4, 0),
            (0xa9, 40, 1, 0),
            (0x0f, 28, 5, 0),
            (0x17, 36, 5, 0),
            (0x17, 36, 5, 0),
            (5, 24, 3, 0),
        ]
        .into_iter()
        .enumerate()
        {
            // A platform without WRDS sends no power commands at all.
            if case == 19 && matches!(i, 1 | 2) {
                continue;
            }
            let bytes = bus.wire(&rx, cmd, n, group, version);
            match i {
                0 => assert_eq!(bytes, [1, 0, 0, 0]),
                1 => {
                    assert_eq!(bytes[0], 2);
                    let bands = if six { 22 } else { 10 };
                    assert_eq!(&bytes[16..16 + 2 * bands], &[42, 0].repeat(bands));
                    assert!(bytes[16 + 2 * bands..].iter().all(|&b| b == 0));
                }
                2 => {
                    assert_eq!(&bytes[..12], &[0, 0, 0, 0, 0, 0, 1, 2, 3, 0, 4, 5]);
                    if six {
                        assert_eq!(&bytes[12..16], &[6, 0, 7, 8]);
                        assert_eq!(&bytes[96..], &[69, 0, 70, 71, 1, 0, 0, 0]);
                    } else {
                        assert_eq!(&bytes[12..16], &[9, 0, 10, 11]);
                        // Last profile, then the South Korea selector
                        let last = 9 * regions as u8 - 6;
                        assert_eq!(
                            &bytes[8 * regions..],
                            &[last, 0, last + 1, last + 2, 1, 0, 0, 0]
                        );
                    }
                }
                3 => assert_eq!(&bytes[8..13], &[channel, 0, 0, 0, u8::from(!five)]),
                4 => assert_eq!(&bytes[4..6], &[6, 40]),
                5 => {
                    assert_eq!(&bytes[16..22], &local);
                    assert_eq!(&bytes[24..30], &peer);
                    assert_eq!(bytes[116], 100);
                    assert_eq!(bytes[124], 200)
                }
                6 => assert_eq!(&bytes[12..20], &[255; 8]),
                7 => assert_eq!(&bytes[8..14], &peer),
                8 => assert_eq!(bytes, [0; 20]),
                9 => assert_eq!(&bytes[4..8], &[0, 0, 25, 0]),
                10 => {
                    assert_eq!(&bytes[..10], &[0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
                    let all = u16::from_le_bytes([bytes[10], bytes[11]]);
                    if rates == [130] {
                        assert_eq!(all, 1);
                    }
                    // No CCK rate is ever offered in 5 GHz.
                    assert!(all != 0 && (!five || all & 15 == 0) && bytes[12..].iter().all(|&b| b == 0));
                }
                11 | 12 => {
                    let management = i == 11;
                    assert_eq!(&bytes[..8], &[0, 0, 0, 0, 1, 0, 0, 0]);
                    assert_eq!(bytes[8], if management { 15 } else { 0 });
                    let small = if gen3 { 4 } else { 1 };
                    assert_eq!(bytes[16], if management { small } else { 5 });
                    assert_eq!(&bytes[9..16], &[0; 7]);
                }
                13 => {
                    assert_eq!(bytes[..16], [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 110, 3, 0, 0])
                }
                _ => unreachable!(),
            }
            // The regional reply only names the profile in use.
            let rejected = match case {
                4 | 5 => i == case - 4,
                6..=10 => i == case - 3,
                _ => false,
            };
            let err = rejected || case == 11 && i == 4;
            let status = if rejected {
                2
            } else {
                u8::from(matches!(i, 2 | 7))
            };
            let index = bus.write;
            let response = if matches!(i, 11 | 12) {
                // Start right before the write pointer wraps.
                vec![i as u8 - 3, 0, 1, 0, 255, if gen3 { 255 } else { 0 }, 0, 0]
            } else {
                vec![status, 0, 0, 0]
            };
            bus.reply(
                &rx,
                cmd,
                if case == 11 && i == 4 { 1 } else { group },
                u16::from(index - 1),
                &response,
            );
            // A country hint during setup waits until the link is settled.
            if case == 12 && i == 5 {
                bus.reply(&rx, 0xc9, 0, 0x8000, b"ED\x05\0")
            }
            let pumped = rings.pump(&mut bus, |_, _, _| panic!());
            if err {
                assert!(pumped.is_err());
                assert_eq!(index, bus.write);
                break;
            }
            pumped.unwrap();
        }
        if case == 0 || case >= 12 {
            // Nothing may be sent before the radio dwells on the channel.
            assert!(rings.busy());
            assert!(rings.transmit(&mut bus, &[0xb0; 30]).is_err());
            let mut event = [0u8; 16];
            event[4] = u8::from(case != 20);
            event[8] = 1;
            bus.reply(&rx, 0xfb, 3, 0x8000, &event);
            let opened = rings.pump(&mut bus, |_, _, _| panic!());
            if case == 20 {
                assert_eq!(opened, Err("Intel WLAN no airtime for association"));
                continue;
            }
            opened.unwrap();
            assert_eq!(rings.link_lost(), None);
            assert!(!rings.busy());
            if case == 21 {
                event[8] = 0;
                bus.reply(&rx, 0xfb, 3, 0x8000, &event);
                rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
                assert_eq!(
                    rings.link_lost(),
                    Some("Intel WLAN association window expired")
                );
                continue;
            }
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
                    channel,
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
            // Management keeps the lowest basic rate on one antenna.
            assert_eq!(rate(31), expected | (1 << 14));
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
            if case == 22 {
                ack[40] = 0x83
            }
            bus.reply(&rx, 0x1c, 0, 0x8000, &ack);
            let result = rings.pump(&mut bus, |_, _, _| panic!());
            if matches!(case, 16 | 17) {
                assert!(result.is_err());
                continue;
            }
            result.unwrap();
            // A frame lost on the air leaves the queue usable for a retry.
            assert_eq!(rings.delivered(), if case == 22 { [1, 0] } else { [0, 1] });
            assert_eq!(rings.delivered(), [0, 0]);
            if case == 22 {
                rings.transmit(&mut bus, &auth).unwrap();
                assert_eq!(bus.txwrite, Some((8 << 16) | 1));
                ack[40] = 1;
                ack[44] = 1;
                bus.reply(&rx, 0x1c, 0, 0x8000, &ack);
                rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
                assert_eq!(rings.delivered(), [0, 1]);
                continue;
            }
            ack[40] = 1;
            let mut response = [0u8; 48 + 30];
            response[0] = 30;
            response[12] = 3;
            response[34] = channel;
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
            if case == 12 {
                // The hint from setup is confirmed now, in order.
                assert_eq!(&bus.command(&rx, 0xc8, 28)[..3], b"ED\x05");
                bus.ack(&rx, 0xc8, &profile);
                rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
            }
            assert!(rings.transmit(&mut bus, &auth).is_err());
            // The window closes once the MAC is associated. Later hints from
            // beacons are ignored, and short beacon gaps are tolerated.
            let sent = bus.write;
            let mut event = [0u8; 16];
            event[4] = 1;
            bus.reply(&rx, 0xfb, 3, 0x8000, &event);
            bus.reply(&rx, 0xc9, 0, 0x8000, b"SU\x05\0");
            let mut gap = [0u8; 20];
            gap[8] = 16;
            bus.reply(&rx, 0xa2, 0, 0x8000, &gap);
            rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
            assert_eq!(rings.link_lost(), None);
            assert_eq!(bus.write, sent);
            if case == 23 {
                gap[8] = 17;
                bus.reply(&rx, 0xa2, 0, 0x8000, &gap);
                rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
                assert_eq!(rings.link_lost(), Some("Intel WLAN beacons lost"));
                continue;
            }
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
                let index = if gen3 { i } else { i & 255 };
                assert_eq!(bus.txwrite, Some((9 << 16) | index));
                ack[36] = 9;
                ack[44..46].copy_from_slice(&(index as u16).to_le_bytes());
                bus.reply(&rx, 0x1c, 1, 0x8000, &ack);
                rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
            }
            // Several data frames may be on their way, but never management
            // next to them, and completions have to arrive in order.
            assert!(rings.room());
            for _ in 0..32 {
                assert!(rings.room());
                rings.transmit(&mut bus, &data).unwrap();
            }
            assert!(!rings.room() && rings.busy() && !rings.commanding());
            assert!(rings.transmit(&mut bus, &data).is_err());
            let _ = rings.delivered();
            for i in 300..332u32 {
                let index = if gen3 { i } else { i & 255 };
                ack[44..46].copy_from_slice(&(index as u16).to_le_bytes());
                ack[40] = if i == 310 { 0x83 } else { 1 };
                bus.reply(&rx, 0x1c, 1, 0x8000, &ack);
            }
            rings.pump(&mut bus, |_, _, _| panic!()).unwrap();
            assert_eq!(rings.delivered(), [1, 31]);
            assert!(!rings.busy());
            let mut down = [0u8; 112];
            down[0] = 64;
            down[12] = 3;
            down[34] = channel;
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
                Err("Intel WLAN thermal shutdown")
            );
            drop(rings);
            drop(rx);
            let pins = &ctx.pins[DATA + POSTED + 1..];
            // Dwords before AX210, bytes from there on.
            assert_eq!(&pins[3].data[..2], &[if gen3 { 64 } else { 16 }, 0]);
            let header = if gen3 { 32 } else { 24 };
            assert_eq!(pins[1].data[12], header + 4);
            let stage = &pins[4].data[331 % 32 * 2048..];
            assert_eq!(stage[if gen3 { 9 } else { 7 }], 12);
            // The firmware picks the rate, the host has encrypted.
            assert_eq!(stage[if gen3 { 6 } else { 8 }], 2);
            assert_eq!(&stage[64..68], &[0; 4]);
            let mac = 64 + usize::from(header) - 20;
            assert_eq!(&stage[mac..mac + 24], &data[..24]);
            assert_eq!(&stage[128..168], &data[24..]);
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
    let f = scan::downlink(scan::V1, &mut copy).unwrap();
    assert_eq!(f.len(), 58);
    assert_eq!(f[26..], [0x12; 32]);
    // Unknown cipher with the key bit set, still encrypted
    let mut marked = bytes;
    marked[12..14].copy_from_slice(&0x71bu16.to_le_bytes());
    assert_eq!(scan::downlink(scan::V1, &mut marked).unwrap()[26..], [0x12; 32]);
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
        assert!(scan::downlink(scan::V1, &mut bad).is_none());
    }
}
