// SPDX-License-Identifier: MIT
//! AX210/AX211 boot records. A platform section is selected only by the
//! hardware SKU returned by firmware and the verified MAC/RF pair. The SO MAC
//! with an HR or JF radio starts the same way without platform data.
extern crate alloc;
use super::{
    preflight::{Family, Result},
    staging::Block,
};
use crate::crypto::sha256::sha256_hex;
use alloc::vec::Vec;

pub(super) fn filename(family: Family) -> Result<&'static str> {
    match family {
        Family::Ax210 => Ok("iwlwifi-ty-a0-gf-a0.pnvm"),
        Family::Ax211 => Ok("iwlwifi-so-a0-gf-a0.pnvm"),
        _ => Err("Intel WLAN: no Gen3 PNVM for device"),
    }
}

fn word(buf: &[u8]) -> u32 {
    u32::from_le_bytes(buf[..4].try_into().unwrap())
}

fn tlvs<'a>(mut data: &'a [u8], mut visit: impl FnMut(u32, &'a [u8]) -> Result<()>) -> Result<()> {
    while !data.is_empty() {
        let (header, rest) = data.split_at_checked(8).ok_or("truncated Intel TLV")?;
        let n = word(&header[4..]) as usize;
        let padded = n.checked_add(3).ok_or("Intel TLV overflow")? & !3;
        let (payload, next) = rest.split_at_checked(padded).ok_or("short Intel TLV")?;
        visit(word(header), &payload[..n])?;
        data = next;
    }
    Ok(())
}

/// Only called on images already authenticated by preflight::verify.
pub(super) fn loader(image: &[u8]) -> Result<&[u8]> {
    let mut iml = None;
    let mut segmented = None;
    tlvs(image.get(88..).ok_or("Intel TLV header")?, |kind, bytes| {
        if kind == 52 {
            if iml.is_some() || bytes.is_empty() || bytes.len() > 16384 {
                return Err("Intel IML invalid");
            }
            iml = Some(bytes);
        }
        if kind == 30 && bytes.len() == 8 && word(bytes) == 1 {
            if segmented.replace(word(&bytes[4..]) & 1 != 0).is_some() {
                return Err("duplicate Intel capabilities");
            }
        }
        Ok(())
    })?;
    if segmented != Some(false) {
        return Err("Intel segmented PNVM unavailable");
    }
    iml.ok_or("Intel IML absent")
}

struct Board<B> {
    sku: [u8; 12],
    block: B,
    size: u32,
}

pub(super) struct Boot<B> {
    info: B,
    scratch: B,
    iml: B,
    pub iml_size: u32,
    boards: Vec<Board<B>>,
    pub requested: bool,
    completed: bool,
}

fn platform<B: Block>(
    family: Family,
    bytes: &[u8],
    pin: &mut impl FnMut(usize) -> Option<B>,
) -> Result<Vec<Board<B>>> {
    let name = filename(family)?;
    let digest = include_str!("pnvm.sha256")
        .lines()
        .filter_map(|line| line.split_once("  "))
        .find(|(_, file)| *file == name)
        .ok_or("Intel PNVM missing digest")?
        .0;
    if sha256_hex(bytes) != digest.as_bytes() {
        return Err("Intel PNVM digest mismatch");
    }
    let mac = if family == Family::Ax210 { 0x42 } else { 0x37 };
    let mut sku = None;
    let mut matched = false;
    let mut first = None;
    let mut boards: Vec<Board<B>> = Vec::new();
    boards
        .try_reserve_exact(4)
        .map_err(|_| "Intel PNVM metadata")?;
    tlvs(bytes, |kind, payload| {
        match kind {
            64 if payload.len() == 12 => {
                if sku.is_some() || boards.len() == 4 {
                    return Err("incomplete PNVM group");
                }
                let id: [u8; 12] = payload.try_into().unwrap();
                if id == [0; 12] || boards.iter().any(|b| b.sku == id) {
                    return Err("invalid PNVM SKU");
                }
                sku = Some(id);
                matched = false;
            }
            58 if payload.len() >= 4 => matched |= payload[..4] == [mac, 0, 13, 1],
            62 if payload.len() == 4 => {}
            19 if payload.len() > 4 && matched => {
                let part = &payload[4..];
                if let Some(head) = first.take() {
                    let head: &[u8] = head;
                    let len = head.len() + part.len();
                    if len > 16384 {
                        return Err("oversized Intel PNVM board section");
                    }
                    let mut block = pin(len.div_ceil(4096)).ok_or("Intel PNVM DMA")?;
                    block.bytes()[..head.len()].copy_from_slice(head);
                    block.bytes()[head.len()..len].copy_from_slice(part);
                    boards.push(Board {
                        sku: sku.take().ok_or("PNVM missing SKU")?,
                        block,
                        size: len as u32,
                    });
                } else {
                    first = Some(part);
                }
            }
            _ => return Err("unexpected Intel PNVM record"),
        }
        Ok(())
    })?;
    if boards.len() != 4 || first.is_some() || sku.is_some() {
        return Err("incomplete Intel PNVM");
    }
    Ok(boards)
}

