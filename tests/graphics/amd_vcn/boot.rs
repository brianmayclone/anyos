//! Offline validation of ATOM allocation and PSP request ordering.
//! The recording transport never opens a device or returns a VCN queue.
use super::{
    fw, half, ipd, put,
    vcn::bootstrap::{self as boot, Error},
    vector, PAGE,
};
#[allow(dead_code)]
#[path = "../../../kernel/src/crypto/sha256.rs"]
mod digest;

#[path = "gc.rs"]
mod gc_tests;

const MIB: u64 = 1 << 20;
const MC: u64 = 0x1_0000_0000;
const PA: u64 = 0x2_0000_0000;
const REG: [u32; 3] = [0x100, 0x11f, 0x200];

fn checksum(rom: &mut [u8]) {
    let last = rom.len() - 1;
    rom[last] = 0;
    rom[last] = rom.iter().fold(0u8, |s, b| s.wrapping_sub(*b));
}

fn atom_rom() -> Vec<u8> {
    let mut rom = vec![0; 1024];
    rom[..3].copy_from_slice(&[0x55, 0xaa, 2]);
    half(&mut rom, 0x18, 0x50);
    half(&mut rom, 0x48, 0x90);
    rom[0x50..0x54].copy_from_slice(b"PCIR");
    half(&mut rom, 0x54, 0x1002);
    half(&mut rom, 0x56, 0x13c0);
    for (offset, ver, n) in [
        (0x90, [2, 2], 40),
        (0x100, [2, 1], 74),
        (0x200, [3, 5], 172),
        (0x300, [2, 2], 48),
    ] {
        half(&mut rom, offset, n);
        rom[offset + 2..offset + 4].copy_from_slice(&ver);
    }
    rom[0x94..0x98].copy_from_slice(b"ATOM");
    half(&mut rom, 0x90 + 32, 0x100);
    half(&mut rom, 0x100 + 12, 0x200);
    half(&mut rom, 0x100 + 26, 0x300);
    put(&mut rom, 0x200 + 84, 4096);
    put(&mut rom, 0x304, 508 * 1024);
    half(&mut rom, 0x308, 4096);
    checksum(&mut rom);
    rom
}

#[test]
fn amd_vcn_granite_ridge_ips() {
    let mut raw = vec![0; ipd::TMR_BYTES];
    put(&mut raw, 0, 0x28211407);
    half(&mut raw, 4, 1);
    half(&mut raw, 10, 416);
    put(&mut raw, 80, 0x53445049);
    half(&mut raw, 84, 3);
    half(&mut raw, 86, 192);
    half(&mut raw, 92, 1);
    half(&mut raw, 96, 160);
    half(&mut raw, 162, 6);
    let mut cursor = 164;
    for (id, ip, bases) in [
        (12, [3, 1, 2], &[0x7800, 0x7e00, 0x02403000][..]),
        (255, [13, 0, 5], &[0x16000]),
        (11, [10, 3, 6], &[0x1260]),
        (34, [2, 4, 1], &[0x13200, 0x1a000]),
        (108, [7, 3, 0], &[0, 0x14, 0xd20]),
        (1, [13, 0, 5], &[0x16000]),
    ] {
        half(&mut raw, cursor, id);
        raw[cursor + 3] = bases.len() as u8;
        raw[cursor + 4..cursor + 7].copy_from_slice(&ip);
        cursor += 8;
        for &base in bases {
            put(&mut raw, cursor, base);
            cursor += 4;
        }
    }
    put(&mut raw, 280, 0x56524148);
    let sums = |d: &mut [u8]| {
        for (row, start, len) in [(12, 80, 192), (28, 280, 136)] {
            let sum = d[start..start + len].iter().map(|b| *b as usize).sum();
            half(d, row, start);
            half(d, row + 2, sum);
            half(d, row + 4, len);
        }
        let sum = d[10..416].iter().map(|b| *b as usize).sum();
        half(d, 8, sum);
    };
    sums(&mut raw);
    assert_eq!(ipd::granite_ridge(&raw).unwrap().ip, (3, 1, 2));
    assert!(ipd::granite_compute(&raw).is_err());
    let mut compute = raw.clone();
    // Add GC segment 1 and the SDMA0 record without changing the VCN fixture.
    compute.copy_within(208..cursor, 212);
    compute[199] = 2;
    put(&mut compute, 208, 0xa000);
    let sdma = cursor + 4;
    half(&mut compute, 162, 7);
    half(&mut compute, sdma, 42);
    compute[sdma + 3..sdma + 7].copy_from_slice(&[1, 5, 2, 6]);
    put(&mut compute, sdma + 8, 0x1260);
    sums(&mut compute);
    assert!(ipd::granite_compute(&compute).is_ok());
    compute[sdma + 6] = 7;
    sums(&mut compute);
    assert!(ipd::granite_compute(&compute).is_err());
    assert!(ipd::granite_ridge(&compute).is_ok());
    let mut missing = raw.clone();
    half(&mut missing, 162, 5);
    sums(&mut missing);
    assert_eq!(ipd::granite_ridge(&missing), Err(ipd::Error::Topology));
    let mut wrong_base = raw.clone();
    put(&mut wrong_base, cursor - 4, 0xc0016000);
    sums(&mut wrong_base);
    assert_eq!(ipd::granite_ridge(&wrong_base), Err(ipd::Error::Topology));
    for where_ in [
        190,
        192,
        204,
        220,
        232,
        240,
        cursor - 6,
        cursor - 4,
        288,
        292,
    ] {
        let mut bad = raw.clone();
        bad[where_] ^= if where_ == 288 { 255 } else { 1 };
        sums(&mut bad);
        assert!(ipd::parse(&bad).is_ok());
        assert!(ipd::granite_ridge(&bad).is_err());
    }
}

