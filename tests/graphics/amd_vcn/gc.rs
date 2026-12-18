//! Strict GPCOM recording transport. The test only uses ordinary memory.
use super::{
    boot::{
        self,
        gc::{self, Grant, Plan, FILES},
    },
    digest, put, word, Error, MC, MIB, PA, PAGE,
};
const STAGING: u64 = 17 * MIB;
const RING: u64 = 19 * MIB;
const COMMAND: u64 = RING + 4096;
const FENCE: u64 = COMMAND + 4096;
const EXPECTED: [(u32, usize); 11] = [
    (9, 0x8400),
    (3, 0x40380),
    (2, 0x40400),
    (1, 0x40400),
    (4, 0x1052c * 4),
    (22, 0x250),
    (20, 0x600),
    (21, 0x4480),
    (26, 0x10200),
    (48, 0x10200),
    (8, 0x6200),
];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    Overlap,
    Escape,
    WrongType,
    Denied,
    Timeout,
    ShortTmr,
    Autoload,
    StaleRlc,
    CpBusy,
    RlcFault,
}

struct Model {
    ctrl: Vec<u8>,
    last: Vec<u8>,
    seq: u32,
    fault: Fault,
    claimed: bool,
    lost: bool,
    ticks: std::cell::Cell<u64>,
}
impl Model {
    fn new(fault: Fault) -> Self {
        Self {
            ctrl: vec![],
            last: vec![],
            seq: 2,
            fault,
            claimed: false,
            lost: false,
            ticks: std::cell::Cell::new(0),
        }
    }
}

// SAFETY: uploads are private copies. All reads and writes are synchronous.
unsafe impl boot::Transport for Model {
    fn create_ring(&mut self, addr: u64) -> Result<(), Error> {
        assert_eq!(addr, MC + RING);
        assert_eq!(self.seq, 0);
        Ok(())
    }
    fn upload(&mut self, offset: u64, src: &[u8]) -> Result<(), Error> {
        assert!((self.seq < 2 || self.claimed) && !self.lost);
        if self.seq == 0
            && src.len() == PAGE
            && (offset == RING || offset == FENCE || offset == 16 * MIB)
        {
            return Ok(());
        }
        match offset {
            STAGING => self.last = src.to_vec(),
            COMMAND => self.ctrl = src.to_vec(),
            _ => {
                assert_eq!(offset, RING + 64 * self.seq as u64);
                assert_eq!(src.len(), 64);
                for (i, w) in [COMMAND as u32, 1, 0, FENCE as u32, 1, self.seq + 1]
                    .into_iter()
                    .enumerate()
                {
                    assert_eq!(word(src, 4 * i), w);
                }
            }
        }
        Ok(())
    }
    fn download(&mut self, offset: u64, out: &mut [u8]) -> Result<(), Error> {
        assert_eq!(offset, COMMAND);
        out.copy_from_slice(&self.ctrl);
        Ok(())
    }
    fn submit(&mut self, old: u32, next: u32, fence: u64, seq: u32) -> Result<(), Error> {
        assert_eq!(
            (old, next, fence, seq),
            (self.seq * 16, self.seq * 16 + 16, FENCE, self.seq + 1)
        );
        self.seq = seq;
        assert!(self.ctrl[864..].iter().all(|&b| b == 0));
        if seq == 1 {
            assert_eq!(word(&self.ctrl, 8), 32);
            assert_eq!(word(&self.ctrl, 36), 1536);
            put(&mut self.ctrl, 880, 8 << 20);
            return Ok(());
        }
        if seq == 2 {
            assert_eq!(word(&self.ctrl, 8), 5);
            assert_eq!(word(&self.ctrl, 36), 8 << 20);
            return Ok(());
        }
        if seq == 14 {
            assert_eq!(word(&self.ctrl, 8), 33);
            assert!(self.ctrl[12..].iter().all(|&b| b == 0));
            if self.fault == Fault::Autoload {
                put(&mut self.ctrl, 864, 5)
            }
            return Ok(());
        }
        let (kind, n) = EXPECTED[(seq - 3) as usize];
        assert_eq!(word(&self.ctrl, 8), 6);
        for (i, v) in [STAGING as u32, 1, n as u32, kind].into_iter().enumerate() {
            assert_eq!(word(&self.ctrl, 28 + 4 * i), v)
        }
        assert_eq!(self.last.len(), n.next_multiple_of(PAGE));
        assert!(self.last[n..].iter().all(|&b| b == 0));
        put(&mut self.ctrl, 872, (seq - 3) * 512 * 1024);
        put(&mut self.ctrl, 876, 1);
        if seq == 7 {
            match self.fault {
                Fault::Overlap => put(&mut self.ctrl, 872, 0),
                Fault::Escape => put(&mut self.ctrl, 872, 8 << 20),
                Fault::WrongType => put(&mut self.ctrl, 40, 5),
                Fault::Denied => put(&mut self.ctrl, 864, 0xffff0002),
                Fault::Timeout => return Err(Error::Timeout),
                _ => {}
            }
        }
        Ok(())
    }
}
// SAFETY: no hardware grant is issued. A model's state lives only for one test.
unsafe impl gc::Session for Model {
    fn micros(&self) -> u64 {
        self.ticks.set(self.ticks.get() + 50_000);
        self.ticks.get()
    }
    fn status(&self) -> Result<(u32, u32), Error> {
        if self.fault == Fault::StaleRlc {
            return Ok((0, 1 << 31));
        }
        if self.seq < 14 {
            return Ok((0, 0));
        }
        if self.fault == Fault::RlcFault {
            return Ok((0, u32::MAX));
        }
        Ok(((self.fault == Fault::CpBusy) as u32, 1 << 31))
    }
    fn take_grant(&mut self) -> Option<Grant> {
        if self.claimed {
            return None;
        }
        self.claimed = true;
        Some(Grant {
            area: boot::Candidate {
                mc: MC,
                pa: PA,
                offset: 0,
            },
            location: 0xc100000c,
            reset_generation: 4,
            tmr_bytes: if self.fault == Fault::ShortTmr {
                PAGE as u32
            } else {
                8 << 20
            },
        })
    }
    fn quarantine(&mut self) {
        assert!(!self.lost);
        self.lost = true;
    }
}

