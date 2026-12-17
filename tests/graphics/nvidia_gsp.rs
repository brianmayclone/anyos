//! Optional format validation against original firmware. No PCI or MMIO.
extern crate alloc;
#[path = "../../drivers/gpu/nvidia/gsp.rs"]
mod gsp;
use gsp::{inspect, Error, File, PAGE};
use std::cell::Cell;

struct Source {
    bytes: Vec<u8>,
    read: Cell<usize>,
}
impl Source {
    fn open(name: &str) -> Self {
        let path = std::path::PathBuf::from(std::env::var_os("NV_FIRMWARE").unwrap())
            .join(format!("{name}-570.144.bin"));
        Self {
            bytes: std::fs::read(path).unwrap(),
            read: Cell::new(0),
        }
    }
}
impl File for Source {
    fn size(&self) -> usize {
        self.bytes.len()
    }
    fn read_at(&self, offset: usize, dst: &mut [u8]) -> Result<(), Error> {
        assert!(dst.len() <= 65536);
        let end = offset.checked_add(dst.len()).ok_or(Error::Read)?;
        dst.copy_from_slice(self.bytes.get(offset..end).ok_or(Error::Read)?);
        self.read.set(self.read.get() + dst.len());
        Ok(())
    }
}

#[test]
#[ignore = "needs local GB20x firmware files, see nvidia.md"]
fn r570_envelopes_and_dma_pages() {
    let mut fmc = Source::open("fmc");
    let mut boot = Source::open("bootloader");
    let mut rm = Source::open("gsp");
    let b = inspect(&fmc, &boot, &rm).unwrap();
    assert!(rm.read.get() < 2048);
    assert_eq!(b.fmc.image.len, 199240);
    assert_eq!(&b.fmc.hash, fmc.bytes[0x150..0x180].as_ref());
    assert_eq!(&b.fmc.signature, fmc.bytes[0x180..0x1e0].as_ref());
    assert_eq!(&b.fmc.public_key, fmc.bytes[0x1e0..0x241].as_ref());
    assert_eq!(b.boot.image.len, 200704);
    assert_eq!(b.boot.manifest.offset, 0);
    assert_eq!(b.boot.data.offset, 2560);
    assert_eq!(b.boot.code.offset, 45568);
    assert_eq!(b.signature.offset, 0x3c9906c);
    assert_eq!(b.image.len, 63541248);
    let mut staged = vec![0; b.image.len];
    b.image.copy(&rm, &mut staged).unwrap();
    assert_eq!(staged, rm.bytes[0x40..0x3c99040]);
    let data: Vec<_> = (0..b.image.len / PAGE)
        .map(|p| 0x100000000 + p as u64 * 8192)
        .collect();
    let mut addr: Vec<_> = (0..b.table_pages())
        .map(|p| 0x300000000 + p as u64 * 0x3000)
        .collect();
    assert_eq!((data.len(), addr.len()), (15513, 33));
    let mut tables = vec![[u64::MAX; 512]; addr.len()];
    let root = b.radix3(&data, &addr, &mut tables).unwrap();
    assert_eq!(root, addr[0]);
    let boot_args = gsp::ColdBoot {
        radix_root: root,
        bootloader: 0x400000000,
        rm_signature: 0x400100000,
        metadata: 0x400200000,
        libos_args: 0x400300000,
        firmware_heap_bytes: 170 << 20,
    };
    let args = b.cold_boot(boot_args).unwrap();
    assert_eq!(&args.wpr[16..24], &root.to_le_bytes());
    assert_eq!(&args.wpr[48..56], &45568u64.to_le_bytes());
    assert_eq!(&args.wpr[72..80], &boot_args.rm_signature.to_le_bytes());
    assert_eq!(&args.wpr[244..248], &0x1820000u32.to_le_bytes());
    assert_eq!(&args.wpr[248..], &[0; 8]);
    assert_eq!(&args.params[16..24], &boot_args.metadata.to_le_bytes());
    assert_eq!(&args.params[48..56], &boot_args.libos_args.to_le_bytes());
    assert_eq!(args.reserved_bytes, 28 << 20);
    assert_eq!(
        b.cold_boot(gsp::ColdBoot {
            metadata: root,
            ..boot_args
        })
        .err(),
        Some(Error::Dma)
    );
    assert_eq!(tables[0][0], addr[1]);
    assert_eq!(tables[0][1], 0);
    for (i, &dma) in data.iter().enumerate() {
        assert_eq!(tables[1][i / 512], addr[2 + i / 512]);
        assert_eq!(tables[2 + i / 512][i % 512], dma);
    }
    assert!(tables[32][15513 % 512..].iter().all(|&x| x == 0));
    assert!(tables[1][31..].iter().all(|&x| x == 0));
    assert_eq!(b.radix3(&data[1..], &addr, &mut tables), Err(Error::Dma));
    addr[2] = data[500];
    assert_eq!(b.radix3(&data, &addr, &mut tables), Err(Error::Dma));
    addr[2] += 1;
    assert_eq!(b.radix3(&data, &addr, &mut tables), Err(Error::Dma));
    rm.bytes[0x3c99064] ^= 1;
    assert_eq!(inspect(&fmc, &boot, &rm).err(), Some(Error::Version));
    rm.bytes[0x3c99064] ^= 1;
    boot.bytes[72..76].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(inspect(&fmc, &boot, &rm).err(), Some(Error::Descriptor));
    boot.bytes[72..76].copy_from_slice(&45568u32.to_le_bytes());
    fmc.bytes[0x8000] ^= 1;
    assert_eq!(inspect(&fmc, &boot, &rm).err(), Some(Error::Checksum));
    rm.bytes[40..48].copy_from_slice(&u64::MAX.to_le_bytes());
    assert_eq!(inspect(&fmc, &boot, &rm).err(), Some(Error::Range));
}