#[test]
fn amd_vcn_posted_reservation() {
    let read = boot::Framebuffer::from_registers;
    assert_eq!(read(512, REG, [0x100, 0x11f, 0x201]), Err(Error::Topology));
    assert_eq!(read(256, REG, REG), Err(Error::Topology));
    let fb = read(512, REG, REG).unwrap();
    assert_eq!((fb.mc, fb.pa, fb.size), (MC, PA, 512 * MIB));
    let mut rom = atom_rom();
    let a = boot::candidate(fb, &rom).unwrap();
    assert_eq!(
        (a.offset, a.mc, a.pa),
        (480 * MIB, MC + 480 * MIB, PA + 480 * MIB)
    );
    assert_eq!(boot::ROM_BYTES, 128 * 1024);
    for n in 0..rom.len() {
        assert!(boot::candidate(fb, &rom[..n]).is_err());
    }
    for i in [
        0x18, 0x48, 0x56, 0x94, 0x216, 0x254, 0x304, 0x308, 0x30c, 0x310,
    ] {
        let mut b = rom.clone();
        b[i] ^= 0xff;
        checksum(&mut b);
        assert!(
            boot::candidate(fb, &b).is_err(),
            "unexpected acceptance at {i:#x}"
        );
    }
    rom[0x203] = 4;
    half(&mut rom, 0x200, 108);
    rom[0x303] = 1;
    half(&mut rom, 0x300, 12);
    checksum(&mut rom);
    assert!(boot::candidate(fb, &rom).is_ok());
    rom[0x30a] = 1;
    checksum(&mut rom);
    assert_eq!(boot::candidate(fb, &rom).unwrap_err(), Error::Conflict);
}

// Reproduce only the layout and sizes of the Granite Ridge ACPI image.
// No firmware payload or executable bytes are part of this test.
fn vfct_rom() -> Vec<u8> {
    let mut rom = atom_rom();
    rom.resize(44544, 0);
    rom[2] = 87;
    rom.copy_within(0x50..0x58, 0x1b8);
    half(&mut rom, 0x18, 0x1b8);
    half(&mut rom, 0x90, 44);
    rom[0x93] = 3;
    half(&mut rom, 0x200, 108);
    rom[0x203] = 4;
    put(&mut rom, 0x254, 2048);
    half(&mut rom, 0x11a, 1328);
    half(&mut rom, 1328, 12);
    rom[1330..1332].copy_from_slice(&[2, 1]);
    checksum(&mut rom);
    rom
}

