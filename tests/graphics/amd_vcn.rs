//! CPU-only command checks. The lease records the actual DMA words. Injected
//! feedback exercises parsing only. It never registers a GPU with anyOS.
#[path = "../../drivers/gpu/amd/vcn.rs"]
mod vcn;
use std::sync::{Arc, Mutex};
use vcn::{
    ring::{Binding, Lease, Native},
    Device, Encoder, Error,
};

const CHIP: Device = Device {
    device: 0x13c0,
    ip: (3, 1, 2),
    firmware: 0x0412100e,
};
const BASE: u64 = 0x1_fffe_0000;
const DONE: u64 = 0x1_2233_4400;
const PAGE: usize = 4096;
const FB: usize = 128 * 1024;
const W: usize = 640;
const H: usize = 368;

#[derive(Default)]
struct Log {
    packets: Vec<Vec<u32>>,
    quarantined: usize,
}
#[derive(Default, Clone, Copy)]
enum Fault {
    #[default]
    None,
    Timeout,
    Lost,
    BadStatus,
    Stale,
    Bounds,
    WrongNal,
    NonReference,
    Publish,
}
struct Capture {
    chip: Device,
    vmid: u32,
    base: u64,
    store: Vec<u8>,
    slot: [u32; 64],
    w: usize,
    done: u32,
    time: u64,
    log: Arc<Mutex<Log>>,
    fault: Fault,
}

impl Default for Capture {
    fn default() -> Self {
        Self {
            chip: CHIP,
            vmid: 3,
            base: BASE,
            store: Vec::new(),
            slot: [0; 64],
            w: 0,
            done: 0,
            time: 0,
            log: Default::default(),
            fault: Fault::None,
        }
    }
}
fn packets(ib: &[u32]) -> Vec<(u32, &[u32])> {
    let mut list = Vec::new();
    let mut cursor = 0;
    while cursor < ib.len() {
        let n = ib[cursor] as usize;
        assert!(n >= 8 && n % 4 == 0);
        let end = cursor + n / 4;
        list.push((ib[cursor + 1], &ib[cursor + 2..end]));
        cursor = end;
    }
    list
}
fn va(hi: u32, lo: u32) -> usize {
    (((hi as u64) << 32) | lo as u64).checked_sub(BASE).unwrap() as usize
}