#[path = "../../drivers/gpu/nvidia/fsp.rs"]
mod fsp;
#[allow(dead_code)]
#[path = "../../drivers/gpu/nvidia/encode.rs"]
mod nvenc;
use nvenc::rpc;
#[path = "../../drivers/gpu/nvidia/stage.rs"]
mod stage;

#[derive(Default)]
struct Port {
    boot: u32,
    waits: usize,
    tx: [u32; 2],
    rx: [u32; 2],
    control: u32,
    words: Vec<u32>,
    result: Vec<u32>,
    writes: Vec<(usize, u32)>,
    stuck: bool,
}

impl Port {
    fn ready() -> Self {
        Self {
            boot: 255,
            result: vec![0xc0000000, 0x1510de7e, 0x1234, 0x16, 0, 1],
            ..Self::default()
        }
    }
}
impl fsp::Registers for Port {
    fn wait_ms(&mut self) {
        self.waits += 1;
    }
    fn read(&mut self, r: usize) -> u32 {
        match r {
            fsp::BOOT => self.boot,
            fsp::CMD_HEAD => self.tx[0],
            fsp::CMD_TAIL => self.tx[1],
            fsp::MSG_HEAD => self.rx[0],
            fsp::MSG_TAIL => self.rx[1],
            fsp::EMEMC => self.control,
            fsp::EMEMD => {
                assert_eq!(self.control >> 24, 2);
                let idx = (self.control & 0xffff) as usize / 4;
                self.control += 4;
                self.result[idx]
            }
            _ => panic!(),
        }
    }
    fn write(&mut self, r: usize, v: u32) {
        self.writes.push((r, v));
        match r {
            fsp::EMEMC => self.control = v,
            fsp::EMEMD => {
                assert_eq!(self.control >> 24, 1);
                self.words.push(v);
                if !self.stuck {
                    self.control += 4;
                }
            }
            fsp::CMD_TAIL => self.tx[1] = v,
            fsp::CMD_HEAD => {
                assert_eq!((v, self.tx[1]), (0, 8));
                self.tx = [0, 0];
                if !self.result.is_empty() {
                    self.rx = [0, self.result.len() as u32 * 4 - 4];
                }
            }
            fsp::MSG_HEAD => self.rx[0] = v,
            fsp::MSG_TAIL => self.rx[1] = v,
            _ => panic!(),
        }
    }
}