#[test]
fn amd_vcn_vfct_granite_ridge() {
    let reg = [0x100, 0x17f, 0x200];
    let fb = boot::Framebuffer::from_registers(2048, reg, reg).unwrap();
    let vfct = vfct_rom();
    let area = boot::candidate_with_vfct(fb, &[], Some(&vfct)).unwrap();
    assert_eq!(area.offset, 2016 * MIB);
    assert_eq!(area.mc, MC + area.offset);
    assert_eq!(area.pa, PA + area.offset);
    assert!(boot::candidate(fb, &vfct).is_err());
    let empty = vec![0; boot::ROM_BYTES];
    assert!(boot::candidate_with_vfct(fb, &empty, Some(&vfct)).is_ok());
    let mut posted = vfct.clone();
    put(&mut posted, 1332, 2046 * 1024);
    half(&mut posted, 1336, 2048);
    checksum(&mut posted);
    assert!(boot::candidate(fb, &posted).is_ok());
    assert!(boot::candidate_with_vfct(fb, &posted, Some(&vfct)).is_ok());
    // Each copy independently describes a valid region, but they disagree.
    put(&mut posted, 0x254, 4096);
    put(&mut posted, 1332, 2044 * 1024);
    half(&mut posted, 1336, 4096);
    checksum(&mut posted);
    assert!(boot::candidate(fb, &posted).is_ok());
    assert_eq!(
        boot::candidate_with_vfct(fb, &posted, Some(&vfct)).unwrap_err(),
        Error::Conflict
    );
}

#[test]
fn amd_vcn_vfct_reject_incomplete_or_conflicting() {
    let fb = boot::Framebuffer::from_registers(512, REG, REG).unwrap();
    let vfct = vfct_rom();
    for (offset, value) in [
        (0, 0),
        (0x90, 40),
        (0x93, 4),
        (0x1be, 0),
        (0x200, 87),
        (0x255, 0),
        (1332, 1),
        (1336, 1),
        (1338, 1),
    ] {
        let mut bad = vfct.clone();
        bad[offset] = value;
        checksum(&mut bad);
        assert!(boot::candidate_with_vfct(fb, &bad, Some(&vfct)).is_err());
        assert!(boot::candidate_with_vfct(fb, &[], Some(&bad)).is_err());
    }
    let mut bad = vfct.clone();
    bad[123] ^= 0x80;
    assert!(boot::candidate_with_vfct(fb, &bad, Some(&vfct)).is_err());
    assert!(boot::candidate_with_vfct(fb, &[], Some(&vfct[..44543])).is_err());
    assert!(boot::candidate_with_vfct(fb, &[0xff; 128], Some(&vfct)).is_err());
    let mut v22 = atom_rom();
    v22[0x304..0x330].fill(0);
    checksum(&mut v22);
    assert!(boot::candidate_with_vfct(fb, &[], Some(&v22)).is_err());
}

fn word(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(b[off..off + 4].try_into().unwrap())
}
const RING: u64 = 19 * MIB;
const CMD: u64 = RING + 4096;
const FENCE: u64 = CMD + 4096;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Fault {
    #[default]
    None,
    Busy,
    Transfer,
    BadSize,
    Denied,
    Timeout,
    Escaped,
    Stale,
}
#[derive(Default)]
struct Trace {
    cmd: Vec<u8>,
    seq: u32,
    err: Fault,
    started: bool,
    got_runtime: bool,
    cleared: usize,
    dpg: Vec<u8>,
    sram_cmd: Vec<u8>,
    expected_len: usize,
}

