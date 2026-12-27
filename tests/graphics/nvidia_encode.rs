//! Offline RM transcript and C9B7 packet tests. No GPU is accessed.
//! rustc +stable --edition 2021 --test tests/graphics/nvidia_encode.rs -o /tmp/nvenc-test
#[path = "../../drivers/gpu/nvidia/encode.rs"]
mod nvenc;
use nvenc::{Binding, Channel, Encoder, Error, Queue, Submit};
use std::sync::{Arc, Mutex};

const VA: u64 = 0x12_3456_0000;
const ADA: u16 = 0x2684;
const GB: u16 = 0x2b85;
const OUT: usize = 4512;
type Log = Arc<Mutex<Vec<&'static str>>>;

fn word(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(b[off..off + 4].try_into().unwrap())
}
fn set(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    MissingEngine,
    Oversized,
    NoVideo,
    Allocate,
    Token,
    Schedule,
    Timeout,
    Fence,
    Stale,
    Ucode,
    Bits,
    Offset,
    Last,
    Nalu,
    Free,
}

struct Fixture {
    b: Binding,
    bytes: Vec<u8>,
    fault: Fault,
    log: Log,
}

fn fixture(device: u16, fault: Fault) -> (Fixture, Log) {
    let log = Log::default();
    let b = Binding {
        vendor: 0x10de,
        device,
        instance: 1,
        device_handle: 1,
        subdevice: 2,
        group: 3,
        channel: 4,
        encoder: 5,
        context_share: 6,
        vaspace: 7,
        userd: 8,
        notifier: 9,
        workspace_va: VA,
    };
    let size = if device == ADA {
        nvenc::workspace_size(ADA, 16, 16).unwrap()
    } else {
        0x3000
    };
    (
        Fixture {
            b,
            bytes: vec![0x5a; size],
            fault,
            log: log.clone(),
        },
        log,
    )
}

impl Fixture {
    fn record(&self, s: &'static str) {
        self.log.lock().unwrap().push(s);
    }
    fn classes(&self) -> [u32; 3] {
        if self.b.device == GB {
            [0xc761, 0xca6f, 0xcfb7]
        } else {
            [0xc561, 0xc56f, 0xc9b7]
        }
    }
}