#[test]
fn gb202_clock_capability_query_has_no_clock_or_dma_command() {
    for (code, expected) in [
        (0, Ok(true)),
        (0xa0, Ok(false)),
        (0x42, Err(fsp::Error::Rejected(0x42))),
    ] {
        let mut io = Port::ready();
        io.result[4] = code;
        if code != 0 {
            io.result.pop();
        }
        fsp::wait_secure_boot(&mut io).unwrap();
        assert_eq!(fsp::query_clock_capability(&mut io), expected);
        assert_eq!(io.words, [0xc0000000, 0x1610de7e, 0x20]);
        assert_eq!(
            io.writes,
            [
                (0x8f2ac0, 0x1000000),
                (0x8f2ac4, 0xc0000000),
                (0x8f2ac4, 0x1610de7e),
                (0x8f2ac4, 0x20),
                (0x8f2c04, 8),
                (0x8f2c00, 0),
                (0x8f2ac0, 0x2000000),
                (0x8f2c84, 0),
                (0x8f2c80, 0),
                (0x8f2ac0, 0)
            ]
        );
    }
}
#[test]
fn secure_boot_unavailable_or_occupied_never_writes() {
    for boot in [0, 0x1ff, u32::MAX, 0xbadf4100] {
        let mut io = Port {
            boot,
            ..Port::default()
        };
        assert!(fsp::wait_secure_boot(&mut io).is_err());
        assert!(fsp::query_clock_capability(&mut io).is_err());
        assert!(io.waits <= 5000 && io.writes.is_empty());
    }
    for i in 0..5 {
        let mut io = Port::ready();
        match i {
            0 => io.tx[1] = 8,
            1 => io.rx[1] = 16,
            2 => io.rx[0] = 1024,
            3 => io.tx[0] = 3,
            _ => io.control = u32::MAX,
        }
        assert!(fsp::query_clock_capability(&mut io).is_err());
        assert!(io.writes.is_empty());
    }
}
#[test]
fn fsp_malformed_or_late_replies_are_not_acknowledged() {
    for i in 0..6 {
        let mut io = Port::ready();
        match i {
            0 => io.result[0] = 0,
            1 => io.result[1] = 0x1510df7e,
            2 => io.result[3] = 0x14,
            3 => io.result.clear(),
            4 => io.result.truncate(4),
            _ => io.stuck = true,
        }
        assert!(fsp::query_clock_capability(&mut io).is_err());
        assert!(!io
            .writes
            .iter()
            .any(|&(r, _)| matches!(r, fsp::MSG_HEAD | fsp::MSG_TAIL)));
        if i == 3 {
            assert_eq!(io.waits, 1000);
        }
        if i == 5 {
            assert!(!io.writes.iter().any(|&(r, _)| r == fsp::CMD_HEAD));
        }
    }
}

thread_local! {
    static ALLOCATIONS:Cell<usize>=const{Cell::new(0)};
    static FAIL_AFTER:Cell<usize>=const{Cell::new(usize::MAX)};
    static ALIAS_AT:Cell<usize>=const{Cell::new(usize::MAX)};
    static LIVE:Cell<usize>=const{Cell::new(0)};
}

struct Run {
    base: u64,
    bytes: Vec<u8>,
}
impl Drop for Run {
    fn drop(&mut self) {
        LIVE.set(LIVE.get() - 1);
    }
}
impl stage::Memory for Run {
    fn new(count: usize) -> Option<Self> {
        let id = ALLOCATIONS.get();
        ALLOCATIONS.set(id + 1);
        if id == FAIL_AFTER.get() {
            return None;
        }
        LIVE.set(LIVE.get() + 1);
        let id = if id == ALIAS_AT.get() { 0 } else { id };
        Some(Self {
            base: 0x100000000 + (id as u64) * 0x100000,
            bytes: vec![0xa5; count * 4096],
        })
    }
    fn addr(&self) -> u64 {
        self.base
    }
    fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}