unsafe impl boot::Transport for Trace {
    fn upload(&mut self, off: u64, src: &[u8]) -> Result<(), Error> {
        assert!((boot::TMR_LIMIT..boot::ARENA).contains(&off));
        assert!(off + src.len() as u64 <= boot::ARENA);
        if off >= RING + 8 * 4096 {
            assert!(src.iter().all(|b| *b == 0));
            assert_eq!(off, RING + 8 * 4096 + self.cleared as u64);
            self.cleared += src.len();
        }
        if off == RING + 3 * 4096 {
            self.dpg = src.to_vec();
        }
        if off == RING + 4 * 4096 {
            self.sram_cmd = src.to_vec();
        }
        if off == CMD {
            if self.err == Fault::Transfer {
                return Err(Error::Transfer);
            }
            self.cmd = src.to_vec();
        }
        if off == 18 * MIB {
            assert_eq!(self.seq, 3);
            assert_eq!(word(src, 655360), 0xb40);
            self.got_runtime = true;
        }
        if off == 17 * MIB {
            assert_eq!(src.len(), self.expected_len.next_multiple_of(4096));
        }
        if off >= RING && off < CMD && self.started {
            assert_eq!(off, RING + 64 * u64::from(self.seq));
            assert_eq!(src.len(), 64);
            for (i, w) in [CMD as u32, 1, 0, FENCE as u32, 1, self.seq + 1]
                .into_iter()
                .enumerate()
            {
                assert_eq!(word(src, i * 4), w);
            }
            assert!(src[24..].iter().all(|v| *v == 0));
        }
        Ok(())
    }
    fn create_ring(&mut self, mc: u64) -> Result<(), Error> {
        assert_eq!(mc, MC + RING);
        if self.err == Fault::Busy {
            return Err(Error::Owner);
        }
        self.started = true;
        Ok(())
    }
    fn download(&mut self, off: u64, dst: &mut [u8]) -> Result<(), Error> {
        assert_eq!(off, CMD);
        dst.copy_from_slice(&self.cmd);
        Ok(())
    }
    fn submit(&mut self, old: u32, next: u32, fence: u64, seq: u32) -> Result<(), Error> {
        assert!(self.started);
        assert_eq!(
            (old, next, fence, seq),
            (self.seq * 16, self.seq * 16 + 16, FENCE, self.seq + 1)
        );
        self.seq = seq;
        match seq {
            1 => {
                assert_eq!(word(&self.cmd, 8), 32);
                assert_eq!(word(&self.cmd, 28), 16 * MIB as u32);
                assert_eq!(word(&self.cmd, 36), 1536);
                put(
                    &mut self.cmd,
                    880,
                    if self.err == Fault::BadSize {
                        32 << 20
                    } else {
                        4 << 20
                    },
                );
                if self.err == Fault::Stale {
                    put(&mut self.cmd, 8, 7);
                }
            }
            2 => {
                assert_eq!(word(&self.cmd, 8), 5);
                for (i, w) in [0, 1, 4 << 20, 2, 0, 2].into_iter().enumerate() {
                    assert_eq!(word(&self.cmd, 28 + 4 * i), w);
                }
                if self.err == Fault::Denied {
                    put(&mut self.cmd, 864, 0xffff0002);
                }
            }
            3 => {
                assert_eq!(word(&self.cmd, 8), 6);
                assert_eq!(word(&self.cmd, 28), 17 * MIB as u32);
                assert_eq!(word(&self.cmd, 36), self.expected_len as u32);
                assert_eq!(word(&self.cmd, 40), 13);
                if self.err == Fault::Timeout {
                    return Err(Error::Timeout);
                }
                put(
                    &mut self.cmd,
                    872,
                    if self.err == Fault::Escaped {
                        4 << 20
                    } else {
                        4096
                    },
                );
                put(&mut self.cmd, 876, 1);
            }
            _ => panic!(),
        }
        Ok(())
    }
}

