//! Read-only PCI/CSR identification and validation of pinned microcode.
//! Keep raw configuration, device addresses and firmware bytes out of logs.
extern crate alloc;
use crate::crypto::sha256::sha256_hex;
use alloc::vec::Vec;
use libwifi::iwl_firmware::{self, Image, Part};

const CSR_HW_REV: u32 = 0x28;
const CSR_HW_RF_ID: u32 = 0x9c;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Ax200,
    /// QuZ MAC, Comet Lake
    Ax201,
    /// Qu MAC B-step and C-step, Ice Lake through Tiger and Jasper Lake
    Ax201QuB,
    Ax201QuC,
    /// SO MAC with the radio of the AX201, sold as AX201 and AX203
    Ax201So,
    /// The same four chipsets with a JF radio: AC 9560, 9461 and 9462
    Ac9560,
    Ac9560QuB,
    Ac9560QuC,
    Ac9560So,
    Ac9260,
    Ax210,
    Ax211,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    pub family: Family,
    pub base: u64,
    pub revision: u8,
    subsystem: u32,
}

pub(super) type Result<T> = core::result::Result<T, &'static str>;

impl Family {
    pub fn file(self) -> (&'static str, u32) {
        match self {
            Self::Ax200 => iwl_firmware::AX200,
            Self::Ax201 => iwl_firmware::AX201,
            Self::Ax201QuB => iwl_firmware::AX201_QU_B,
            Self::Ax201QuC => iwl_firmware::AX201_QU_C,
            Self::Ax201So => iwl_firmware::AX201_SO,
            Self::Ac9560 => iwl_firmware::AC9560,
            Self::Ac9560QuB => iwl_firmware::AC9560_QU_B,
            Self::Ac9560QuC => iwl_firmware::AC9560_QU_C,
            Self::Ac9560So => iwl_firmware::AC9560_SO,
            Self::Ax210 => iwl_firmware::AX210,
            Self::Ax211 => iwl_firmware::AX211,
            Self::Ac9260 => iwl_firmware::AC9260,
        }
    }

    pub fn bytes(self) -> usize {
        match self {
            Self::Ax200 => 1_368_096,
            Self::Ax201 => 1_406_716,
            Self::Ax201QuB => 1_406_572,
            Self::Ax201QuC => 1_406_588,
            Self::Ax201So => 1_500_532,
            Self::Ac9560 => 1_323_376,
            Self::Ac9560QuB => 1_323_292,
            Self::Ac9560QuC => 1_323_308,
            Self::Ac9560So => 1_446_036,
            Self::Ax210 => 1_594_276,
            Self::Ax211 => 1_641_260,
            Self::Ac9260 => 1_490_508,
        }
    }

    fn digest(self) -> &'static [u8; 64] {
        match self {
            Self::Ax201 => b"e90e20febb5d240fc1cd60f84fdae0ae5e7af27ae9566ab0e7f2431db8b0a7fe",
            Self::Ax201QuB => b"a85f254a769166fef905b525c139d681b84f39ac5cde16dc46eab1f374154660",
            Self::Ax201QuC => b"0ac0d331491932e6acb11c5bc291db5702e542f5fcdb9171c9ac99a4029572e6",
            Self::Ax201So => b"bed4958236366c3c451b3ec994a56b2ad83c08d70e0a1eae42fb00f2eaabbcc8",
            Self::Ac9560 => b"94585097bd3165efcc3f2b68bf9abf8c84b8c446d449adada291fc3254aa91f0",
            Self::Ac9560QuB => b"fdcb4f6968e0459e6120afb2ffadf28de97fe79c9df46c8f7acb55becbaaa84c",
            Self::Ac9560QuC => b"5bfa97c596d5411f58d749f588081fc385107e838c70597428f05c4fddacf236",
            Self::Ac9560So => b"9dccba0a8ba98483cb8385398d013b693b5b37cbff9402763ba215cc4921386c",
            Self::Ax210 => b"fd8977dbfacfe50b8a6601479aa9ffd21d01e274e4a9efd13935dd9d667fd45b",
            Self::Ax211 => b"87590ea9535a8939fddb296bc7622f3a900f28f47b45cb4e435a2a1d5f496ccd",
            Self::Ax200 => b"91287279674622f80a89dd31f49a489c74b7316c36f4f0ec57947cd504042341",
            Self::Ac9260 => b"05f4c12514fddfd56fea660b3d2eb6b6e6f4a87a324d5d40464050312ddca911",
        }
    }
}