#[test]
#[ignore = "reads official local firmware with NV_FIRMWARE"]
fn complete_r570_staging_copies_all_firmware_and_releases_every_run() {
    let fmc = Source::open("fmc");
    let boot = Source::open("bootloader");
    let rm = Source::open("gsp");
    let b = inspect(&fmc, &boot, &rm).unwrap();
    let prepare = || stage::Stage::<Run>::prepare(&b, &fmc, &boot, &rm, 32768);
    let mut s = prepare().unwrap();
    assert_eq!(s.pages(), 15826);
    assert!(s.minimum_fb_bytes < 256 << 20);
    assert_eq!(u64_at(&s.wpr.bytes, 128), 135 << 20);
    assert_eq!(s.image.len(), 970);
    let mut off = b.image.offset;
    let mut idx = 0;
    for run in &s.image {
        let end = off + run.bytes.len();
        assert_eq!(&run.bytes, &rm.bytes[off..end]);
        off = end;
        for i in 0..run.bytes.len() / 4096 {
            assert_eq!(
                u64_at(&s.radix.bytes, 8192 + idx * 8),
                run.base + (i * 4096) as u64
            );
            idx += 1;
        }
    }
    assert_eq!(idx, 15513);
    assert_eq!(off, b.image.offset + b.image.len);
    assert_eq!(u64_at(&s.radix.bytes, 0), s.radix.base + 4096);
    assert_eq!(u64_at(&s.radix.bytes, 4096), s.radix.base + 8192);
    assert_eq!(
        &s.fmc.bytes[..b.fmc.image.len],
        &fmc.bytes[b.fmc.image.offset..]
    );
    assert!(s.fmc.bytes[b.fmc.image.len..].iter().all(|&b| b == 0));
    assert_eq!(
        &s.boot.bytes,
        &boot.bytes[b.boot.image.offset..b.boot.image.offset + b.boot.image.len]
    );
    assert_eq!(
        &s.signature.bytes,
        &rm.bytes[b.signature.offset..b.signature.offset + PAGE]
    );
    assert_eq!(u64_at(&s.wpr.bytes, 16), s.radix.base);
    assert_eq!(u64_at(&s.wpr.bytes, 248), 0);
    assert_eq!(u64_at(&s.fmc_args.bytes, 16), s.wpr.base);
    assert_eq!(u64_at(&s.fmc_args.bytes, 48), s.libos.base);
    assert_eq!(u64_at(&s.libos.bytes, 0), u64::from_be_bytes(*b"\0LOGINIT"));
    for (i, log) in s.logs.iter().enumerate() {
        assert_eq!(u64_at(&s.libos.bytes, 32 * i + 8), log.base);
        assert_eq!(u64_at(&s.libos.bytes, 32 * i + 16), 65536);
        assert_eq!(&s.libos.bytes[32 * i + 24..32 * i + 26], &[1, 1]);
        for slot in 0..16 {
            assert_eq!(
                u64_at(&log.bytes, 8 + slot * 8),
                log.base + (slot * 4096) as u64
            );
        }
    }
    assert_eq!(u64_at(&s.libos.bytes, 104), s.rm_args.base);
    assert_eq!(u64_at(&s.rm_args.bytes, 0), s.shared.base);
    assert_eq!(u64_at(&s.rm_args.bytes, 8), 129);
    assert_eq!(u64_at(&s.rm_args.bytes, 16), 4096);
    assert_eq!(u64_at(&s.rm_args.bytes, 24), 65 * 4096);
    assert_eq!(s.rm_args.bytes[48], 1);
    for i in 0..129 {
        assert_eq!(
            u64_at(&s.shared.bytes, i * 8),
            s.shared.base + (i * 4096) as u64
        );
    }
    assert_eq!(&s.shared.bytes[4096..4104], &[0, 0, 0, 0, 0, 0, 4, 0]);
    assert_eq!(&s.shared.bytes[4104..4112], &[0, 16, 0, 0, 63, 0, 0, 0]);
    assert!(s.shared.bytes[65 * 4096..].iter().all(|&b| b == 0));
    assert_eq!(
        &s.cot[..12],
        &[0, 0, 0, 0xc0, 0x7e, 0xde, 0x10, 0x14, 2, 0, 0x5c, 3]
    );
    assert_eq!(u64_at(&s.cot, 12), s.fmc.base);
    assert_eq!(u64_at(&s.cot, 32), 28 << 20);
    assert_eq!(&s.cot[44..92], &b.fmc.hash);
    assert_eq!(&s.cot[92..189], &b.fmc.public_key);
    assert_eq!(&s.cot[476..572], &b.fmc.signature);
    assert_eq!(u64_at(&s.cot, 860), s.fmc_args.base);
    let device = |owner| stage::BootDevice {
        bdf: (0x42, 0x11, 3),
        gop_owner: owner,
        subsystem: 0x101010de,
        revision: 0xa1,
        apertures: [0xb0000000, 0x1000000000, 0x1b00000000],
        wide_bar0: false,
        clock_boost: true,
    };
    for owner in [None, Some((0x42, 0x11, 2))] {
        assert_eq!(s.queue_boot(device(owner)).err(), Some(Error::Descriptor));
        assert!(s.shared.bytes[2 * PAGE..].iter().all(|&b| b == 0));
    }
    let primary = || device(Some((0x42, 0x11, 3)));
    let mut aliased = primary();
    aliased.apertures[1] = aliased.apertures[0];
    assert_eq!(s.queue_boot(aliased).err(), Some(Error::Range));
    let counters = s.queue_boot(primary()).unwrap();
    assert_eq!((counters.tx, counters.rx), (2, 0));
    let info = &s.shared.bytes[2 * PAGE + 80..2 * PAGE + 80 + 928];
    assert_eq!(u64_at(info, 0), 0xb0000000);
    assert_eq!(u64_at(info, 8), 0x1000000000);
    assert_eq!(u64_at(info, 16), 0x1b00000000);
    assert_eq!(u64_at(info, 32), 0x428b);
    assert_eq!(u64_at(info, 72), 1 << 47);
    assert_eq!(u64_at(info, 80), 0x100000092000);
    assert_eq!(u64_at(info, 88), 0x101010de2b8510de);
    assert_eq!(u64_at(info, 96), 0xa1);
    assert_eq!(info[126], 0);
    assert_eq!(info[896], 1);
    assert_eq!(info[912], 1);
    assert_eq!(u64_at(info, 920), 4096);
    assert_eq!(s.queue_boot(primary()).err(), Some(Error::Descriptor));
    assert!(s.shared.bytes[65 * PAGE..].iter().all(|&b| b == 0));
    drop(s);
    assert_eq!(LIVE.get(), 0);
    let last = ALLOCATIONS.get() - 1;
    for id in [0, 9, 970, last] {
        ALLOCATIONS.set(0);
        FAIL_AFTER.set(id);
        assert_eq!(prepare().err(), Some(Error::Memory));
        assert_eq!(LIVE.get(), 0);
    }
    ALLOCATIONS.set(0);
    FAIL_AFTER.set(usize::MAX);
    ALIAS_AT.set(last);
    assert_eq!(prepare().err(), Some(Error::Dma));
    assert_eq!(LIVE.get(), 0);
}