fn sequence(image: &fw::Image<'_>, toc: &[u8], err: Fault) -> Result<fw::Windows, Error> {
    let mut progress = boot::Progress::default();
    let mut trace = Trace {
        err,
        expected_len: image.ucode.len(),
        ..Trace::default()
    };
    let mut code = vec![0; image.staging_bytes()];
    code[..image.ucode.len()].copy_from_slice(image.ucode);
    let mut page = vec![0; 4096];
    page[..toc.len()].copy_from_slice(toc);
    let mut runtime = vec![0; fw::RUNTIME_BYTES];
    let scratch = boot::Scratch {
        toc: &page,
        code: &mut code,
        command: &mut [0; PAGE],
        runtime: &mut runtime,
    };
    let area = boot::Candidate {
        mc: MC,
        pa: PA,
        offset: 0,
    };
    let result = boot::load(&mut trace, area, image, scratch, &mut progress);
    assert_eq!(progress.ring, !matches!(err, Fault::Busy | Fault::Transfer));
    assert_eq!(progress.toc, trace.seq >= 2);
    assert_eq!(progress.protected, trace.seq >= 3);
    assert_eq!(trace.got_runtime, result.is_ok());
    if let Ok(ref windows) = result {
        let mut cmd = vec![0; PAGE];
        assert_eq!(
            boot::stage_rings(&mut trace, area, windows, u32::MAX, &mut cmd),
            Err(Error::Address)
        );
        let rings = boot::stage_rings(&mut trace, area, windows, 0x44332211, &mut cmd).unwrap();
        assert_eq!(rings.decode, MC + RING + 8 * 4096);
        assert_eq!(rings.encode, MC + RING + 12 * 4096);
        assert_eq!(rings.low_latency, MC + RING + 16 * 4096);
        assert_eq!(trace.cleared, 3 * boot::RING_BYTES);
        assert_eq!(trace.seq, 3); // no VCN0_RAM submission during staging
        for (off, v) in [
            (8, 6),
            (28, RING as u32 + 3 * 4096),
            (32, 1),
            (36, 280),
            (40, 49),
        ] {
            assert_eq!(word(&trace.sram_cmd, off), v);
        }
        for (i, key, value) in [
            (0, 0xa, 0x105),
            (4, 0xd6, 0x1ff00200),
            (6, 0x428, 0x307308),
            (8, 0x24e, 0x40c2040),
            (11, 0x3bc, 0),
            (18, 0xc3, 131072),
            (19, 0x3ec, 0x1220000),
            (20, 0x3ed, 1),
            (23, 0x3b8, 0x12a0000),
            (27, 0xc04a, 0x44332211),
            (32, 0xd6, 0x0ff00200),
            (33, 0x21, 2),
            (34, 0xd6, 0x0ff00200),
        ] {
            assert_eq!(
                (word(&trace.dpg, i * 8), word(&trace.dpg, i * 8 + 4)),
                (key, value)
            );
        }
        assert!(trace.dpg[280..].iter().all(|b| *b == 0));
    }
    result
}

#[test]
fn amd_vcn_psp_handshake() {
    let data = vector();
    let image = fw::parse(&data).unwrap();
    let toc = [0x55; 1536];
    for (fault, err) in [
        (Fault::Busy, Error::Owner),
        (Fault::Transfer, Error::Transfer),
        (Fault::Denied, Error::Status(0xffff0002)),
        (Fault::Timeout, Error::Timeout),
        (Fault::BadSize, Error::Reply),
        (Fault::Stale, Error::Reply),
        (Fault::Escaped, Error::Reply),
    ] {
        assert_eq!(sequence(&image, &toc, fault), Err(err));
    }
    assert_eq!(
        sequence(&image, &toc, Fault::None).unwrap().cache[0].base,
        MC + 4096
    );
}

#[test]
#[ignore = "reads the two installed firmware packages through zstd"]
fn amd_vcn_local_psp() {
    let read = |path: &str| {
        let name = path.strip_prefix("/System/Drivers/").unwrap();
        let data = std::process::Command::new("zstd")
            .args(["-dc", &format!("/lib/firmware/{name}.zst")])
            .output()
            .unwrap();
        assert!(data.status.success());
        data.stdout
    };
    let mut toc = read(boot::TOC_PATH);
    let mut vcn = read(fw::PATH);
    let image = boot::image(&vcn, digest::sha256).unwrap();
    let payload = boot::toc(&toc, digest::sha256).unwrap();
    assert_eq!(payload.len(), 1536);
    let w = sequence(&image, payload, Fault::None).unwrap();
    assert_eq!(w.cache[0].bytes, 573440);
    vcn[700] ^= 1;
    assert_eq!(boot::image(&vcn, digest::sha256).unwrap_err(), Error::Image);
    toc[700] ^= 1;
    assert_eq!(boot::toc(&toc, digest::sha256), Err(Error::Image));
    println!("Local MP0 13.0.5 TOC and VCN 3.1.2 checked, three GPCOM requests recorded");
}

#[test]
fn amd_vcn_package_fingerprints() {
    let script = include_str!("../../../scripts/stage-gpu-firmware.py");
    for (name, hash) in [
        (fw::PATH, boot::VCN_DIGEST),
        (boot::TOC_PATH, boot::TOC_DIGEST),
    ] {
        let name = name.strip_prefix("/System/Drivers/").unwrap();
        let entry = script
            .split_once(name)
            .unwrap()
            .1
            .split_once(')')
            .unwrap()
            .0;
        let hex = hash.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert!(entry.contains(&hex));
    }
    let valid_structure = vector();
    assert!(fw::parse(&valid_structure).is_ok());
    assert_eq!(
        boot::image(&valid_structure, digest::sha256).unwrap_err(),
        Error::Image
    );
}