/// Only a per-adapter choice can authorize this controller, even on a
/// diagnostic boot. Linux v6.12 iwlwifi/pcie/drv.c lists two SO-GF boards.
pub(super) fn trial_only(device: u16) -> bool {
    device == 0x7f70
}

pub(super) fn pci_family(device: u16) -> Option<Family> {
    Some(match device {
        0x02f0 | 0x06f0 => Family::Ax201,
        // The step in CSR_HW_REV later selects the firmware image.
        0x34f0 | 0x3df0 | 0x4df0 | 0x43f0 | 0xa0f0 => Family::Ax201QuB,
        0x2723 => Family::Ax200,
        0x2725 => Family::Ax210,
        0x51f0 | 0x51f1 | 0x54f0 | 0x7a70 | 0x7af0 | 0x7f70 => Family::Ax211,
        0x2526 => Family::Ac9260,
        _ => return None,
    })
}

/// A missing or malformed power-management capability is not evidence of
/// D0. Follow only aligned conventional capabilities, terminating on loops.
pub(super) fn candidate(device: u16, config: impl FnMut(u8) -> u32) -> Result<Candidate> {
    inspect(device, config, false)
}

/// Reading identity does not authorize firmware startup. The active
/// diagnostic requires a quiescent function throughout staging and power-up.
pub(super) fn loader_candidate(device: u16, config: impl FnMut(u8) -> u32) -> Result<Candidate> {
    let id = inspect(device, config, true)?;
    if id.family == Family::Ac9260 || id.base & 0x3fff != 0
    {
        return Err("unsupported Intel WLAN loader or board");
    }
    Ok(id)
}

/// The configuration space of the adapter
pub(super) trait Function {
    fn read(&self, at: u8) -> u32;
    fn write(&mut self, at: u8, value: u32);
    /// About a millisecond
    fn wait(&mut self);
}

/// Some firmware uses the radio itself and leaves its interrupts or its
/// memory access on. Only for a function that no driver serves, and that was
/// identified as `known`. Memory access ends first, so that nothing is under
/// way when the interrupts go. The loader resets the chip afterwards. Returns
/// whether there was something to end.
pub(super) fn quiet(device: u16, known: Candidate, function: &mut impl Function) -> Result<bool> {
    if candidate(device, |at| function.read(at))? != known {
        return Err("Intel WLAN PCI identity or loader changed");
    }
    // The list is read before anything changes, and once more only at places
    // that were found here: the device can vanish at any time.
    let (mut express, mut messages) = (None, [None; 2]);
    let mut at = function.read(0x34) as u8;
    for _ in 0..48 {
        if at < 0x40 || at & 3 != 0 {
            break;
        }
        let head = function.read(at);
        match head as u8 {
            0xff => return Err("Intel WLAN does not answer"),
            0x10 if at <= 0xf4 => express = Some(at + 8),
            0x05 if head & 1 << 16 != 0 => messages[0] = Some((at, 1 << 16)),
            0x11 if head & 1 << 31 != 0 => messages[1] = Some((at, 1 << 31)),
            _ => {}
        }
        at = (head >> 8) as u8;
    }
    // The upper half holds events that are cleared by writing ones.
    let command = function.read(4);
    if command == u32::MAX {
        return Err("Intel WLAN does not answer");
    }
    let mut found = command & 4 != 0;
    if found {
        // Without this list nobody can tell when the last request is answered.
        let express = express.ok_or("Intel WLAN DMA busy")?;
        function.write(4, command & 0xffff & !4);
        let ended = |f: &_| {
            let (command, status) = (Function::read(f, 4), Function::read(f, express));
            command != u32::MAX && status != u32::MAX && command & 4 == 0 && status & 1 << 21 == 0
        };
        for _ in 0..100 {
            if ended(&*function) {
                break;
            }
            function.wait();
        }
        if !ended(&*function) {
            return Err("Intel WLAN DMA busy");
        }
    }
    for (at, on) in messages.into_iter().flatten() {
        let head = function.read(at);
        if head == u32::MAX || head & on == 0 {
            return Err("Intel WLAN PCI identity or loader changed");
        }
        function.write(at, head & !on);
        found = true;
    }
    loader_candidate(device, |at| function.read(at))?;
    Ok(found)
}