unsafe impl Lease for Capture {
    fn device(&self) -> Device {
        self.chip
    }
    fn reserve(&mut self, n: usize) -> Result<Binding, Error> {
        self.store = vec![0xad; n];
        Ok(Binding {
            vmid: self.vmid,
            client_va: self.base.wrapping_sub(PAGE as u64),
            completion_gpu_addr: DONE,
            ring_dwords: 128,
        })
    }
    fn client(&mut self) -> &mut [u8] {
        &mut self.store
    }
    fn slot(&mut self, offset: usize) -> &mut [u32; 64] {
        assert_eq!(offset, self.w);
        self.slot.fill(0xffffffff);
        &mut self.slot
    }
    fn read_pointer(&self) -> usize {
        self.w
    }
    fn write_pointer(&self) -> usize {
        self.w
    }
    fn completion(&self) -> u32 {
        self.done
    }
    fn now_us(&self) -> u64 {
        self.time
    }
    fn wait_event(&mut self, dt: u32) -> Result<(), Error> {
        self.time += u64::from(dt);
        if matches!(self.fault, Fault::Lost) {
            return Err(Error::Queue);
        }
        Ok(())
    }
    fn quarantine(&mut self) {
        self.log.lock().unwrap().quarantined += 1
    }
    fn publish(&mut self, next: usize) -> Result<(), Error> {
        assert_eq!(next, self.w ^ 64);
        self.w = next;
        let n = self.slot[4];
        let seq = self.done + 1;
        assert_eq!(
            &self.slot[..11],
            &[2, 3, 0xfffdf000, 1, n, 3, 0x22334400, 1, seq, 4, 1]
        );
        assert!(self.slot[11..].iter().all(|w| *w == 0));
        let words: Vec<_> = self
            .store
            .chunks_exact(4)
            .take(n as usize)
            .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
            .collect();
        let p = packets(&words);
        assert_eq!(p[0], (1, &[0x1001e, 1, 0xfffe0000, 0][..]));
        assert_eq!(
            p[1],
            (
                2,
                &[
                    (n - 6) * 4,
                    seq,
                    u32::from(p.last().unwrap().0 == 0x1000003)
                ][..]
            )
        );
        if p[1].1[2] != 0 {
            assert_eq!(
                p.iter().map(|p| (p.0, p.1.len())).collect::<Vec<_>>(),
                [
                    (1, 4),
                    (2, 3),
                    (0x200001, 2),
                    (5, 1),
                    (9, 5),
                    (0x200001, 2),
                    (0x200002, 9),
                    (0x200004, 5),
                    (0xb, 48),
                    (0xf, 11),
                    (0x200003, 18),
                    (0x11, 151),
                    (0x12, 5),
                    (0x15, 5),
                    (0x10, 3),
                    (0x14, 4),
                    (0xc, 7),
                    (0xd, 4),
                    (0x1000006, 0),
                    (0x1000003, 0)
                ]
            );
            let m = &mut self.store[PAGE..];
            let out = va(p[12].1[1], p[12].1[2]);
            assert_eq!(out + p[12].1[3] as usize, m.len());
            assert_eq!(p[13].1, &[0, 2, 0, 16, 40]);
            assert_eq!(p[16].1, &[0, 1, 0, 1, 0, 0, 4]);
            assert!(m[FB..FB + PAGE].iter().all(|v| *v == 0));
            let mut nal = (p[8].1[0] >> 24) as u8;
            if matches!(self.fault, Fault::WrongNal) {
                nal = 0x67;
            }
            if matches!(self.fault, Fault::NonReference) {
                nal &= 31;
            }
            let src = va(p[9].1[2], p[9].1[3]);
            if m[src..src + 4] == [0, 0x22, 0xcc, 0xff] {
                let pitch = p[9].1[6] as usize * 4;
                // The caller's stride and the padded GPU pitch are different.
                assert_eq!(&m[src + pitch..src + pitch + 4], &[0x88, 0x77, 0x66, 0x55]);
                assert!(m[src + W * 4..src + pitch].iter().all(|v| *v == 0));
                assert_eq!(
                    &m[src + (H - 1) * pitch..src + (H - 1) * pitch + 4],
                    &[0x44, 0x33, 0x22, 0x11]
                );
            }
            m[out..out + 8].copy_from_slice(&[0, 0, 0, 1, nal, 0xaa, 0, 0]);
            if !matches!(self.fault, Fault::Stale) {
                m[FB..FB + 4].copy_from_slice(&seq.to_le_bytes());
            }
            if !matches!(self.fault, Fault::BadStatus) {
                m[FB + 4] = 1;
            }
            m[FB + 24..FB + 28].copy_from_slice(
                &if matches!(self.fault, Fault::Bounds) {
                    u32::MAX
                } else {
                    8
                }
                .to_le_bytes(),
            );
            m[FB + 32] = 2;
        }
        self.log.lock().unwrap().packets.push(words);
        match self.fault {
            Fault::Publish => return Err(Error::Queue),
            Fault::Timeout | Fault::Lost => {}
            _ => self.done = seq,
        }
        Ok(())
    }
}
fn open(c: Capture) -> Result<Encoder<Native<Capture>>, Error> {
    Encoder::new(Native::new(c), W as u16, H as u16)
}

