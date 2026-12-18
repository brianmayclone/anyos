//! GC 10.3.6 and SDMA 5.2.6 autoload through the MP0 13.0.5 GPCOM ring.
//! The CPU path parses every signed component before issuing any command.
//! Only the exclusive adapter owner can supply a protected TMR session.
use super::{dw, packet, send, Candidate, Error, Transport, PAGE, STAGING, TMR_LIMIT};

pub const FILES: [(&str, usize, &[u8; 64]); 6] = [
    (
        "/System/Drivers/amdgpu/sdma_5_2_6.bin",
        34048,
        b"3a163db00eb7e4752be8adbd61cf7dd8f08d924e59a6f798ced7dfcd89f340ed",
    ),
    (
        "/System/Drivers/amdgpu/gc_10_3_6_ce.bin",
        263296,
        b"670b41f58a4799997ffc1ecb7b8f8365bd3d995623b445b53bcdcda39fd446fd",
    ),
    (
        "/System/Drivers/amdgpu/gc_10_3_6_pfp.bin",
        263424,
        b"3b67cbd55ed7cbd6a3ae2092793337a25b667202a50f8e74faee4b2a46e46fb2",
    ),
    (
        "/System/Drivers/amdgpu/gc_10_3_6_me.bin",
        263424,
        b"6e39cdb6f6656525c5aad79b34083f73f21deb0fcce0417fa92e5e51c4df6b13",
    ),
    (
        "/System/Drivers/amdgpu/gc_10_3_6_mec.bin",
        268592,
        b"350c480c7b6653b0b5c7b947798095aee81842fe4045df2d8c2d363cad4f441c",
    ),
    (
        "/System/Drivers/amdgpu/gc_10_3_6_rlc.bin",
        177104,
        b"acfbac75c0dcfbfe40e222640ef17eb3dc8d206d30bc3863f275f2dd1cb132a5",
    ),
];

pub const STAGE_BYTES: usize = 66 * PAGE;
pub const COUNT: usize = 11;
const TYPES: [u32; COUNT] = [9, 3, 2, 1, 4, 22, 20, 21, 26, 48, 8];
const LOAD_IP_FW: u32 = 6;
const AUTOLOAD_RLC: u32 = 0x21;

/// The ordering matters: RLC_G must be last. MP0 autoload does not
/// accept separate MEC jump table requests. Only MEC1 is used by Glassy.
pub struct Plan<'a> {
    portions: [&'a [u8]; COUNT],
}

impl<'a> Plan<'a> {
    pub fn parse(images: [&'a [u8]; 6], hash: fn(&[u8]) -> [u8; 64]) -> Result<Self, Error> {
        for (i, &file) in images.iter().enumerate() {
            let (_, size, digest) = FILES[i];
            let (header, version, ip) = match i {
                0 => (48, 1, 0x20005),
                5 => (172, 0x20002, 0x3000a),
                _ => (44, 1, 0x3000a),
            };
            if file.len() != size
                || dw(file, 0) as usize != size
                || dw(file, 4) != header
                || dw(file, 8) != version
                || dw(file, 12) != ip
                || dw(file, 16) == 0
                || dw(file, 24) != 256
                || i != 5 && dw(file, 20) as usize != size - 256
                || &hash(file) != digest
            {
                return Err(Error::Image);
            }
        }
        let [sdma, ce, pfp, me, mec, rlc] = images;
        let mut portions = [&[][..]; COUNT];
        portions[..4].copy_from_slice(&[&sdma[256..], &ce[256..], &pfp[256..], &me[256..]]);
        let split = dw(mec, 36) as usize * 4;
        let jump = dw(mec, 40) as usize * 4;
        if split == 0 || jump == 0 || split + jump != mec.len() - 256 {
            return Err(Error::Image);
        }
        portions[4] = &mec[256..256 + split];
        // v2.2 RLC sections use byte offsets. This pinned image places
        // RLC_G first on disk, followed by three restore lists and two RAMs.
        let mut next = 256;
        for (idx, word) in [(10, 5), (5, 29), (6, 33), (7, 37), (8, 39), (9, 41)] {
            let len = dw(rlc, 4 * word) as usize;
            let at = dw(rlc, 4 * word + 4) as usize;
            if at != next || len == 0 || len % 4 != 0 {
                return Err(Error::Image);
            }
            next = at.checked_add(len).ok_or(Error::Image)?;
            portions[idx] = rlc.get(at..next).ok_or(Error::Image)?;
        }
        if next != rlc.len() || portions.iter().any(|p| p.len() > STAGE_BYTES) {
            return Err(Error::Image);
        }
        Ok(Self { portions })
    }

    pub fn bytes(&self) -> usize {
        self.portions.iter().map(|p| p.len()).sum()
    }

    fn stage(&self, index: usize, out: &mut [u8]) -> Result<usize, Error> {
        if out.len() != STAGE_BYTES {
            return Err(Error::Address);
        }
        let part = self.portions[index];
        let aligned = part.len().next_multiple_of(PAGE);
        out[..part.len()].copy_from_slice(part);
        out[part.len()..aligned].fill(0);
        Ok(aligned)
    }

    /// gpu=stage exercises the same payload assembly in ordinary RAM.
    pub fn check(&self, out: &mut [u8]) -> Result<(), Error> {
        for (i, part) in self.portions.iter().enumerate() {
            let n = self.stage(i, out)?;
            if out[..part.len()] != **part || out[part.len()..n].iter().any(|v| *v != 0) {
                return Err(Error::Transfer);
            }
        }
        Ok(())
    }
}

/// Fresh protected GPCOM session immediately after LOAD_TOC and SETUP_TMR.
/// The device manager owns the protected window and all boot resources.
pub struct Grant {
    pub area: Candidate,
    pub tmr_bytes: u32,
    pub location: u32,
    pub reset_generation: u64,
}

/// # Safety
/// A single-use grant must be bound to the discovered GC 10.3.6 function
/// with SDMA0 5.2.6. The controller must already own the DMA domain,
/// power, interrupts and GPCOM transport. retire or quarantine the entire
/// arena on any error. Never reuse this ring for a concurrent VCN load.
pub unsafe trait Session: Transport {
    fn take_grant(&mut self) -> Option<Grant>;
    fn status(&self) -> Result<(u32, u32), Error>;
    fn micros(&self) -> u64;
    fn quarantine(&mut self);
}

/// PSP acknowledged AUTOLOAD_RLC, RLC boot completed and CP became idle.
/// The owner must still bring up MEC1 and check SH memory.
pub struct Ticket {
    location: u32,
    generation: u64,
}
impl Ticket {
    pub fn current(&self, location: u32, generation: u64) -> bool {
        self.location == location && self.generation == generation
    }
}

impl Plan<'_> {
    pub fn load(
        &self,
        hw: &mut impl Session,
        scratch: &mut [u8],
        command: &mut [u8],
    ) -> Result<Ticket, Error> {
        if scratch.len() != STAGE_BYTES || command.len() != PAGE {
            return Err(Error::Address);
        }
        let grant = hw.take_grant().ok_or(Error::Owner)?;
        let result = self.submit(hw, scratch, command, grant);
        if result.is_err() {
            hw.quarantine()
        }
        result
    }