fn inspect(device: u16, mut config: impl FnMut(u8) -> u32, active: bool) -> Result<Candidate> {
    let family = pci_family(device).ok_or("unsupported PCI function")?;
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
    if trial_only(device) && !matches!(subsystem, 0x16718086 | 0x16728086) {
        return Err("unsupported SO-GF subsystem");
    }
    // These IDs describe the integrated MAC, not the board. Only Intel AX201
    // SKUs explicitly paired with an HR radio in Linux v6.8 iwlwifi/pcie/drv.c.
    // Killer AX1650s and AX1650i are AX201 boards under the vendor ID of Intel
    // or Rivet Networks, with the same image and radio. Boards with another
    // radio name its type. `identify` checks the radio of every board again.
    let killer = matches!(subsystem >> 16, 0x1651 | 0x1652)
        && matches!(subsystem as u16, 0x8086 | 0x1a56);
    if family.integrated()
        && !killer
        && other_radio(subsystem).is_none()
        && (subsystem as u16 != 0x8086
            || !match subsystem >> 16 {
                0x0070 | 0x0074 | 0x0078 | 0x007c | 0x2074 | 0x4070 => true,
                0x0310 => !matches!(device, 0x43f0 | 0xa0f0),
                0x6074 => matches!(device, 0x02f0 | 0x4df0 | 0xa0f0),
                0x0a10 => device == 0xa0f0,
                _ => false,
            })
    {
        return Err("unsupported CNVi subsystem");
    }
    let flags = config(4);
    if flags == u32::MAX || flags & (1 << 20 | 2) != (1 << 20 | 2) {
        return Err("unavailable memory decoding or capabilities");
    }
    if active && flags & 4 != 0 {
        return Err("Intel WLAN DMA busy");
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
        if active && cap == u32::MAX {
            return Err("Intel WLAN does not answer");
        }
        if active
            && ((cap as u8 == 5 && cap & (1 << 16) != 0)
                || (cap as u8 == 0x11 && cap & (1 << 31) != 0))
        {
            return Err("Intel WLAN MSI/MSI-X active");
        }
        if cap as u8 == 1 {
            if at > 0xf8 || d0 {
                return Err("power capability unavailable or duplicated");
            }
            // PMCSR occupies the next dword. It cannot also contain a
            // capability header, even if visited before this PM capability.
            let status = 1u64 << ((at + 4) / 4);
            if seen & status != 0 || config(at + 4) & 3 != 0 {
                return Err("power state unavailable or not D0");
            }
            seen |= status;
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
        subsystem,
    })
}