impl<B: Block> Boot<B> {
    pub(super) fn build(
        revision: u32,
        iml: &[u8],
        pnvm: &[u8],
        map: &[u8],
        free: u64,
        mut pin: impl FnMut(usize) -> Option<B>,
    ) -> Result<Self> {
        let family = match (revision >> 4) & 0xfff {
            0x42 => Family::Ax210,
            0x37 => Family::Ax211,
            _ => return Err("Intel Gen3 MAC mismatch"),
        };
        let boards = if pnvm.is_empty() { Vec::new() } else { platform(family, pnvm, &mut pin)? };
        let info = pin(1).ok_or("Intel Gen3 information DMA")?;
        let mut scratch = pin(1).ok_or("Intel Gen3 scratch DMA")?;
        let data = scratch.bytes();
        data[..2].copy_from_slice(&(revision as u16).to_le_bytes());
        data[4..6].copy_from_slice(&(1660u16 / 4).to_le_bytes());
        // 4 KiB receive buffers and 256-byte command descriptors.
        data[8..12].copy_from_slice(&0xf0000u32.to_le_bytes());
        data[48..56].copy_from_slice(&free.to_le_bytes());
        data[124..1660].copy_from_slice(map);
        if iml.is_empty() || iml.len() > 16384 {
            return Err("Intel IML length");
        }
        let mut image = pin(iml.len().div_ceil(4096)).ok_or("Intel IML DMA")?;
        image.bytes()[..iml.len()].copy_from_slice(iml);
        Ok(Self {
            info,
            scratch,
            iml: image,
            iml_size: iml.len() as u32,
            boards,
            requested: false,
            completed: false,
        })
    }
    /// GF radios have 6 GHz, and their power tables have fields for it. They
    /// are the ones with platform data. HR and JF radios take the tables of the AX201.
    pub(super) fn six_ghz(&self) -> bool {
        !self.boards.is_empty()
    }
    pub(super) fn blocks(&self) -> usize {
        3 + self.boards.len()
    }
    pub(super) fn iml_address(&self) -> u64 {
        self.iml.address()
    }
    pub(super) fn context(&self, dst: &mut [u8], used: u64, status: u64, cmd: u64) {
        let base = self.info.address();
        for (off, addr) in [
            (8, base),
            (16, status),
            (24, base + 2048),
            (32, base + 3072),
            (52, cmd),
            (60, used),
            (88, self.scratch.address()),
        ] {
            dst[off..off + 8].copy_from_slice(&addr.to_le_bytes());
        }
        dst[68..70].copy_from_slice(&4u16.to_le_bytes());
        dst[70..72].copy_from_slice(&8u16.to_le_bytes());
        dst[96..100].copy_from_slice(&1660u32.to_le_bytes());
    }
    pub(super) fn config_ptr(&mut self) -> *mut u8 {
        self.scratch.bytes()[16..28].as_mut_ptr()
    }

    /// Acknowledges PNVM_INIT_COMPLETE exactly once per published record.
    pub(super) fn complete(&mut self, header: &[u8; 12], size: usize) -> bool {
        size == 8
            && header[7] & 0x80 != 0
            && header[8..12] == [0; 4]
            && self.requested
            && !core::mem::replace(&mut self.completed, true)
    }

    /// The caller retains the scratch allocation and passes the pointer
    /// captured before the firmware was started.
    pub(super) unsafe fn publish(&mut self, sku: [u8; 12], cfg: *mut u8) -> Result<()> {
        if self.requested {
            return Err("duplicate Gen3 ALIVE");
        }
        let b = self
            .boards
            .iter()
            .find(|board| board.sku == sku)
            .ok_or("Intel PNVM SKU unavailable")?;
        // Firmware is waiting for the PNVM doorbell. The host owns the
        // PNVM address/length fields until it rings that doorbell.
        let fields = b
            .block
            .address()
            .to_le_bytes()
            .into_iter()
            .chain(b.size.to_le_bytes());
        for (i, value) in fields.enumerate() {
            cfg.add(i).write_volatile(value);
        }
        self.requested = true;
        Ok(())
    }
}