impl Queue for Fixture {
    fn binding(&self) -> Binding {
        self.b
    }
    fn workspace(&mut self) -> &mut [u8] {
        &mut self.bytes
    }
    fn control(&mut self, obj: u32, cmd: u32, buf: &mut [u8]) -> Result<(), Error> {
        match (obj, cmd) {
            (1, 0x800292) => {
                self.record("classes");
                assert_eq!(buf.len(), 404);
                set(
                    buf,
                    0,
                    match self.fault {
                        Fault::Oversized => 201,
                        Fault::NoVideo => 2,
                        _ => 3,
                    },
                );
                for (i, c) in self.classes().iter().enumerate() {
                    set(buf, 4 + i * 4, *c);
                }
            }
            (2, 0x20800170) => {
                self.record("engines");
                assert_eq!(buf.len(), 340);
                set(buf, 0, 1);
                set(
                    buf,
                    4,
                    if self.fault == Fault::MissingEngine {
                        0x1b
                    } else {
                        0x1c
                    },
                );
            }
            (1, 0x801b02) => {
                self.record("caps");
                assert_eq!(buf, &[0, 0, 0, 0, 1, 0, 0, 0]);
                buf[..4].copy_from_slice(&[4, 5, 6, 7]);
            }
            (4, 0xc36f0108) => {
                self.record("token");
                assert_eq!(buf.len(), 4);
                if self.fault == Fault::Token {
                    return Err(Error::Device);
                }
                set(buf, 0, 0xfedcba98);
            }
            (4, 0xa06f0103) => {
                if buf == [1, 0, 0] {
                    self.record("enable");
                    if self.fault == Fault::Schedule {
                        return Err(Error::Device);
                    }
                } else {
                    assert_eq!(buf, &[0, 0, 0]);
                    self.record("disable");
                }
            }
            _ => panic!("unsupported RM command"),
        }
        Ok(())
    }
    fn alloc(&mut self, parent: u32, object: u32, class: u32, buf: &mut [u8]) -> Result<(), Error> {
        match (parent, object) {
            (3, 4) => {
                self.record("channel");
                assert_eq!(class, self.classes()[1]);
                let mut expected = [0u8; 368];
                for (off, v) in [
                    (0, 9),
                    (8, 0x34560000),
                    (12, 0x12),
                    (16, 64),
                    (20, 0xc0),
                    (24, 6),
                    (28, 7),
                    (32, 8),
                    (128, 0x1c),
                    (136, 1),
                ] {
                    set(&mut expected, off, v);
                }
                assert_eq!(buf, &expected);
            }
            (4, 5) => {
                self.record("video");
                assert_eq!(class, self.classes()[2]);
                assert_eq!(buf, &[12, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
                if self.fault == Fault::Allocate {
                    return Err(Error::Device);
                }
            }
            _ => panic!("invalid object hierarchy"),
        }
        Ok(())
    }
    fn free(&mut self, object: u32) -> Result<(), Error> {
        self.record(match object {
            4 => "free channel",
            5 => "free video",
            _ => panic!(),
        });
        if self.fault == Fault::Free {
            return Err(Error::Device);
        }
        Ok(())
    }
    fn quarantine(&mut self) {
        self.record("quarantine");
    }
    fn publish_and_wait(&mut self, s: Submit) -> Result<(), Error> {
        self.record("submit");
        let p = s.sequence;
        assert_eq!(
            (s.token, s.put, s.fence_offset, s.timeout_us),
            (0xfedcba98, p % 64, 0x2000, 100000)
        );
        let m = &mut self.bytes;
        let key = m[0x3000 + 424] == 0x3c;
        assert_eq!(word(m, 0x3000), 0xc9b70006);
        assert_eq!(word(m, 0x3000 + 100), 0x10092042);
        assert_eq!(word(m, 0x3000 + 108), 64);
        assert_eq!(word(m, 0x3000 + 396), 512);
        assert_eq!(word(m, 0x3000 + 400), 640);
        assert_eq!(word(m, 0x3000 + 404), 832);
        assert_eq!(word(m, 0x3000 + 408), 960);
        assert_eq!(word(m, 0x3000 + 412), 4096);
        assert_eq!(word(m, 0x3000 + 416), 4448);
        assert_eq!(word(m, 0x3000 + 512), 1 | (26 << 19));
        assert_eq!(word(m, 0x2000), 0);
        assert_eq!(word(m, 0x4000), 0);
        for off in [4, 36, 68] {
            assert_eq!(word(m, 0x3000 + off), 0x000f000f);
            assert_eq!(word(m, 0x3000 + off + 4), 0x01000100);
            assert_eq!(word(m, 0x3000 + off + 28), 128);
        }
        // A 16x16 red image in a padded source with stride 17.
        assert_eq!(m[0x7000..0x7100], [54; 256]);
        for uv in m[0x8000..0x8080].chunks_exact(2) {
            assert_eq!(uv, &[99, 255]);
        }
        let (recon, reference) = if p & 1 != 0 {
            (0x12345690, 0x123456b0)
        } else {
            (0x123456b0, 0x12345690)
        };
        let mut words = vec![
            0x20010000,
            0xc9b7,
            0x20010080,
            1,
            0x200201c0,
            3,
            p,
            0x200101c4,
            0x12345630,
            0x200301c6,
            0x12345640,
            0x123456d0,
            0x12345650,
            0x200301cb,
            0x12345660,
            recon,
            0x12345670,
            0x200101d0,
            0x12345680,
            0x200101d3,
            recon + 0x10,
        ];
        if !key {
            words.extend([0x20010100, reference, 0x20010110, reference + 0x10]);
        }
        words.extend([0x20030090, 0x12, 0x34562000, p, 0x200200c0, 0, 0]);
        for (i, &w) in words.iter().enumerate() {
            assert_eq!(word(m, 0x1000 + i * 4), w, "dword {i}");
        }
        let slot = (p as usize - 1) % 64;
        assert_eq!(word(m, slot * 8), 0x34561000);
        assert_eq!(word(m, slot * 8 + 4), 0x12 | ((words.len() as u32) << 10));
        if self.fault == Fault::Timeout {
            return Err(Error::Timeout);
        }
        // Recorded syntax fixture for a red I_PCM frame and a skipped P
        // macroblock. This models DMA output only. No hardware is emulated.
        let slice = if key {
            let mut v = vec![0, 0, 0, 1, 0x65, 0xb8, 0x4a, 0x0d, 0];
            v.extend([54; 256]);
            v.extend([99; 64]);
            v.extend([255; 64]);
            v.push(0x80);
            v
        } else {
            vec![0, 0, 0, 1, 0x41, 0xe2, 0x29, 0x40]
        };
        let n = slice.len();
        m[0xd000..0xd000 + n].copy_from_slice(&slice);
        set(m, 0x2000, p);
        set(m, 0x4000, p);
        set(m, 0x4008, n as u32 * 8);
        set(m, 0x4010, 0x10000 | if key { 3 } else { 0 });
        set(m, 0x4024, n as u32 - 1);
        match self.fault {
            Fault::Fence => set(m, 0x2000, p - 1),
            Fault::Stale => set(m, 0x4000, p - 1),
            Fault::Ucode => set(m, 0x4004, 0x800),
            Fault::Bits => set(m, 0x4008, 0xfffffff8),
            Fault::Offset => set(m, 0x4020, 1),
            Fault::Last => set(m, 0x4024, n as u32),
            Fault::Nalu => m[0xd004] = 0x41,
            _ => (),
        }
        Ok(())
    }
}
fn pixels() -> Vec<u32> {
    let mut pixels = vec![0xff0000u32; 17 * 16 - 1];
    for y in 0..15 {
        pixels[y * 17 + 16] = 0;
    }
    pixels
}

#[test]
fn generation_and_channel_are_separate_from_firmware_abi() {
    assert!(nvenc::supports(GB) && nvenc::supports(ADA) && !nvenc::supports(0x1234));
    let (q, log) = fixture(GB, Fault::None);
    assert!(matches!(Encoder::new(q, 16, 16), Err(Error::Unsupported)));
    assert!(log.lock().unwrap().is_empty());
    let (q, log) = fixture(GB, Fault::None);
    let channel = Channel::open(q).unwrap();
    assert_eq!(channel.classes.nvenc, 0xcfb7);
    assert_eq!(channel.caps, [4, 5, 6, 7]);
    drop(channel);
    assert_eq!(
        *log.lock().unwrap(),
        [
            "classes",
            "engines",
            "caps",
            "channel",
            "video",
            "token",
            "free video",
            "free channel"
        ]
    );
}

#[test]
fn reject_invalid_bindings_before_rm_calls() {
    for j in 0..6 {
        let (mut q, log) = fixture(ADA, Fault::None);
        match j {
            0 => q.b.notifier = 0,
            1 => q.b.userd = 3,
            2 => q.b.workspace_va = 0x100,
            3 => q.b.workspace_va = (1 << 40) - 4096,
            4 => q.b.vendor = 0x1002,
            _ => q.b.instance = 4,
        }
        assert!(Channel::open(q).is_err());
        assert!(log.lock().unwrap().is_empty());
    }
    for (w, h) in [(0, 16), (16, 15), (4096, 4096), (65535, 65535)] {
        assert!(nvenc::workspace_size(ADA, w, h).is_err());
    }
    assert!(nvenc::workspace_size(ADA, 4096, 2160).is_ok());
    let (mut q, log) = fixture(ADA, Fault::None);
    q.bytes.pop();
    assert!(matches!(Encoder::new(q, 16, 16), Err(Error::Invalid)));
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn partial_initialization_releases_only_live_handles() {
    for (f, tail) in [
        (Fault::Oversized, &["classes"][..]),
        (Fault::NoVideo, &["classes"]),
        (Fault::MissingEngine, &["classes", "engines"]),
        (Fault::Allocate, &["video", "free channel"]),
        (Fault::Token, &["token", "free video", "free channel"]),
        (
            Fault::Schedule,
            &["enable", "disable", "free video", "free channel"],
        ),
    ] {
        let (q, log) = fixture(ADA, f);
        assert!(Encoder::new(q, 16, 16).is_err());
        assert!(log.lock().unwrap().ends_with(tail));
    }
}

#[test]
fn pushes_reference_swap_wrap_and_close() {
    let (q, log) = fixture(ADA, Fault::None);
    let mut e = Encoder::new(q, 16, 16).unwrap();
    let mut b = [0u8; OUT];
    for i in 0..66 {
        let n = e.encode(&pixels(), 17, i == 64, &mut b).unwrap();
        if i == 0 || i == 64 {
            assert_eq!(n, 417);
            assert_eq!(
                b[..23],
                [
                    0, 0, 0, 1, 0x67, 66, 0xc0, 32, 0xda, 0x7a, 0x6e, 2, 2, 2, 4, 0, 0, 0, 1, 0x68,
                    0xce, 0x3c, 0x80
                ]
            );
        } else {
            assert_eq!(n, 8);
            assert_eq!(b[4], 0x41);
        }
    }
    e.close().unwrap();
    e.close().unwrap();
    assert_eq!(e.encode(&pixels(), 17, true, &mut b), Err(Error::Closed));
    drop(e);
    let log = log.lock().unwrap();
    assert!(log.ends_with(&["disable", "free video", "free channel"]));
    assert_eq!(log.iter().filter(|&&e| e == "free channel").count(), 1);
}

#[test]
fn no_submission_for_invalid_input_or_destination() {
    let (q, log) = fixture(ADA, Fault::None);
    let mut e = Encoder::new(q, 16, 16).unwrap();
    let mut b = [0u8; OUT];
    for stride in [15, 18, usize::MAX] {
        assert_eq!(
            e.encode(&pixels(), stride, true, &mut b),
            Err(Error::Invalid)
        );
    }
    assert_eq!(
        e.encode(&pixels(), 17, true, &mut b[1..]),
        Err(Error::Invalid)
    );
    assert!(!log.lock().unwrap().contains(&"submit"));
}

#[test]
fn corrupt_dma_results_never_reach_client() {
    for f in [
        Fault::Fence,
        Fault::Stale,
        Fault::Ucode,
        Fault::Bits,
        Fault::Offset,
        Fault::Last,
        Fault::Nalu,
    ] {
        let (q, _) = fixture(ADA, f);
        let mut e = Encoder::new(q, 16, 16).unwrap();
        let mut out = [0x55; OUT];
        assert!(e.encode(&pixels(), 17, true, &mut out).is_err());
        assert_eq!(out, [0x55; OUT]);
        assert_eq!(e.encode(&pixels(), 17, true, &mut out), Err(Error::Closed));
    }
}

#[test]
fn quarantine_on_timeout_or_failed_teardown() {
    for f in [Fault::Timeout, Fault::Free] {
        let (q, log) = fixture(ADA, f);
        let mut e = Encoder::new(q, 16, 16).unwrap();
        if f == Fault::Timeout {
            assert_eq!(
                e.encode(&pixels(), 17, true, &mut [0; OUT]),
                Err(Error::Timeout)
            );
        } else {
            assert_eq!(e.close(), Err(Error::Device));
        }
        drop(e);
        let log = log.lock().unwrap();
        assert_eq!(log.last(), Some(&"quarantine"));
        assert!(!log.contains(&"free channel"));
        assert_eq!(log.iter().filter(|&&e| e == "quarantine").count(), 1);
    }
}

#[test]
fn ffmpeg_validates_native_sps_pps_with_known_slice_data() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let (q, _) = fixture(ADA, Fault::None);
    let mut e = Encoder::new(q, 16, 16).unwrap();
    let mut b = [0u8; OUT];
    let mut stream = Vec::new();
    for _ in 0..2 {
        let n = e.encode(&pixels(), 17, false, &mut b).unwrap();
        stream.extend_from_slice(&b[..n]);
    }
    let decoder = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-xerror",
            "-threads",
            "1",
            "-f",
            "h264",
            "-i",
            "pipe:0",
            "-pix_fmt",
            "yuvj420p",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn();
    let mut decoder = match decoder {
        // Only this check needs it, and not every computer has it.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return println!("skipped, ffmpeg is missing"),
        decoder => decoder.unwrap(),
    };
    decoder.stdin.take().unwrap().write_all(&stream).unwrap();
    let decoded = decoder.wait_with_output().unwrap();
    assert!(decoded.status.success());
    assert_eq!(decoded.stdout.len(), 768);
    for f in decoded.stdout.chunks_exact(384) {
        assert_eq!(f[..256], [54; 256]);
        assert_eq!(f[256..320], [99; 64]);
        assert_eq!(f[320..], [255; 64]);
    }
}

mod rpc {
    use super::nvenc::rpc::{init_command, Counters, Ring, Side, Transport, PAGE};
    use super::{set, word, Error, Log};

    #[derive(PartialEq, Eq, Clone, Copy)]
    enum Fault {
        None,
        Timeout,
        BrokenHeader,
        Full,
        BadChecksum,
        WrongObject,
        WrongFunction,
        BadSize,
        WrongSequence,
        Pending,
        BadQueueSeq,
        RmError,
        Unavailable,
        Private,
        Boot,
        BadBoot,
        SilentBoot,
        RejectGroup,
        WrongVa,
        MapDenied,
        UnmapDenied,
    }
    struct Memory {
        cpu: Vec<u8>,
        gpu: Vec<u8>,
        numbers: Counters,
        rx: u32,
        fault: Fault,
        log: Log,
        time: u64,
    }

    fn ring(fault: Fault) -> (Transport<Memory>, Log) {
        let log = Log::default();
        let mut cpu = vec![0xaa; 5 * PAGE];
        let mut gpu = vec![0xbb; 6 * PAGE];
        init_command(&mut cpu).unwrap();
        init_command(&mut gpu).unwrap();
        assert_eq!(
            (word(&cpu, 4), word(&cpu, 8), word(&cpu, 12)),
            (20480, 4096, 4)
        );
        assert_eq!(
            (word(&cpu, 20), word(&cpu, 24), word(&cpu, 28)),
            (1, 32, 4096)
        );
        assert!(cpu[32..].iter().all(|&b| b == 0));
        set(&mut cpu, 16, 3);
        set(&mut gpu, 32, if fault == Fault::Full { 0 } else { 3 });
        set(&mut cpu, 32, 4);
        set(&mut gpu, 16, 4);
        if fault == Fault::BrokenHeader {
            set(&mut gpu, 28, 0xfffff000);
        }
        let mut m = Memory {
            cpu,
            gpu,
            numbers: Counters {
                tx: u32::MAX,
                rx: 41,
            },
            rx: 41,
            log: log.clone(),
            fault,
            time: 0,
        };
        if matches!(fault, Fault::Boot | Fault::BadBoot | Fault::SilentBoot) {
            set(&mut m.cpu, 16, 2);
            set(&mut m.cpu, 32, 0);
            set(&mut m.gpu, 16, 0);
            set(&mut m.gpu, 32, 2);
            m.numbers = Counters { tx: 2, rx: 0 };
            m.rx = 0;
            if fault != Fault::SilentBoot {
                let mut event = vec![0; PAGE];
                set(&mut event, 40, 1);
                set(&mut event, 48, 0x03000000);
                set(&mut event, 52, 0x43505256);
                set(&mut event, 56, 32);
                set(
                    &mut event,
                    60,
                    if fault == Fault::Boot { 0x1001 } else { 103 },
                );
                m.reply(event, true);
            }
        }
        (Transport::new(m, 0xdead).unwrap(), log)
    }

    fn sum(data: &[u8]) -> u32 {
        let mut xor = [0u8; 4];
        for (i, &b) in data.iter().enumerate() {
            xor[i % 4] ^= b;
        }
        u32::from_le_bytes(xor)
    }
    impl Memory {
        fn record(&self, s: &'static str) {
            self.log.lock().unwrap().push(s);
        }
        fn reply(&mut self, mut buf: Vec<u8>, event: bool) {
            let mut slot = word(&self.gpu, 16);
            set(&mut buf, 36, self.rx);
            self.rx = self.rx.wrapping_add(1);
            set(&mut buf, 32, 0);
            set(&mut buf, 64, 0);
            set(&mut buf, 68, 0x5678);
            if !event {
                match self.fault {
                    Fault::WrongObject => set(&mut buf, 84, 0xabcd),
                    Fault::WrongFunction => set(&mut buf, 60, 10),
                    Fault::BadSize => set(&mut buf, 56, u32::MAX),
                    Fault::WrongSequence => set(&mut buf, 72, 123),
                    Fault::BadQueueSeq => set(&mut buf, 36, self.rx),
                    Fault::RmError => set(&mut buf, 92, 0x61),
                    Fault::Pending => set(&mut buf, 64, u32::MAX),
                    Fault::Unavailable => set(&mut buf, 64, 0xff100009),
                    _ => (),
                }
            }
            let check = sum(&buf);
            set(&mut buf, 32, check);
            if !event && self.fault == Fault::BadChecksum {
                buf[104] ^= 1;
            }
            for chunk in buf.chunks_exact(PAGE) {
                let pos = (slot as usize + 1) * PAGE;
                self.gpu[pos..pos + PAGE].copy_from_slice(chunk);
                slot = (slot + 1) % 5;
            }
            set(&mut self.gpu, 16, slot);
        }
    }
    impl Ring for Memory {
        fn acquire(&mut self) -> Result<Counters, Error> {
            self.record("acquire");
            Ok(self.numbers)
        }
        fn release(&mut self, c: Counters) {
            assert_eq!(self.rx, c.rx);
            if self.fault == Fault::Boot {
                assert_eq!((c.tx, c.rx), (2, 1));
                assert_eq!(word(&self.cpu, 32), 1);
            } else {
                assert_eq!(c.tx, self.numbers.tx.wrapping_add(1));
            }
            self.numbers = c;
            self.record("release");
        }
        fn quarantine(&mut self) {
            self.record("quarantine");
        }
        fn size(&self, side: Side) -> usize {
            if side == Side::Command {
                self.cpu.len()
            } else {
                self.gpu.len()
            }
        }
        fn read(&mut self, side: Side, off: usize, b: &mut [u8]) -> Result<(), Error> {
            let v = if side == Side::Command {
                &self.cpu
            } else {
                &self.gpu
            };
            b.copy_from_slice(&v[off..off + b.len()]);
            Ok(())
        }
        fn write(&mut self, off: usize, b: &[u8]) -> Result<(), Error> {
            assert!(off == 16 || off == 32 || off >= PAGE && off % PAGE == 0);
            self.cpu[off..off + b.len()].copy_from_slice(b);
            Ok(())
        }
        fn now_us(&self) -> u64 {
            self.time
        }
        fn wait(&mut self, until: u64) -> Result<(), Error> {
            self.time = until;
            Ok(())
        }
        fn event(&mut self, id: u32, data: &[u8]) -> Result<(), Error> {
            assert_eq!((id, data), (0x1001, &[9, 8, 7][..]));
            self.record("event");
            Ok(())
        }
        fn notify(&mut self) -> Result<(), Error> {
            let mut slot = word(&self.gpu, 32);
            let mut b = Vec::new();
            while slot != word(&self.cpu, 16) {
                let pos = (slot as usize + 1) * PAGE;
                b.extend_from_slice(&self.cpu[pos..pos + PAGE]);
                slot = (slot + 1) % 4;
            }
            set(&mut self.gpu, 32, slot);
            assert_eq!(sum(&b), 0);
            assert_eq!(word(&b, 36), self.numbers.tx);
            assert_eq!(word(&b, 40) as usize, b.len() / PAGE);
            assert_eq!(&b[48..56], &[0, 0, 0, 3, b'V', b'R', b'P', b'C']);
            assert_eq!(word(&b, 64), u32::MAX);
            assert_eq!(word(&b, 68), u32::MAX);
            assert_eq!(word(&b, 72), self.numbers.tx);
            assert_eq!(word(&b, 80), 0xdead);
            let end = 48 + word(&b, 56) as usize;
            assert!(b[end..].iter().all(|&v| v == 0));
            match word(&b, 60) {
                76 if word(&b, 88) == 0x20801228 => {
                    assert_eq!((word(&b, 84), end), (2, 104 + 488));
                    assert_eq!(word(&b, 104), 4);
                    for (i, (key, val)) in [(12, 0x0a04), (20, 12), (23, 8), (32, 2)]
                        .into_iter()
                        .enumerate()
                    {
                        assert_eq!(word(&b, 108 + i * 8), key);
                        set(&mut b, 112 + i * 8, val);
                    }
                    self.record("topology");
                }
                76 => {
                    assert_eq!((word(&b, 84), word(&b, 88)), (4, 0xc36f0108));
                    assert_eq!(104 + word(&b, 96) as usize, end);
                    assert_eq!(word(&b, 100), 0);
                    b[104..end].fill(0x71);
                    self.record("control");
                }
                4 => {
                    assert_eq!((end, word(&b, 84), word(&b, 92)), (144, 1, 0x3e));
                    let index = word(&b, 88) - 7;
                    assert!(index < 5);
                    let flags = match index {
                        0 => 0x401000,
                        2 => 0x81000,
                        _ => 0x1000,
                    };
                    assert_eq!(word(&b, 96), flags);
                    assert_eq!(word(&b, 112), 4096);
                    assert_eq!(word(&b, 120), 1);
                    assert_eq!(word(&b, 128), 1 << 16);
                    assert_eq!(word(&b, 136), 0x800000 + index);
                    self.record("memory");
                }
                op @ (14 | 15) => {
                    let index = word(&b, 92) - 7;
                    assert!(matches!(index, 0 | 3 | 4));
                    assert_eq!((word(&b, 84), word(&b, 88)), (1, 6));
                    let address = 0x800000 + index * 4096;
                    if op == 14 {
                        assert_eq!(end, 136);
                        assert_eq!(word(&b, 104), 4096);
                        assert_eq!(word(&b, 112), if index == 0 { 0x8111 } else { 0x8110 });
                        assert_eq!(word(&b, 120), address);
                        if self.fault == Fault::WrongVa {
                            set(&mut b, 120, address + 4096);
                        }
                        if self.fault == Fault::MapDenied {
                            set(&mut b, 128, 0x61);
                        }
                        self.record("map");
                    } else {
                        assert_eq!(end, 120);
                        assert_eq!(word(&b, 104), address);
                        if self.fault == Fault::UnmapDenied {
                            set(&mut b, 112, 0x61);
                        }
                        self.record("unmap");
                    }
                }
                103 if matches!(
                    self.fault,
                    Fault::Private
                        | Fault::RejectGroup
                        | Fault::WrongVa
                        | Fault::MapDenied
                        | Fault::UnmapDenied
                ) =>
                {
                    let (parent, handle, class) = (word(&b, 84), word(&b, 88), word(&b, 92));
                    let (label, len) = match (parent, handle, class) {
                        (0xdead, 0xdead, 0) => {
                            assert_eq!(word(&b, 112), 0xdead);
                            assert_eq!(word(&b, 116), u32::MAX);
                            ("client", 120)
                        }
                        (0xdead, 1, 0x80) => {
                            assert_eq!(word(&b, 116), 0xdead);
                            ("device", 56)
                        }
                        (1, 2, 0x2080) => ("subdevice", 4),
                        (1, 3, 0x90f1) => {
                            assert_eq!(word(&b, 112), 0);
                            ("vaspace", 48)
                        }
                        (1, 4, 0xa06c) => {
                            assert_eq!(word(&b, 120), 3);
                            if self.fault == Fault::RejectGroup {
                                set(&mut b, 96, 0x61);
                            }
                            ("group", 20)
                        }
                        (4, 5, 0x9067) => {
                            assert_eq!(word(&b, 112), 3);
                            assert_eq!(word(&b, 116), 1);
                            ("share", 12)
                        }
                        (1, 6, 0x70) => {
                            assert_eq!(
                                (word(&b, 120), word(&b, 124), word(&b, 128)),
                                (u32::MAX, 255, 3)
                            );
                            ("virtual", 24)
                        }
                        _ => panic!("invalid private RM hierarchy"),
                    };
                    assert_eq!(word(&b, 100), len);
                    assert_eq!(end, 112 + len as usize);
                    self.record(label);
                }
                10 if matches!(
                    self.fault,
                    Fault::Private
                        | Fault::RejectGroup
                        | Fault::WrongVa
                        | Fault::MapDenied
                        | Fault::UnmapDenied
                ) =>
                {
                    assert_eq!(word(&b, 84), 0);
                    self.record(match word(&b, 88) {
                        7..=11 => "-memory",
                        6 => "-virtual",
                        5 => "-share",
                        4 => "-group",
                        3 => "-vaspace",
                        2 => "-subdevice",
                        1 => "-device",
                        0xdead => "-client",
                        _ => panic!(),
                    });
                }
                103 => {
                    assert_eq!((word(&b, 84), word(&b, 88), word(&b, 92)), (3, 4, 0xc56f));
                    assert_eq!(word(&b, 100), 368);
                    assert_eq!(end, 480);
                    assert_eq!(&b[112..end], &[0x5a; 368]);
                    self.record("alloc");
                }
                10 => {
                    assert_eq!((word(&b, 84), word(&b, 88), end), (0, 4, 96));
                    self.record("free");
                }
                _ => panic!(),
            }
            if self.fault == Fault::Timeout {
                return Ok(());
            }
            let mut event = vec![0; PAGE];
            set(&mut event, 40, 1);
            set(&mut event, 48, 0x03000000);
            set(&mut event, 52, 0x43505256);
            set(&mut event, 56, 35);
            set(&mut event, 60, 0x1001);
            event[80..83].copy_from_slice(&[9, 8, 7]);
            self.reply(event, true);
            self.reply(b, false);
            Ok(())
        }
    }

    #[test]
    fn waits_for_firmware_event_before_client_creation() {
        for fault in [Fault::Boot, Fault::BadBoot, Fault::SilentBoot] {
            let (mut t, log) = ring(fault);
            let result = t.wait_for_init();
            if fault == Fault::Boot {
                assert_eq!(result, Ok(()));
                assert_eq!(*log.lock().unwrap(), ["acquire", "release"]);
            } else {
                assert_eq!(
                    result,
                    Err(if fault == Fault::BadBoot {
                        Error::Device
                    } else {
                        Error::Timeout
                    })
                );
                assert_eq!(t.wait_for_init(), Err(Error::Closed));
                assert_eq!(*log.lock().unwrap(), ["acquire", "quarantine"]);
            }
        }
    }

    #[test]
    fn private_memory_uses_iovas_and_fixed_gpu_addresses() {
        use super::nvenc::rpc::{
            context::{Graphics, Handles},
            memory::{Mappings, Region},
        };
        for fault in [
            Fault::Private,
            Fault::MapDenied,
            Fault::WrongVa,
            Fault::UnmapDenied,
        ] {
            let (t, log) = ring(fault);
            let mut ctx = Graphics::open(
                t,
                Handles {
                    device: 1,
                    subdevice: 2,
                    vaspace: 3,
                    group: 4,
                    share: 5,
                },
            )
            .unwrap();
            assert_eq!(ctx.blackwell_tpcs().unwrap(), 96);
            let regions = core::array::from_fn(|i| Region {
                handle: 7 + i as u32,
                bytes: 4096,
                io: (0x800000 + i as u64) * 4096,
                va: matches!(i, 0 | 3 | 4).then_some(0x800000 + i as u64 * 4096),
                notifier: i == 2,
                read_only: i == 0,
            });
            for bad in [
                Region {
                    io: regions[0].io,
                    ..regions[4]
                },
                Region {
                    va: regions[0].va,
                    ..regions[4]
                },
                Region {
                    io: 1 << 47,
                    ..regions[4]
                },
                Region {
                    handle: 4,
                    ..regions[4]
                },
                Region {
                    va: Some(1 << 40),
                    ..regions[4]
                },
            ] {
                let mut invalid = regions;
                invalid[4] = bad;
                assert_eq!(
                    unsafe { Mappings::open(&mut ctx, 6, invalid) }.err(),
                    Some(Error::Invalid)
                );
            }
            // In-memory peer, no address can be published to hardware.
            let result = unsafe { Mappings::open(&mut ctx, 6, regions) };
            if fault == Fault::UnmapDenied {
                assert_eq!(result.unwrap().close(&mut ctx), Err(Error::Device));
                assert!(ctx.client().is_none());
                drop(ctx);
                let log = log.lock().unwrap();
                assert!(log.contains(&"unmap") && log.iter().all(|s| !s.starts_with('-')));
                continue;
            } else if fault == Fault::Private {
                result.unwrap().close(&mut ctx).unwrap();
            } else {
                assert_eq!(result.err(), Some(Error::Device));
            }
            drop(ctx);
            let log = log.lock().unwrap();
            let count = |name| log.iter().filter(|&&s| s == name).count();
            assert_eq!(count("virtual"), 1);
            assert_eq!(count("memory"), if fault == Fault::Private { 5 } else { 1 });
            assert_eq!(count("map"), if fault == Fault::Private { 3 } else { 1 });
            assert_eq!(count("unmap"), if fault == Fault::Private { 3 } else { 0 });
            assert_eq!(
                count("-memory"),
                if fault == Fault::WrongVa {
                    0
                } else {
                    count("memory")
                }
            );
            assert_eq!(count("-virtual"), usize::from(fault != Fault::WrongVa));
            assert_eq!(count("-client"), usize::from(fault != Fault::WrongVa));
        }
    }

    #[test]
    fn private_graphics_client_lifetime() {
        use super::nvenc::rpc::context::{Graphics, Handles};
        let ids = Handles {
            device: 1,
            subdevice: 2,
            vaspace: 3,
            group: 4,
            share: 5,
        };
        let (t, log) = ring(Fault::Private);
        assert!(Graphics::open(t, Handles { device: 4, ..ids }).is_err());
        assert!(log.lock().unwrap().is_empty());
        let (t, log) = ring(Fault::Private);
        let mut g = Graphics::open(t, ids).unwrap();
        g.quarantine();
        assert_eq!(g.close(), Err(Error::Closed));
        assert!(g.client().is_none());
        drop(g);
        assert!(log.lock().unwrap().iter().all(|s| !s.starts_with('-')));
        for fault in [Fault::Private, Fault::RejectGroup] {
            let (t, log) = ring(fault);
            let result = Graphics::open(t, ids);
            if fault == Fault::Private {
                let mut g = result.unwrap();
                assert_eq!(g.handles().group, 4);
                assert!(!g.unused(2));
                assert!(g.unused(99));
                assert!(g.client().is_some());
                g.close().unwrap();
                assert!(g.client().is_none());
            } else {
                assert_eq!(result.err(), Some(Error::Device));
            }
            let trace: Vec<_> = log
                .lock()
                .unwrap()
                .iter()
                .copied()
                .filter(|s| !matches!(*s, "acquire" | "event" | "release"))
                .collect();
            let mut expected = vec!["client", "device", "subdevice", "vaspace", "group"];
            if fault == Fault::Private {
                expected.extend(["share", "-share", "-group"]);
            }
            expected.extend(["-vaspace", "-subdevice", "-device", "-client"]);
            assert_eq!(trace, expected);
        }
    }

    #[test]
    fn v3_payloads_wrap_queues_and_dispatch_intervening_events() {
        fn send<T: Send + 'static>() {}
        send::<Transport<Memory>>();
        let (mut t, log) = ring(Fault::None);
        let mut multi = [0x55; 4096];
        t.control(4, 0xc36f0108, &mut multi).unwrap();
        assert_eq!(multi, [0x71; 4096]);
        t.alloc(3, 4, 0xc56f, &mut [0x5a; 368]).unwrap();
        t.free(4).unwrap();
        assert_eq!(
            *log.lock().unwrap(),
            [
                "acquire", "control", "event", "release", "acquire", "alloc", "event", "release",
                "acquire", "free", "event", "release"
            ]
        );
    }

    #[test]
    fn malformed_replies_and_deadlines_poison_the_lease() {
        for fault in [
            Fault::BrokenHeader,
            Fault::Timeout,
            Fault::Full,
            Fault::BadChecksum,
            Fault::BadSize,
            Fault::WrongFunction,
            Fault::WrongObject,
            Fault::WrongSequence,
            Fault::BadQueueSeq,
            Fault::Pending,
        ] {
            let (mut t, log) = ring(fault);
            let mut data = [9; 4];
            let failure = t.control(4, 0xc36f0108, &mut data).unwrap_err();
            if matches!(fault, Fault::Timeout | Fault::Full) {
                assert_eq!(failure, Error::Timeout);
            }
            assert_eq!(data, [9; 4]);
            assert_eq!(t.free(4), Err(Error::Closed));
            assert_eq!(log.lock().unwrap().last(), Some(&"quarantine"));
        }
    }

    #[test]
    fn firmware_and_rm_errors_never_copy_parameters_back() {
        for fault in [Fault::RmError, Fault::Unavailable] {
            let (mut t, log) = ring(fault);
            let mut data = [8; 4];
            let status = t.control(4, 0xc36f0108, &mut data).unwrap_err();
            assert_eq!(data, [8; 4]);
            let details = t.last_status().unwrap();
            assert_eq!(details.private, 0x5678);
            if fault == Fault::Unavailable {
                assert_eq!(status, Error::Unsupported);
            }
            if fault == Fault::RmError {
                assert_eq!(details.rm, 0x61);
            }
            assert_eq!(log.lock().unwrap().last(), Some(&"release"));
        }
    }
}

#[test]
fn asynchronous_boot_rpc_headers_checksum_and_registry_policy() {
    use nvenc::rpc::{boot_commands, init_command, PAGE};
    let info = [0x55; 928];
    let mut m = vec![0; 4 * PAGE];
    assert!(boot_commands(&mut m, &info).is_err());
    init_command(&mut m[..3 * PAGE]).unwrap();
    assert!(boot_commands(&mut m[..3 * PAGE], &info).is_err());
    init_command(&mut m).unwrap();
    let counters = boot_commands(&mut m, &info).unwrap();
    assert_eq!((counters.tx, counters.rx), (2, 0));
    assert_eq!(word(&m, 16), 2);
    for (i, function) in [72, 73].into_iter().enumerate() {
        let frame = &m[(1 + i) * PAGE..(2 + i) * PAGE];
        assert_eq!(word(frame, 36), i as u32);
        assert_eq!(word(frame, 40), 1);
        assert_eq!(word(frame, 48), 0x03000000);
        assert_eq!(&frame[52..56], b"VRPC");
        assert_eq!(word(frame, 60), function);
        assert_eq!(word(frame, 64), u32::MAX);
        assert_eq!(word(frame, 68), u32::MAX);
        assert_eq!(word(frame, 72), 0);
        let xor = (0..PAGE)
            .step_by(4)
            .fold(0, |sum, offset| sum ^ word(frame, offset));
        assert_eq!(xor, 0);
    }
    assert_eq!(word(&m, PAGE + 56), 960);
    assert_eq!(&m[PAGE + 80..PAGE + 1008], &info);
    let name = b"RMForcePcieConfigSave\0";
    let len = 24 + name.len();
    let r = &m[2 * PAGE + 80..];
    assert_eq!(word(&m, 2 * PAGE + 56), 32 + len as u32);
    assert_eq!(word(r, 0), len as u32);
    assert_eq!(word(r, 4), 1);
    assert_eq!(word(r, 8), 24);
    assert_eq!(word(r, 12), 1);
    assert_eq!(word(r, 16), 1);
    assert_eq!(word(r, 20), 4);
    assert_eq!(&r[24..len], name);
    assert!(r[len..].iter().all(|&b| b == 0));
    let before = m.clone();
    assert!(boot_commands(&mut m, &info).is_err());
    assert_eq!(m, before);
}