/// Radio of an Intel board that carries neither HR2 nor GF. Bits 4 to 7 of the
/// subsystem name the radio, bits 10 to 12 what else is on the module (Linux
/// v6.8 iwlwifi/pcie/drv.c): JF2 is the AC 9560, JF1 the AC 9461 and 9462, HR1
/// the AX101. The boards of the AX201 and AX211 have other values.
fn other_radio(subsystem: u32) -> Option<u32> {
    let board = subsystem >> 16;
    if subsystem as u16 != 0x8086 {
        return None;
    }
    match (board >> 4 & 15, board >> 10 & 7) {
        (3, 0) => Some(0x105),
        (6 | 10, 0) => Some(0x108),
        (4, _) => Some(HR1),
        _ => None,
    }
}
const HR1: u32 = 0x10c;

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
    let kind = (rf >> 12) & 0xfff;
    let other = other_radio(candidate.subsystem);
    if other == Some(kind) && rf & (1 << 28) == 0 {
        let (hr, jf) = match (candidate.family, rev) {
            (Family::Ax201 | Family::Ax201QuB, 0x351) => (Family::Ax201, Family::Ac9560),
            (Family::Ax201QuB, 0x331) => (Family::Ax201QuB, Family::Ac9560QuB),
            (Family::Ax201QuB, 0x332) => (Family::Ax201QuC, Family::Ac9560QuC),
            (Family::Ax211, _) if (rev >> 4) & 0xfff == 0x37 => {
                (Family::Ax201So, Family::Ac9560So)
            }
            _ => return Err("MAC or RF family mismatch"),
        };
        // One image serves both HR radios.
        return Ok(if kind == HR1 { hr } else { jf });
    }
    if candidate.family.integrated() && other.is_some() {
        return Err("MAC or RF family mismatch");
    }
    // The first letter of the packaged image name follows the MAC type, the
    // second its step. HR2 without concurrent dual-band in all cases.
    if candidate.family.integrated() && (rf >> 12) & 0xfff == 0x10a && rf & (1 << 28) == 0 {
        match (candidate.family, rev) {
            (Family::Ax201QuB, 0x331) => return Ok(Family::Ax201QuB),
            (Family::Ax201QuB, 0x332) => return Ok(Family::Ax201QuC),
            (Family::Ax201QuB, 0x351) => return Ok(Family::Ax201),
            _ => {}
        }
    }
    match (candidate.family, (rev >> 4) & 0xfff, (rf >> 12) & 0xfff) {
        // QuZ B-step and HR2, without concurrent dual-band (CSR_HW_RFID_IS_CDB).
        // Qu B/C, HR1, JF and unprogrammed OTP are not this combination.
        (Family::Ax201, 0x35, 0x10a) if rev & 15 == 1 && rf & (1 << 28) == 0 => {
            Ok(candidate.family)
        }
        // SO-GF with CSR_HW_RFID_IS_CDB is AX411 (Linux v6.12 iwlwifi/pcie/drv.c).
        (Family::Ax211, 0x37, 0x10d) if rf & (1 << 28) == 0 => Ok(candidate.family),
        // The same integrated MAC with an HR2 radio. The Killer boards 1671
        // and 1672 always carry GF, so another radio there is a misread.
        (Family::Ax211, 0x37, 0x10a)
            if rf & (1 << 28) == 0 && !matches!(candidate.subsystem >> 16, 0x1671 | 0x1672) =>
        {
            Ok(Family::Ax201So)
        }
        (Family::Ax210, 0x42, 0x10d)
        | (Family::Ax200, 0x34, 0x10a)
        | (Family::Ac9260, 0x32, 0x105) => Ok(candidate.family),
        _ => Err("MAC or RF family mismatch"),
    }
}

// Gen2 context-info DRAM order differs from firmware TLV order. Keep
// addresses out of the plan until the device DMA domain supplies mappings.
// The older 9260 uses a different loader and must never get this table.
#[derive(Debug)]
pub(super) struct Sections<'a> {
    pub umac: Vec<&'a [u8]>,
    pub lmac: Vec<&'a [u8]>,
    pub paging: Vec<&'a [u8]>,
}

impl<'a> Sections<'a> {
    fn push(&mut self, part: Part, bytes: &'a [u8]) -> Result<()> {
        let list = match part {
            Part::Cpu1 => &mut self.lmac,
            Part::Cpu2 => &mut self.umac,
            Part::Paging => &mut self.paging,
        };
        if list.len() >= 64 || bytes.is_empty() || bytes.len() > 32768 {
            return Err("invalid context section");
        }
        list.try_reserve(1)
            .map_err(|_| "section allocation failed")?;
        list.push(bytes);
        Ok(())
    }