#[test]
#[ignore = "uses the local signed Granite Ridge firmware packages"]
fn gc_1036_complete_psp_set_and_failure_injection() {
    let mut images = FILES.map(|(path, _, _)| {
        let name = path.strip_prefix("/System/Drivers/").unwrap();
        let data = std::process::Command::new("zstd")
            .args(["-dc", &format!("/lib/firmware/{name}.zst")])
            .output()
            .unwrap();
        assert!(data.status.success());
        data.stdout
    });
    let plan = Plan::parse(images.each_ref().map(Vec::as_slice), digest::sha256_hex).unwrap();
    let mut scratch = vec![0xff; gc::STAGE_BYTES];
    let mut cmd = vec![0xff; PAGE];
    assert_eq!(plan.bytes(), EXPECTED.iter().map(|(_, n)| *n).sum());
    plan.check(&mut scratch).unwrap();
    let mut model = Model::new(Fault::None);
    model.seq = 0;
    let toc = std::process::Command::new("zstd")
        .args(["-dc", "/lib/firmware/amdgpu/psp_13_0_5_toc.bin.zst"])
        .output()
        .unwrap();
    let mut page = vec![0; PAGE];
    let payload = boot::toc(&toc.stdout, digest::sha256).unwrap();
    page[..payload.len()].copy_from_slice(payload);
    let mut state = boot::Progress::default();
    let area = boot::Candidate {
        mc: MC,
        pa: PA,
        offset: 0,
    };
    assert_eq!(
        boot::begin(
            &mut model,
            area,
            &page,
            &mut cmd,
            None,
            plan.bytes() as u32,
            &mut state
        ),
        Ok(8 << 20)
    );
    assert!(state.protected);
    let ticket = plan.load(&mut model, &mut scratch, &mut cmd).unwrap();
    assert!(ticket.current(0xc100000c, 4));
    assert!(!ticket.current(0xc100000d, 4));
    assert!(!ticket.current(0xc100000c, 5));
    assert_eq!(model.seq, 14);
    assert!(!model.lost);
    assert_eq!(
        plan.load(&mut model, &mut scratch, &mut cmd).err(),
        Some(Error::Owner)
    );
    for (fault, reason, seq) in [
        (Fault::Overlap, Error::Reply, 7),
        (Fault::Escape, Error::Reply, 7),
        (Fault::WrongType, Error::Reply, 7),
        (Fault::Denied, Error::Status(0xffff0002), 7),
        (Fault::Timeout, Error::Timeout, 7),
        (Fault::ShortTmr, Error::Address, 2),
        (Fault::Autoload, Error::Status(5), 14),
        (Fault::StaleRlc, Error::Reply, 13),
        (Fault::CpBusy, Error::Timeout, 14),
        (Fault::RlcFault, Error::Reply, 14),
    ] {
        let mut dev = Model::new(fault);
        assert_eq!(
            plan.load(&mut dev, &mut scratch, &mut cmd).err(),
            Some(reason)
        );
        assert_eq!(dev.seq, seq);
        assert!(dev.lost)
    }
    for i in 0..images.len() {
        images[i][500] ^= 1;
        assert!(Plan::parse(images.each_ref().map(Vec::as_slice), digest::sha256_hex).is_err());
        images[i][500] ^= 1;
    }
}

#[test]
fn gc_1036_rejects_empty_profile() {
    assert!(Plan::parse([&[]; 6], digest::sha256_hex).is_err());
}