#[test]
fn preflight_obeys_wpr_lockdown_and_cpu_visibility() {
    use fsp::{Error::*, State::*};
    struct Reads(Vec<(usize, u32)>);
    impl fsp::Registers for Reads {
        fn wait_ms(&mut self) {
            panic!()
        }
        fn write(&mut self, _: usize, _: u32) {
            panic!("preflight attempted a register write")
        }
        fn read(&mut self, r: usize) -> u32 {
            let (reg, v) = self.0.remove(0);
            assert_eq!(reg, r);
            v
        }
    }
    for (regs, expected) in [
        (
            vec![(0x1fa828, 0x4562), (0x1fa824, 0x1234)],
            Ok(Wpr2 {
                lo: 0x123,
                hi: 0x456,
            }),
        ),
        (vec![(0x1fa828, u32::MAX)], Err(Inaccessible)),
        (vec![(0x1fa828, 0), (0x1100f4, 0xbadf4101)], Ok(Locked)),
        (vec![(0x1fa828, 0), (0x1100f4, 0x2400)], Ok(Locked)),
        (vec![(0x1fa828, 0), (0x1100f4, 0x1400)], Ok(Scrubbing)),
        (
            vec![(0x1fa828, 0), (0x1100f4, 0x400), (0x1103c0, 0)],
            Ok(Reset),
        ),
        (
            vec![
                (0x1fa828, 0),
                (0x1100f4, 0x400),
                (0x1103c0, 0x200),
                (0x111388, 0x80),
            ],
            Ok(Active),
        ),
        (
            vec![
                (0x1fa828, 0),
                (0x1100f4, 0x400),
                (0x1103c0, 0x200),
                (0x111388, 0x10),
            ],
            Ok(Inactive),
        ),
    ] {
        let mut r = Reads(regs);
        assert_eq!(fsp::state(&mut r), expected);
        assert!(r.0.is_empty());
    }
    assert_eq!(fsp::fb_mib(&mut Reads(vec![(0x1183a4, 32768)])), Ok(32768));
    assert_eq!(
        fsp::fb_mib(&mut Reads(vec![(0x1183a4, 0)])),
        Err(Inaccessible)
    );
    assert_eq!(stage::heap_size(0), Err(gsp::Error::Range));
    assert_eq!(stage::heap_size(32768), Ok(135 << 20));
}

#[test]
#[ignore = "reads official local firmware with NV_FIRMWARE"]
fn valid_headers_with_tampered_firmware_fail_before_publication() {
    let fmc = Source::open("fmc");
    let boot = Source::open("bootloader");
    let mut rm = Source::open("gsp");
    rm.bytes[0x1ac4_112] ^= 1;
    let b = inspect(&fmc, &boot, &rm).unwrap();
    let status = stage::Stage::<Run>::prepare(&b, &fmc, &boot, &rm, 32768);
    assert_eq!(status.err(), Some(Error::Digest));
    assert_eq!(LIVE.get(), 0);
}