#[test]
fn amd_vcn_identification() {
    assert!(vcn::supports(0x13c0));
    for id in [0x515e, 0x164e, 0x744c, 0x0000, 0xffff] {
        assert!(!vcn::supports(id))
    }
    for chip in [
        Device {
            device: 0x515e,
            ..CHIP
        },
        Device {
            ip: (3, 0, 0),
            ..CHIP
        },
        Device {
            firmware: 0x0411d00e,
            ..CHIP
        },
        Device {
            firmware: 0x0422100e,
            ..CHIP
        },
    ] {
        assert!(matches!(
            open(Capture {
                chip,
                ..Capture::default()
            }),
            Err(Error::Unsupported)
        ));
    }
    for (w, h) in [(0, 144), (128, 17), (160, 129), (128, 2176), (4112, 128)] {
        assert!(matches!(
            Encoder::new(Native::new(Capture::default()), w, h),
            Err(Error::Dimensions)
        ))
    }
    for (vmid, base) in [(0, BASE), (16, BASE), (1, BASE + 4), (1, 1 << 47), (1, 0)] {
        assert!(matches!(
            open(Capture {
                vmid,
                base,
                ..Capture::default()
            }),
            Err(Error::Buffer)
        ))
    }
}

#[test]
fn amd_vcn_start_idr_p_recovery_close() {
    let c = Capture::default();
    let log = c.log.clone();
    let mut enc = open(c).unwrap();
    let mut pixels = vec![0x11223344; (W + 7) * (H - 1) + W];
    pixels[0] = 0xffcc2200;
    pixels[W + 7] = 0x55667788;
    let mut out = [0u8; 128];
    for key in [false, false, false, true] {
        let n = enc.encode(&pixels, W + 7, key, &mut out).unwrap();
        if n > 6 {
            assert_eq!(&out[..8], &[0, 0, 0, 1, 0x67, 66, 192, 42]);
            assert_eq!(
                &out[n - 14..n],
                &[0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80, 0, 0, 0, 1, 0x65, 0xaa]
            );
        } else {
            assert_eq!(&out[..n], &[0, 0, 0, 1, 0x41, 0xaa]);
        }
    }
    enc.close().unwrap();
    enc.close().unwrap();
    assert_eq!(
        enc.encode(&pixels, W + 7, true, &mut out),
        Err(Error::Closed)
    );
    drop(enc);
    let g = log.lock().unwrap();
    assert_eq!(g.packets.len(), 6);
    let p = packets(&g.packets[0]);
    assert_eq!(
        p.iter().map(|p| p.0).collect::<Vec<_>>(),
        [1, 2, 0x1000001, 3, 4, 6, 0x18, 5, 7, 5, 0x1d, 0x1000004, 0x1000005]
    );
    assert_eq!(p[3].1, &[1, 640, 368, 0, 0, 0, 0, 0, 0]);
    assert_eq!(
        p[10].1,
        &[26, 26, 26, 1, 51, 1, 51, 1, 51, 0, 0, 0, 0, 0, 0, 0]
    );
    for (i, (pic, r, t, header, bits)) in [
        (2, u32::MAX, 0, 0x11008000, 19),
        (1, 0, 1, 0x34040000, 17),
        (1, 1, 0, 0x34080000, 17),
        (2, u32::MAX, 0, 0x11004000, 21),
    ]
    .into_iter()
    .enumerate()
    {
        let p = packets(&g.packets[i + 1]);
        assert_eq!(p[2].1, &[0, 920]);
        assert_eq!(p[6].1, &[0, 0, 0, 1, 1, 66, 42, 0, 0]);
        assert_eq!(
            &p[8].1[..3],
            &[
                if pic == 2 { 0x65000000 } else { 0x41000000 },
                header,
                0xe0000000
            ]
        );
        assert_eq!(
            &p[8].1[16..28],
            &[1, 8, 0x20000, 0, 1, bits, 0x20001, 0, 1, 3, 0, 0]
        );
        assert_eq!(p[9].1, &[pic, 389120, 2, 4096, 2, 4096, 768, 768, 0, r, t]);
        assert_eq!(
            &p[11].1[..10],
            &[2, 1134592, 1, 768, 768, 2, 0, 282624, 423936, 706560]
        );
        assert!(p[11].1[10..].iter().all(|w| *w == 0));
        assert_eq!(p[12].1, &[0, 2, 1982464, 389120, 0]);
    }
    assert_eq!(&g.packets[5][11..], &[8, 0x01000002]);
    assert_eq!(g.quarantined, 0);
}

