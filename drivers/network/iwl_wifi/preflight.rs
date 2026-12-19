//! Read-only PCI/CSR identification and validation of pinned microcode.
//! Keep raw configuration, device addresses and firmware bytes out of logs.
use crate::crypto::sha256::sha256_hex;
use libwifi::iwl_firmware::{self, Image, Part};

const CSR_HW_REV: u32 = 0x28;
const CSR_HW_RF_ID: u32 = 0x9c;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Ax200,
    Ac9260,
    Ax210,
    Ax211,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    pub family: Family,
    pub base: u64,
    pub revision: u8,
}

pub(super) type Result<T> = core::result::Result<T, &'static str>;

impl Family {
    pub fn file(self) -> (&'static str, u32) {
        match self {
            Self::Ax200 => iwl_firmware::AX200,
            Self::Ax210 => iwl_firmware::AX210,
            Self::Ax211 => iwl_firmware::AX211,
            Self::Ac9260 => iwl_firmware::AC9260,
        }
    }

    pub fn bytes(self) -> usize {
        match self {
            Self::Ax200 => 1_368_096,
            Self::Ax210 => 1_594_276,
            Self::Ax211 => 1_641_260,
            Self::Ac9260 => 1_490_508,
        }
    }

    fn digest(self) -> &'static [u8; 64] {
        match self {
            Self::Ax210 => b"fd8977dbfacfe50b8a6601479aa9ffd21d01e274e4a9efd13935dd9d667fd45b",
            Self::Ax211 => b"87590ea9535a8939fddb296bc7622f3a900f28f47b45cb4e435a2a1d5f496ccd",
            Self::Ax200 => b"91287279674622f80a89dd31f49a489c74b7316c36f4f0ec57947cd504042341",
            Self::Ac9260 => b"05f4c12514fddfd56fea660b3d2eb6b6e6f4a87a324d5d40464050312ddca911",
        }
    }
}

/// A missing or malformed power-management capability is not evidence of
/// D0. Follow only aligned conventional capabilities, terminating on loops.
pub(super) fn candidate(device: u16, mut config: impl FnMut(u8) -> u32) -> Result<Candidate> {
    let family = match device {
        0x2723 => Family::Ax200,
        0x2725 => Family::Ax210,
        0x51f0 | 0x51f1 | 0x54f0 | 0x7a70 | 0x7af0 => Family::Ax211,
        0x2526 => Family::Ac9260,
        _ => return Err("unsupported PCI function"),
    };
    if config(0) != ((u32::from(device) << 16) | 0x8086) || config(12) & 0x007f0000 != 0 {
        return Err("PCI identity mismatch");
    }
    let class = config(8);
    if class >> 8 != 0x028000 || class as u8 == 0xff {
        return Err("unexpected class or revision");
    }
    let subsystem = config(0x2c);
    if matches!(subsystem, 0 | u32::MAX)
        || matches!(subsystem >> 16, 0x1551 | 0x1552 | 0x1691 | 0x1692)
    {
        return Err("ambiguous subsystem");
    }
    let flags = config(4);
    if flags == u32::MAX || flags & (1 << 20 | 2) != (1 << 20 | 2) {
        return Err("unavailable memory decoding or capabilities");
    }
    let mut at = config(0x34) as u8;
    let mut seen = 0u64;
    let mut d0 = false;
    while at != 0 {
        if at < 0x40 || at & 3 != 0 || seen & (1u64 << (at / 4)) != 0 {
            return Err("malformed PCI capabilities");
        }
        seen |= 1u64 << (at / 4);
        let cap = config(at);
        if cap as u8 == 1 {
            if at > 0xf8 || d0 || config(at + 4) & 3 != 0 {
                return Err("power state unavailable or not D0");
            }
            d0 = true;
        }
        at = (cap >> 8) as u8;
    }
    if !d0 {
        return Err("no PCI power capability");
    }
    let bar = config(0x10);
    let hi = match bar & 15 {
        0 => 0,
        4 => u64::from(config(0x14)) << 32,
        _ => return Err("invalid BAR type"),
    };
    let base = hi | u64::from(bar & !15);
    if !(0x100000..(1 << 52)).contains(&base) || base & 0xfff != 0 {
        return Err("invalid CSR aperture");
    }
    Ok(Candidate {
        family,
        base,
        revision: class as u8,
    })
}

/// Match both MAC and RF families. No PRPH, OTP, interrupt-status or
/// ownership registers are accessed. Reject unstable or powered-off reads.
pub(super) fn identify(candidate: Candidate, mut csr: impl FnMut(u32) -> u32) -> Result<Family> {
    let rev = csr(CSR_HW_REV);
    let rf = csr(CSR_HW_RF_ID);
    if matches!(rev, 0 | u32::MAX)
        || matches!(rf, 0 | u32::MAX)
        || csr(CSR_HW_REV) != rev
        || csr(CSR_HW_RF_ID) != rf
    {
        return Err("unavailable or unstable device identity");
    }
    match (candidate.family, (rev >> 4) & 0xfff, (rf >> 12) & 0xfff) {
        (Family::Ax210, 0x42, 0x10d)
        | (Family::Ax211, 0x37, 0x10d)
        | (Family::Ax200, 0x34, 0x10a)
        | (Family::Ac9260, 0x32, 0x105) => Ok(candidate.family),
        _ => Err("MAC or RF family mismatch"),
    }
}

#[derive(Debug)]
pub(super) struct Layout {
    pub image: Image,
    pub cpu_bytes: [usize; 2],
    pub paging_bytes: usize,
    pub paging_css_bytes: usize,
}

/// Account separately for CPU images, the paging signature and contiguous
/// 4-KiB paging blocks. No raw target address grants permission to use DMA.
pub(super) fn verify(family: Family, data: &[u8]) -> Result<Layout> {
    if data.len() != family.bytes() {
        return Err("wrong image size");
    }
    if &sha256_hex(data) != family.digest() {
        return Err("image digest mismatch");
    }
    let mut cpu_bytes = [0usize; 2];
    let mut paging_css_bytes = 0;
    let mut paging_bytes = 0usize;
    let image = iwl_firmware::inspect_sections(data, family.file().1, |part, addr, section| {
        if section.len() & 3 != 0 || addr & 3 != 0 {
            return Err("misaligned section");
        }
        match part {
            Part::Cpu1 => cpu_bytes[0] += section.len(),
            Part::Cpu2 => cpu_bytes[1] += section.len(),
            Part::Paging if paging_css_bytes == 0 => {
                if addr != 0 || section.len() > 4096 {
                    return Err("invalid paging CSS");
                }
                paging_css_bytes = section.len();
            }
            Part::Paging => {
                if addr as usize != 0x1000000 + paging_bytes || section.len() % 4096 != 0 {
                    return Err("non-contiguous page data");
                }
                paging_bytes += section.len();
            }
        }
        Ok(())
    })?;
    if paging_bytes == 0 || image.paging_size != Some(paging_bytes as u32) {
        return Err("invalid paging byte count");
    }
    Ok(Layout {
        image,
        cpu_bytes,
        paging_bytes,
        paging_css_bytes,
    })
}

// CSR_GP_CNTRL.HW_RF_KILL_SW is active low. Never report an inaccessible
// function or a switch changing state between samples as an enabled radio.
pub(super) fn radio_blocked(mut csr: impl FnMut(u32) -> u32) -> Option<bool> {
    let a = csr(0x24);
    let b = csr(0x24);
    if a == u32::MAX || b == u32::MAX || (a ^ b) & (1 << 27) != 0 {
        return None;
    }
    Some(a & (1 << 27) == 0)
}