    fn submit(
        &self,
        hw: &mut impl Session,
        scratch: &mut [u8],
        cmd: &mut [u8],
        grant: Grant,
    ) -> Result<Ticket, Error> {
        let area = grant.area;
        let size = u64::from(grant.tmr_bytes);
        if size < self.bytes() as u64
            || size > TMR_LIMIT
            || size % PAGE as u64 != 0
            || [area.mc, area.pa].iter().any(|a| {
                *a == 0
                    || a % TMR_LIMIT != 0
                    || !a
                        .checked_add(super::ARENA)
                        .is_some_and(|end| end <= 1 << 48)
            })
        {
            return Err(Error::Address);
        }
        let src = area.mc + STAGING;
        let mut windows = [(0u64, 0u64); COUNT];
        for (i, &kind) in TYPES.iter().enumerate() {
            let length = self.portions[i].len();
            let padded = self.stage(i, scratch)?;
            hw.upload(STAGING, &scratch[..padded])?;
            let payload = [src as u32, (src >> 32) as u32, length as u32, kind];
            packet(cmd, LOAD_IP_FW, &payload);
            // send validates the GPCOM command ID, fence and PSP status.
            send(hw, area, cmd, 3 + i as u32, None)?;
            if payload
                .iter()
                .enumerate()
                .any(|(j, &word)| dw(cmd, 28 + 4 * j) != word)
            {
                return Err(Error::Reply);
            }
            let target = u64::from(dw(cmd, 872)) | (u64::from(dw(cmd, 876)) << 32);
            let end = target.checked_add(length as u64).ok_or(Error::Reply)?;
            if target % 4 != 0
                || target < area.mc
                || end > area.mc + size
                || windows[..i].iter().any(|&(a, b)| a < end && target < b)
            {
                return Err(Error::Reply);
            }
            windows[i] = (target, end);
        }
        // The completion bit must be fresh. A PSP reply alone is not a
        // demonstration that the graphics microcontroller finished booting.
        let (cp, rlc) = hw.status()?;
        if cp == u32::MAX || rlc & (1 << 31) != 0 {
            return Err(Error::Reply);
        }
        packet(cmd, AUTOLOAD_RLC, &[]);
        send(hw, area, cmd, 3 + COUNT as u32, None)?;
        let start = hw.micros();
        for _ in 0..1_000_000 {
            let (cp, rlc) = hw.status()?;
            if cp == u32::MAX || rlc == u32::MAX {
                return Err(Error::Reply);
            }
            if cp == 0 && rlc & (1 << 31) != 0 {
                return Ok(Ticket {
                    location: grant.location,
                    generation: grant.reset_generation,
                });
            }
            if hw.micros().wrapping_sub(start) >= 500_000 {
                break;
            }
            core::hint::spin_loop();
        }
        Err(Error::Timeout)
    }
}