#[test]
fn amd_vcn_bad_feedback_and_fence() {
    for fault in [
        Fault::BadStatus,
        Fault::Stale,
        Fault::Bounds,
        Fault::WrongNal,
        Fault::NonReference,
        Fault::Timeout,
        Fault::Lost,
        Fault::Publish,
    ] {
        let c = Capture {
            fault,
            ..Capture::default()
        };
        let log = c.log.clone();
        let result =
            open(c).and_then(|mut enc| enc.encode(&vec![0; W * H], W, false, &mut [0; 64]));
        assert_eq!(
            result,
            Err(match fault {
                Fault::Timeout => Error::Timeout,
                Fault::Publish | Fault::Lost => Error::Queue,
                _ => Error::Feedback,
            })
        );
        assert_eq!(log.lock().unwrap().quarantined, 1);
    }
}

#[test]
fn amd_vcn_reject_stride_and_recover_keyframe() {
    let c = Capture::default();
    let log = c.log.clone();
    let mut e = open(c).unwrap();
    let pix = vec![0; W * H];
    let mut dst = [0; 64];
    for s in [0, W - 1, W + 1, usize::MAX] {
        assert_eq!(e.encode(&pix, s, true, &mut dst), Err(Error::Buffer));
    }
    assert_eq!(e.encode(&pix, W, false, &mut [0; 2]), Err(Error::Buffer));
    assert_eq!(log.lock().unwrap().packets.len(), 1);
    assert!(e.encode(&pix, W, false, &mut dst).unwrap() > 6);
    assert_eq!(e.encode(&pix, W, false, &mut [0; 2]), Err(Error::Buffer));
    assert!(e.encode(&pix, W, false, &mut dst).unwrap() > 6);
    drop(e);
    assert_eq!(log.lock().unwrap().packets.len(), 5);
}

#[test]
fn amd_vcn_periodic_idr_and_ring_wrap() {
    let c = Capture::default();
    let log = c.log.clone();
    let mut enc = Encoder::new(Native::new(c), 128, 128).unwrap();
    let pixels = vec![0x778899; 128 * 128];
    let mut out = [0u8; 128];
    for i in 0..122 {
        let n = enc.encode(&pixels, 128, false, &mut out).unwrap();
        if i % 120 == 0 {
            assert_eq!(out[4], 0x67);
            assert_eq!(out[n - 2], 0x65);
        } else {
            assert_eq!(out[4], 0x41);
        }
    }
    drop(enc);
    let g = log.lock().unwrap();
    assert_eq!(g.packets.len(), 124);
    assert_eq!(packets(&g.packets[120])[10].1[1], 238);
    assert_eq!(packets(&g.packets[121])[10].1[1], 0);
    assert_eq!(packets(&g.packets[122])[10].1[1], 2);
    assert_eq!(g.quarantined, 0);
}

use vcn::firmware::{self as fw, Error as FwError};
const MAP: fw::Mapping = fw::Mapping {
    staging: 0x1_0000_0000,
    command: 0x1_0020_0000,
    fence: 0x1_0020_1000,
    runtime: 0x1_0040_0000,
    tmr: 0x2_0000_0000,
    tmr_bytes: 2 * 1024 * 1024,
};
fn put(b: &mut [u8], offset: usize, w: u32) {
    b[offset..offset + 4].copy_from_slice(&w.to_le_bytes());
}