    pub fn count(&self) -> usize {
        self.umac.len() + self.lmac.len() + self.paging.len()
    }
}

#[derive(Debug)]
pub(super) struct Layout<'a> {
    pub sections: Option<Sections<'a>>,
    pub image: Image,
    pub cpu_bytes: [usize; 2],
    pub paging_bytes: usize,
    pub paging_css_bytes: usize,
}

/// Account separately for CPU images, the paging signature and contiguous
/// 4-KiB paging blocks. No raw target address grants permission to use DMA.
pub(super) fn verify(family: Family, data: &[u8]) -> Result<Layout<'_>> {
    if data.len() != family.bytes() {
        return Err("wrong image size");
    }
    if &sha256_hex(data) != family.digest() {
        return Err("image digest mismatch");
    }
    let mut sections = (family != Family::Ac9260).then(|| Sections {
        umac: Vec::new(),
        lmac: Vec::new(),
        paging: Vec::new(),
    });
    let mut cpu_bytes = [0usize; 2];
    let mut paging_css_bytes = 0;
    let mut paging_bytes = 0usize;
    let image = iwl_firmware::inspect_sections(data, family.file().1, |part, addr, section| {
        if section.len() & 3 != 0 || addr & 3 != 0 {
            return Err("misaligned section");
        }
        if let Some(plan) = &mut sections {
            plan.push(part, section)?;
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
        sections,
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

pub(super) fn scan_requested(params: &str) -> bool {
    requested(params, "ax201=scan")
}

pub(super) fn client_requested(params: &str) -> bool {
    requested(params, "ax201=client")
}

fn requested(params: &str, token: &str) -> bool {
    let mut flags = params
        .split_ascii_whitespace()
        .filter(|t| t.starts_with("ax201="));
    flags.next() == Some(token) && flags.next().is_none()
}
impl Family {
    /// CNVi module of the chipset, powered and clocked by the platform.
    pub fn integrated(self) -> bool {
        matches!(
            self,
            Self::Ax201 | Self::Ax201QuB | Self::Ax201QuC
                | Self::Ac9560 | Self::Ac9560QuB | Self::Ac9560QuC
        )
    }
    /// Profiles in the regional power table: the JF images take the older
    /// PER_CHAIN_LIMIT_OFFSET v2 with three, all others eight.
    pub fn regions(self) -> usize {
        match self {
            Self::Ac9560 | Self::Ac9560QuB | Self::Ac9560QuC | Self::Ac9560So => 3,
            _ => 8,
        }
    }
    /// Started with the AX210 boot records
    pub fn gen3(self) -> bool {
        matches!(self, Self::Ax201So | Self::Ac9560So | Self::Ax210 | Self::Ax211)
    }
}

/// SOC_CONFIGURATION v2: flags and crystal latency in microseconds. The
/// values depend on the chipset, not on the radio (Linux v6.8 cfg/22000.c).
pub(super) fn soc(device: u16) -> [u32; 2] {
    const DISCRETE: u32 = 1;
    const LOW_LATENCY: u32 = 2;
    match device {
        0x02f0 | 0x06f0 => [1 << 2, 500],
        0x34f0 | 0x3df0 | 0x4df0 => [3 << 2, 1820],
        0x43f0 | 0xa0f0 => [2 << 2 | LOW_LATENCY, 12000],
        // The reference handles the AX210 card like the integrated MAC.
        0x2725 | 0x7af0 | 0x7f70 => [1 << 2, 500],
        0x51f0 | 0x51f1 | 0x54f0 | 0x7a70 => [2 << 2 | LOW_LATENCY, 12000],
        _ => [DISCRETE, 0],
    }
}
impl Candidate {
    /// Families whose packaged API 77 image offers the command versions
    /// implemented by the station. The subsystem was checked on inspection.
    pub fn station(&self) -> bool {
        self.family != Family::Ac9260
    }
    /// The AX101 shares the images of the AX201 but has one chain.
    pub fn single_chain(&self) -> bool {
        other_radio(self.subsystem) == Some(HR1)
    }
}