// Structural test vector only. Contains no code or signature. CRC values
// were calculated independently with zlib.crc32 over the 528-byte region.
fn vector() -> Vec<u8> {
    let mut b = vec![0; 784];
    for (i, w) in [784, 32, 1, 3, CHIP.firmware, 528, 256, 0x1add7682]
        .into_iter()
        .enumerate()
    {
        put(&mut b, i * 4, w)
    }
    for (off, w) in [
        (0x10, 0x31535024),
        (0x14, 16),
        (0x30, 1),
        (0x58, 0x81012038),
        (0x60, CHIP.firmware),
        (0x6c, 528),
    ] {
        put(&mut b, 256 + off, w);
    }
    b
}
#[test]
fn amd_vcn_reject_damaged_firmware() {
    assert_eq!(fw::PATH, "/System/Drivers/amdgpu/vcn_3_1_2.bin");
    let original = vector();
    let image = fw::parse(&original).unwrap();
    assert_eq!(image.cache_bytes, 4096);
    for n in 0..original.len() {
        assert!(fw::parse(&original[..n]).is_err());
    }
    assert!(fw::parse(&vec![0; fw::MAX_BYTES + 1]).is_err());
    for (off, err) in [
        (0, FwError::Length),
        (4, FwError::Header),
        (8, FwError::Header),
        (12, FwError::Header),
        (16, FwError::Interface),
        (20, FwError::Length),
        (24, FwError::Header),
        (28, FwError::Crc),
        (255, FwError::Header),
        (300, FwError::Crc),
        (783, FwError::Crc),
    ] {
        let mut b = original.clone();
        b[off] ^= 0xff;
        if off == 16 {
            put(&mut b, 16, 0);
        }
        assert_eq!(fw::parse(&b).unwrap_err(), err);
    }
    let mut wrong = original;
    put(&mut wrong, 256 + 0x58, 0x81012039);
    put(&mut wrong, 28, 0xd7bbecc2);
    assert_eq!(fw::parse(&wrong).unwrap_err(), FwError::Variant);
}

fn check_psp(img: &fw::Image<'_>) {
    let mut cmd = vec![0xaa; PAGE];
    let mut staging = vec![0xcc; img.staging_bytes()];
    let mut runtime = vec![0x31; fw::RUNTIME_BYTES];
    let job = img.prepare(CHIP, MAP, 5, &mut staging, &mut cmd).unwrap();
    assert_eq!(
        job.frame(),
        &[0x200000, 1, 0, 0x201000, 1, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(&staging[..img.ucode.len()], img.ucode);
    assert!(staging[img.ucode.len()..].iter().all(|v| *v == 0));
    let mut expected = vec![0; PAGE];
    for (off, w) in [(8, 6), (32, 1), (36, img.ucode.len() as u32), (40, 13)] {
        put(&mut expected, off, w)
    }
    assert_eq!(cmd, expected);
    put(&mut cmd, 872, 4096);
    put(&mut cmd, 876, 2);
    let windows = job.finish(5, &cmd, &mut runtime).unwrap();
    assert_eq!(
        windows.cache[0],
        fw::Window {
            base: MAP.tmr + 4096,
            bytes: img.cache_bytes
        }
    );
    assert_eq!(
        windows.cache[1],
        fw::Window {
            base: MAP.runtime,
            bytes: 131072
        }
    );
    assert_eq!(
        windows.cache[2],
        fw::Window {
            base: MAP.runtime + 131072,
            bytes: 524288
        }
    );
    assert_eq!(
        windows.noncache,
        fw::Window {
            base: MAP.runtime + 655360,
            bytes: 4096
        }
    );
    let mut expected = vec![0; 659456];
    put(&mut expected, 655360, 0xb40);
    expected[655360 + 88] = 2;
    assert_eq!(runtime, expected);
}

#[test]
fn amd_vcn_psp_staging_and_rejection() {
    let b = vector();
    let img = fw::parse(&b).unwrap();
    check_psp(&img);
    let mut staging = vec![0xaa; 4096];
    let mut cmd = vec![0xcc; 4096];
    for map in [
        fw::Mapping {
            command: MAP.staging,
            ..MAP
        },
        fw::Mapping {
            fence: MAP.command,
            ..MAP
        },
        fw::Mapping {
            tmr: MAP.runtime + PAGE as u64,
            ..MAP
        },
        fw::Mapping {
            runtime: 1 << 48,
            ..MAP
        },
        fw::Mapping { command: 1, ..MAP },
        fw::Mapping {
            tmr_bytes: 0,
            ..MAP
        },
    ] {
        assert!(img.prepare(CHIP, map, 3, &mut staging, &mut cmd).is_err());
    }
    assert!(img.prepare(CHIP, MAP, 0, &mut staging, &mut cmd).is_err());
    assert!(img
        .prepare(CHIP, MAP, 3, &mut staging[..200], &mut cmd)
        .is_err());
    assert!(staging.iter().all(|w| *w == 0xaa) && cmd.iter().all(|w| *w == 0xcc));
    let mut runtime = vec![0x31; fw::RUNTIME_BYTES];
    for (fence, off, value, err) in [
        (2, 876, 2, FwError::Fence),
        (3, 8, 7, FwError::Command),
        (3, 864, 0xffff0002, FwError::Psp(0xffff0002)),
        (3, 872, 1, FwError::Tmr),
        (3, 876, 3, FwError::Tmr),
        (3, 876, 0, FwError::Tmr),
    ] {
        let job = img.prepare(CHIP, MAP, 3, &mut staging, &mut cmd).unwrap();
        put(&mut cmd, 876, 2);
        put(&mut cmd, off, value);
        assert_eq!(job.finish(fence, &cmd, &mut runtime), Err(err));
        assert!(runtime.iter().all(|w| *w == 0x31));
    }
}

#[test]
#[ignore = "pipe uncompressed vcn_3_1_2.bin to stdin, see amd_vcn.md"]
fn amd_vcn_read_local_firmware() {
    use std::io::Read;
    let mut b = Vec::new();
    std::io::stdin()
        .take(fw::MAX_BYTES as u64 + 1)
        .read_to_end(&mut b)
        .unwrap();
    let img = fw::parse(&b).unwrap();
    println!(
        "{} version {:08x} bytes {} ucode {} CRC32 {:08x} cache {}",
        fw::PATH,
        img.version,
        b.len(),
        img.ucode.len(),
        img.crc32,
        img.cache_bytes
    );
    assert_eq!(img.version, CHIP.firmware);
    assert_eq!(
        (b.len(), img.ucode.len(), img.crc32, img.cache_bytes),
        (572368, 572112, 0xb9b903c4, 573440)
    );
    check_psp(&img);
    b[1024] ^= 1;
    assert_eq!(fw::parse(&b).unwrap_err(), FwError::Crc);
}

use vcn::discovery::{self as ipd, Error as DiscoveryError};
fn half(b: &mut [u8], off: usize, n: usize) {
    b[off..off + 2].copy_from_slice(&(n as u16).to_le_bytes());
}

fn discovery(wide: bool, change: impl FnOnce(&mut [u8])) -> Vec<u8> {
    let mut d = vec![0u8; ipd::TMR_BYTES];
    let dir = if wide { 16 } else { 12 };
    put(&mut d, 0, 0x28211407);
    half(&mut d, 4, if wide { 2 } else { 1 });
    if wide {
        half(&mut d, 12, 4);
    }
    half(&mut d, 10, 448);
    put(&mut d, 80, 0x53445049);
    half(&mut d, 84, if wide { 4 } else { 2 });
    half(&mut d, 86, 120);
    half(&mut d, 92, 1);
    half(&mut d, 96, 160);
    d[158] = u8::from(wide);
    half(&mut d, 162, 1);
    d[164..172].copy_from_slice(&[12, 0, 0, 3, 3, 1, 2, if wide { 1 } else { 0 }]);
    for (i, n) in [0x7800, 0x7e00, 0x2403000].into_iter().enumerate() {
        if wide {
            put(&mut d, 172 + i * 8, n | 0xc0000000);
            put(&mut d, 176 + i * 8, 0x1234);
        } else {
            put(&mut d, 172 + i * 4, n);
        }
    }
    put(&mut d, 208, 0x56524148);
    put(&mut d, 212, 1);
    put(&mut d, 352, 0x004e4356);
    put(&mut d, 356, 1);
    put(&mut d, 360, 96);
    put(&mut d, 364, 1);
    change(&mut d);
    for (row, start, len) in [(0, 80, 120), (2, 208, 136), (3, 352, 96)] {
        let sum = d[start..start + len].iter().map(|b| *b as usize).sum();
        half(&mut d, dir + row * 8, start);
        half(&mut d, dir + row * 8 + 2, sum);
        half(&mut d, dir + row * 8 + 4, len);
    }
    let sum = d[10..448].iter().map(|b| *b as usize).sum();
    half(&mut d, 8, sum);
    d
}
#[test]
fn amd_vcn_ip_discovery() {
    assert_eq!(ipd::TMR_OFFSET, 65536);
    for wide in [false, true] {
        let mut d = discovery(wide, |_| {});
        let found = ipd::parse(&d).unwrap();
        assert_eq!(found.ip, (3, 1, 2));
        assert_eq!(found.base_dw, [0x7800, 0x7e00, 0x02403000]);
        assert!(!found.decode_disabled);
        for n in 0..448 {
            assert!(ipd::parse(&d[..n]).is_err());
        }
        d[164] ^= 1;
        assert_eq!(ipd::parse(&d), Err(DiscoveryError::Checksum));
        let sum = d[10..448].iter().map(|b| *b as usize).sum();
        half(&mut d, 8, sum);
        assert_eq!(ipd::parse(&d), Err(DiscoveryError::Checksum));
        assert!(
            ipd::parse(&discovery(wide, |d| d[170] |= 0x40))
                .unwrap()
                .decode_disabled
        );
        for (off, value, err) in [
            (170, 0x82, DiscoveryError::EncodeDisabled),
            (170, 1, DiscoveryError::Version),
            (216, 12, DiscoveryError::Harvest),
            (372, 8, DiscoveryError::CodecDisabled),
            (166, 1, DiscoveryError::Topology),
            (167, 0xff, DiscoveryError::Bounds),
            (96, 4, DiscoveryError::Bounds),
        ] {
            assert_eq!(ipd::parse(&discovery(wide, |d| d[off] = value)), Err(err));
        }
    }
    assert_eq!(
        ipd::parse(&discovery(false, |d| d[171] = 1)),
        Err(DiscoveryError::Harvest)
    );
}

#[path = "amd_vcn/boot.rs"]
mod boot_tests;
#[path = "amd_vcn/smu.rs"]
mod smu_tests;

#[test]
fn discovery_waits_only_for_selected_hardware_and_has_two_deadlines() {
    use ipd::{readiness, Startup::*};
    for (word, expected) in [(0, Pending), (0x80000000, Ready), (u32::MAX, Inaccessible)] {
        assert_eq!(readiness(|| word, || panic!(), 0), expected);
    }
    let mut t = u64::MAX - 1000;
    let mut slow = || {
        t = t.wrapping_add(1000);
        t
    };
    let mut reads = 0;
    assert_eq!(
        readiness(
            || {
                reads += 1;
                if reads > 80 {
                    1 << 31
                } else {
                    0
                }
            },
            &mut slow,
            1_000_000
        ),
        Ready
    );
    assert_eq!(reads, 81);
    let mut lost = [0, 0, u32::MAX].into_iter();
    assert_eq!(
        readiness(|| lost.next().unwrap(), &mut slow, 1_000_000),
        Inaccessible
    );
    let mut reads = 0;
    assert_eq!(
        readiness(
            || {
                reads += 1;
                0
            },
            &mut slow,
            1_000_000
        ),
        Timeout
    );
    assert_eq!(reads, 1001);
    let mut reads = 0;
    assert_eq!(
        readiness(
            || {
                reads += 1;
                0
            },
            || 30,
            1_000_000
        ),
        Timeout
    );
    assert_eq!(reads, 1);
    let mut reset = [1000, 100].into_iter();
    assert_eq!(
        readiness(|| 0, || reset.next().unwrap(), 1_000_000),
        Timeout
    );
}
