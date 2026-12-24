// SPDX-License-Identifier: MIT
//! Broadwell, Gen9 Core and Ice Lake BLT command streamer. One private logical ring,
//! one in-flight submission. No context switches with another owner.
//! Intel BDW/SKL PRM, vol. 6, "Execlist", "Ring Context" and "Context Status".
use super::{
    super::firmware::Blitter,
    blt::{Encoding, Engine, Queue, Surface},
    legacy::Hardware,
};
use crate::drivers::{framebuffer::FramebufferInfo, pci::PciDevice};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::sync::atomic::{fence, Ordering};

const PAGE: u32 = 4096;
const PREFIX: u32 = 64 << 20;
pub(super) const PTE_COUNT: usize = (PREFIX / PAGE) as usize;
// Map the first five pages in the GGTT. The remaining pages are private
// page tables in system RAM, reachable only through this context's PDP0.
const RING: usize = 0;
const STATUS: usize = 1;
const SCRATCH: usize = 2;
const LRCA: usize = 3;
const REGS: usize = 4;
const ROOT: usize = 5;
const PDP: usize = 6;
const PD: usize = 7;
const PT: usize = 8;
// Only the self-test pixel page can lie outside the scanout prefix.
// A single sparse extra PT covers its 2 MiB directory slot.
const SCRATCH_PT: usize = PT + PTE_COUNT / 512;
pub(super) const PAGES: usize = SCRATCH_PT + 1;

const BCS: u32 = 0x22000;
const HWS: u32 = BCS + 0x80;
const MASK: u32 = BCS + 0x98;
const MI: u32 = BCS + 0x9c;
const ELSP: u32 = BCS + 0x230;
const ELSQ: u32 = BCS + 0x510;
const LOAD: u32 = BCS + 0x550;
const DISABLE_LEGACY: u32 = 1 << 3;
const MEDIA_FUSES: u32 = 0x9140;
const MODE: u32 = BCS + 0x29c;
const CSB: u32 = BCS + 0x3a0;
const RUN: u32 = 1 << 15;
const INVALIDATE: u32 = 0x101008;
const PRIVATE_PAT: u32 = 0x40e0;
/// Cache policy of the blitter's first surface class (GEN9_BLT_MOCS(0)).
const BLT_MOCS: u32 = 0xcc00;
/// Uncached, as i915 programs this entry on Gen9 (LE_1_UC | LE_TC_2_LLC_ELLC).
const MOCS_UNCACHED: u32 = 9;
/// 32 pairs: start, tiling in Y (bit 1) and valid (bit 0), then end and row length.
const FENCES: u32 = 0x100000;
/// Registers of a plane that must not change while we own the blitter:
/// CTL, STRIDE, POS, SIZE, SURF, OFFSET and SURFLIVE.
const PLANE: [u32; 7] = [0, 8, 0xc, 0x10, 0x1c, 0x24, 0x2c];
/// Bits of SURF and SURFLIVE
const ADDRESS: u32 = !(PAGE - 1);
const PROTECTED: u32 = 1 << 2;
/// FBC, PSR and PSR2, on with bit 31. They may keep showing an older picture,
/// because nothing tells them what the blitter draws.
const KEEPERS: [(u32, &str); 3] = [
    (0x43208, "display compression is on"),
    (0x6f800, "panel self refresh is on"),
    (0x6f900, "panel self refresh is on"),
];
const NEEDS_TEST: &str =
    "the firmware caches all graphics memory, choose \"Intel 2D acceleration test\" in the start menu";
const WAKE: [(u32, u32); 3] = [(0xa188, 0x130044), (0xa278, 0xd84), (0xa270, 0xd88)];

// Ice Lake splits Forcewake by media instance. Never address a fused-off
// engine. Require VDBOX0 and VEBOX0, with optional VDBOX2.
const ICL_WAKE: [(u32, u32); 5] = [
    WAKE[0],
    WAKE[1],
    (0xa540, 0xd50),
    (0xa560, 0xd70),
    (0xa548, 0xd58),
];

pub(super) trait LogicalIo: Hardware {
    /// Map only a second bank of GGTT entries, never extend the CPU aperture.
    fn extend_ggtt(&mut self) -> bool;
    fn pte(&self, index: usize) -> u64;
    fn map(&mut self, index: usize, value: u64);
    fn store(&mut self, page: usize, i: usize, value: u32);
    fn load(&self, page: usize, i: usize) -> u32;
    /// Writes a private page back to memory and drops it from every CPU cache.
    fn flush(&self, page: usize);
}

struct Logical<H: LogicalIo> {
    io: H,
    bdw: bool,
    icl: bool,
    vdbox2: bool,
    start: u32,
    pitch: u32,
    size: u32,
    length: u32,
    plane: u32,
    seen: [u32; PLANE.len()],
    /// The GPU sees CPU caches through PAT entry 0.
    coherent: bool,
    /// PTE bits that select an uncached PAT entry.
    uncached: u64,
    old_mocs: Option<u32>,
    /// The firmware left every PAT entry cached. We may change the spare one.
    may_change_pat: bool,
    needs_pat: bool,
    old_pat: Option<u32>,
    ring: u32,
    wake: usize,
    mapped: usize,
    old_mask: u32,
    old_csb: u32,
    enabled: bool,
    status_set: bool,
    in_flight: bool,
    head: u32,
    tag: u32,
}

impl<H: LogicalIo> Logical<H> {
    fn wait(&self, reg: u32, mask: u32, value: u32) -> bool {
        let start = self.io.micros();
        for _ in 0..100_000 {
            let v = self.io.read(reg);
            if v != u32::MAX && v & mask == value {
                return true;
            }
            if self.io.micros().wrapping_sub(start) >= 5000 {
                break;
            }
            core::hint::spin_loop();
        }
        false
    }

    fn domains(&self) -> &'static [(u32, u32)] {
        if self.icl {
            &ICL_WAKE[..4 + usize::from(self.vdbox2)]
        } else {
            &WAKE[..if self.bdw { 1 } else { 3 }]
        }
    }

    fn mode(&self) -> u32 {
        if self.icl {
            DISABLE_LEGACY
        } else {
            RUN
        }
    }

    fn entries(&self) -> u32 {
        if self.icl {
            12
        } else {
            6
        }
    }

    fn ptr_mask(&self) -> u32 {
        if self.icl {
            15
        } else {
            7
        }
    }

    fn wake(&mut self) -> bool {
        if !self.io.valid() {
            return false;
        }
        for i in 0..5 {
            if self.icl && i == 2 {
                let fuse = self.io.read(MEDIA_FUSES);
                if fuse & 0x10001 != 0 {
                    return false;
                }
                self.vdbox2 = fuse & 4 == 0;
            }
            let Some(&(req, ack)) = self.domains().get(i) else {
                break;
            };
            if (self.io.read(req) | self.io.read(ack)) & 1 != 0 {
                return false;
            }
            self.wake += 1;
            self.io.write(req, 0x10001);
            if !self.wait(ack, 1, 1) {
                return false;
            }
        }
        self.awake()
    }

    fn awake(&self) -> bool {
        self.io.valid()
            && self.wake == self.domains().len()
            && self.domains()[..self.wake].iter().all(|&(_, ack)| {
                let v = self.io.read(ack);
                v != u32::MAX && v & 1 != 0
            })
    }

    fn plane_state(&self) -> [u32; PLANE.len()] {
        let mut state = PLANE.map(|offset| self.io.read(self.plane + offset));
        state[6] &= ADDRESS | PROTECTED; // a P15s has bit 5 of SURFLIVE set
        state
    }

    /// The plane still shows the picture it showed at admission.
    fn panel(&self) -> bool {
        // Gen9 universal plane 2 can carry the firmware image too, as long
        // as plane 1 stays off.
        (self.plane & 0xfff != 0x280 || self.io.read(self.plane - 0x100) & (1 << 31) == 0)
            && self.plane_state() == self.seen
    }

    /// Whether this plane shows the GOP surface as plain rows of pixels. We
    /// write the same bytes to the same memory as the CPU, so colour order,
    /// alpha, gamma, scaling and 180 degree rotation do not matter.
    fn admit(&mut self) -> Result<(), &'static str> {
        self.seen = self.plane_state();
        let [ctl, stride, pos, size, surf, offset, live] = self.seen;
        if ctl & (1 << 31) == 0 || ctl == u32::MAX {
            return Err("off");
        }
        if self.plane & 0xfff == 0x280 {
            // Do not mistake a positioned or keyed overlay for the picture.
            if self.io.read(self.plane - 0x100) & (1 << 31) != 0
                || pos != 0
                || ctl & (3 << 21) != 0
                || size != self.size
            {
                return Err("firmware picture is under an overlay");
            }
        }
        // SURF may hold a pending flip, SURFLIVE is the address in use.
        if (surf ^ live) & ADDRESS != 0 || (surf | live) & PROTECTED != 0 {
            return Err("firmware picture is about to change or protected");
        }
        if offset != 0 {
            return Err("firmware picture does not start at its first pixel");
        }
        if ctl & (1 << 9) != 0 {
            return Err("firmware picture changes without waiting for the screen");
        }
        if self.bdw {
            let mask = (15 << 26) | (1 << 20) | (1 << 15) | (1 << 10);
            if ctl & mask != 6 << 26 {
                return Err("firmware picture has another format, is turned or tiled");
            }
            if stride != self.pitch {
                return Err("firmware picture has another row length");
            }
        } else {
            if ctl & (15 << 24 | if self.icl { 1 << 23 } else { 0 }) != 4 << 24 {
                return Err("firmware picture has another pixel format");
            }
            if ctl & (7 << 10 | 1 << 15) != 0 {
                return Err("firmware picture is tiled or compressed");
            }
            if ctl & 1 != 0 {
                return Err("firmware picture is rotated by 90 degrees");
            }
            if self.pitch % 64 != 0 || stride & 0x3ff != self.pitch / 64 {
                return Err("firmware picture has another row length");
            }
        }
        if !self.shows(surf & !(PAGE - 1)) {
            return Err("firmware picture lies at another address");
        }
        Ok(())
    }

    /// The firmware can map its picture twice, once for the display and once
    /// for the CPU. Both are fine if they lead to the same memory.
    fn shows(&self, surf: u32) -> bool {
        let (shown, ours) = ((surf / PAGE) as usize, (self.start / PAGE) as usize);
        let count = self.length.div_ceil(PAGE) as usize;
        shown == ours
            || shown + count <= PTE_COUNT
                && (0..count).all(|i| {
                    let (a, b) = (self.io.pte(shown + i), self.io.pte(ours + i));
                    a & b & 1 != 0 && a != u64::MAX && a & !4095 == b & !4095
                })
    }

    /// The page behind a GPU address, as the first entries of the table say.
    fn page(&self, at: u32) -> String {
        match (at / PAGE) as usize {
            index if index < PTE_COUNT => format!("{:x}", self.io.pte(index)),
            _ => "not read".into(),
        }
    }

    /// Everything needed to understand a refusal from a photo of the log.
    fn describe(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for pipe in 0..3 {
            let at = pipe * 0x1000;
            let ps = 0x68180 + pipe * 0x800;
            let conf = self.io.read(0x70008 + at);
            let planes = [0x70180, 0x70280, 0x70380].map(|p| p + at);
            let on = |p: &u32| self.io.read(*p) & (1 << 31) != 0;
            if conf & (1 << 31) == 0 && !planes.iter().any(on) {
                continue;
            }
            lines.push(format!(
                "Intel pipe {}: conf={:08x} src={:08x} scaler={:08x}/{:08x} cursor={:08x} buffers={:08x}/{:08x}",
                pipe,
                conf,
                self.io.read(0x6001c + pipe * 0x1000),
                self.io.read(ps),
                self.io.read(ps + 0x100),
                self.io.read(0x70080 + at),
                self.io.read(0x7017c + at),
                self.io.read(0x7027c + at)
            ));
            for (n, p) in planes.iter().enumerate().filter(|(_, p)| on(p)) {
                let [ctl, stride, pos, size, surf, offset, live] =
                    PLANE.map(|offset| self.io.read(p + offset));
                lines.push(format!(
                    "Intel pipe {} plane {}: ctl={:08x} stride={:x} pos={:x} size={:08x} surf={:x} live={:x} offset={:x} page={}",
                    pipe,
                    n + 1,
                    ctl,
                    stride,
                    pos,
                    size,
                    surf,
                    live,
                    offset,
                    self.page(live)
                ));
            }
        }
        // Values for the pointer: levels of the first plane, frames, self refresh
        let levels = [0x70240, 0x70244, 0x7025c, 0x70268].map(|reg| self.io.read(reg));
        lines.push(format!(
            "Intel buffer: levels={:08x?} y={:08x} frame={:x} refresh={:08x}/{:08x} control={:08x}",
            levels,
            self.io.read(0x70278),
            self.io.read(0x70040),
            self.io.read(0x6f800),
            self.io.read(0x6f900),
            self.io.read(0x45008)
        ));
        lines.push(format!(
            "Intel wanted: start={:x} pitch={} size={:08x} page={}, edp={:08x} pat={:08x}/{:08x} mocs={:08x}",
            self.start,
            self.pitch,
            self.size,
            self.page(self.start),
            self.io.read(0x7f008),
            self.io.read(PRIVATE_PAT),
            self.io.read(PRIVATE_PAT + 4),
            self.io.read(BLT_MOCS)
        ));
        let [compression, refresh, refresh2] = KEEPERS.map(|(register, _)| self.io.read(register));
        lines.push(format!(
            "Intel compression={:08x} self refresh={:08x}/{:08x}",
            compression, refresh, refresh2
        ));
        // A fence shows the CPU plain rows of a picture that is tiled in memory.
        for fence in (0..32).map(|i| FENCES + 8 * i) {
            let (low, high) = (self.io.read(fence), self.io.read(fence + 4));
            if low & 1 != 0 && low != u32::MAX && (low & !4095..=high | 4095).contains(&self.start) {
                lines.push(format!("Intel fence: {:08x}/{:08x}", low, high));
            }
        }
        lines
    }

    /// The display does not read CPU caches, so pixels have to go to memory.
    /// Finds a PAT entry for that instead of changing the table.
    fn find_uncached(&mut self) -> bool {
        let entry = |i: u32| {
            if self.icl {
                self.io.read(PRIVATE_PAT + 4 * i)
            } else {
                self.io.read(PRIVATE_PAT + (i & 4)) >> (8 * (i & 3))
            }
        };
        // i915 keeps entry 3 for this.
        let found = [3, 1, 2, 4, 5, 6, 7].into_iter().find(|&i| entry(i) & 3 == 0);
        let Some(i) = found else { return false };
        self.uncached = u64::from((i & 1) << 3 | (i & 2) << 3 | (i & 4) << 5);
        true
    }

    /// For pages the GPU reads or writes while the CPU may cache them.
    fn sync(&self, page: usize) {
        if !self.coherent {
            self.io.flush(page);
        }
    }

    fn queue_matches(&self, descriptor: [u32; 4]) -> bool {
        descriptor
            .into_iter()
            .enumerate()
            .all(|(i, v)| self.io.read(ELSQ + i as u32 * 4) == v)
    }

    fn execlist_mode(&self) -> bool {
        let v = self.io.read(MODE);
        v != u32::MAX && v & self.mode() != 0
    }

    fn idle_engine(&self) -> bool {
        // Ring idle, not stopped. Do not start a suspended engine.
        self.io.read(MI) & 0x300 == 0x200
    }

    fn pristine(&self) -> bool {
        let peers: &[u32] = if !self.icl {
            &[0x2000, 0x12000, 0x1a000]
        } else if self.vdbox2 {
            &[0x2000, 0x1c0000, 0x1c8000, 0x1d0000]
        } else {
            &[0x2000, 0x1c0000, 0x1c8000]
        };
        self.awake()
            && self.idle_engine()
            && self.io.read(MODE) & self.mode() == 0
            && [0x30, 0x34, 0x38, 0x3c, 0x80]
                .iter()
                .all(|&r| self.io.read(BCS + r) == 0)
            && peers.iter().all(|&r| {
                self.io.read(r + 0x3c) & 1 == 0 && self.io.read(r + 0x29c) & self.mode() == 0
            })
    }

    fn address(&self, page: usize) -> u32 {
        self.ring + page as u32 * PAGE
    }
    fn phys(&self, page: usize) -> u64 {
        self.io.physical() + page as u64 * 4096
    }
    fn own(&self) -> bool {
        self.awake()
            && self.panel()
            && self.mapped == ROOT
            && (0..ROOT).all(|p| self.io.pte(self.ring as usize / 4096 + p) == (self.phys(p) | 1))
    }

    fn table(&mut self, page: usize, index: usize, phys: u64) {
        self.io.store(page, index * 2, phys as u32 | 3);
        self.io.store(page, index * 2 + 1, (phys >> 32) as u32);
    }
    fn map_pixel(&mut self, i: usize, phys: u64) {
        // The low half carries the cache bits next to the address.
        self.table(PT + i / 512, i % 512, phys);
    }

    fn invalidate(&mut self) -> bool {
        if !self.awake() {
            return false;
        }
        fence(Ordering::SeqCst);
        self.io.write(INVALIDATE, 1);
        self.io.read(INVALIDATE) != u32::MAX
    }

    /// Where entry 3 of the PAT lies: register and bits. i915 makes it uncached
    /// too. GGTT accesses use entry 0 and the display uses none, so with an
    /// idle engine nobody uses entry 3.
    fn spare_pat(&self) -> (u32, u32) {
        if self.icl {
            (PRIVATE_PAT + 12, 0xff)
        } else {
            (PRIVATE_PAT, 0xff << 24)
        }
    }

    fn change_pat(&mut self) -> bool {
        let (register, bits) = self.spare_pat();
        let old = self.io.read(register);
        if old == u32::MAX {
            return false;
        }
        self.old_pat = Some(old);
        self.io.write(register, old & !bits);
        let new = self.io.read(register);
        crate::serial_println!("Intel memory types: {:08x} before, {:08x} now", old, new);
        new == old & !bits && self.invalidate()
    }

    /// Firmware or another driver may have set its own memory types.
    fn pat_kept(&self) -> bool {
        let (register, bits) = self.spare_pat();
        self.old_pat.is_none_or(|old| self.io.read(register) == old & !bits)
    }

    fn reserve(&mut self) -> Result<u64, &'static str> {
        let pat = self.io.read(PRIVATE_PAT);
        if pat == u32::MAX {
            return Err("unreadable private PAT");
        }
        self.coherent = matches!(pat & 15, 7 | 15);
        if !self.find_uncached() {
            if !self.may_change_pat {
                return Err(NEEDS_TEST);
            }
            self.needs_pat = true;
            self.uncached = 3 << 3;
        }
        let first = (self.start / PAGE) as usize;
        let count = self.length.div_ceil(PAGE) as usize;
        let mut frames = Vec::new();
        if frames.try_reserve_exact(count).is_err() {
            return Err("no scanout frame list");
        }
        let mut free = 0;
        let mut limit = PREFIX;
        for i in 0..2 * PTE_COUNT {
            if i == PTE_COUNT {
                if self.ring != 0 {
                    break;
                }
                // GGC.GGMS was checked at admission. Nonzero Gen8+ Core
                // encodings provide at least 2 MiB of GGTT PTEs (1 GiB).
                // We need only the first 256 KiB for 128 MiB of GPU VA.
                if !self.io.extend_ggtt() {
                    return Err("GGTT extension unavailable");
                }
                limit = 2 * PREFIX;
                free = 0;
            }
            let pte = self.io.pte(i);
            let phys = pte & !4095;
            if pte == u64::MAX
                || (pte & 1 != 0 && phys.wrapping_sub(self.phys(0)) < PAGES as u64 * 4096)
            {
                return Err("GGTT unreadable or aliases DMA pages");
            }
            if (first..first + count).contains(&i) {
                if pte & 1 == 0 || pte & 2 != 0 || phys == 0 || phys >= 1 << 39 {
                    return Err("invalid scanout GGTT entry");
                }
                frames.push(phys);
                self.map_pixel(i, phys | self.uncached);
            }
            if i >= 256 && pte == 0 {
                free += 1;
                if free == ROOT + 2 && self.ring == 0 {
                    self.ring = (i - ROOT) as u32 * PAGE;
                }
            } else {
                free = 0;
            }
        }
        frames.sort_unstable();
        if frames.windows(2).any(|p| p[0] == p[1]) {
            return Err("duplicate scanout frames");
        }
        if !self.pristine() || !self.panel() {
            return Err("engine or scanout changed");
        }
        if self.ring == 0 {
            return Err("no contiguous GGTT space");
        }
        self.table(ROOT, 0, self.phys(PDP));
        self.table(PDP, 0, self.phys(PD));
        for n in 0..SCRATCH_PT - PT {
            self.table(PD, n, self.phys(PT + n));
        }
        let scratch = (self.address(SCRATCH) / PAGE) as usize;
        if scratch < PTE_COUNT {
            self.map_pixel(scratch, self.phys(SCRATCH));
        } else {
            self.table(PD, scratch / 512, self.phys(SCRATCH_PT));
            self.table(SCRATCH_PT, scratch % 512, self.phys(SCRATCH));
        }
        (0..PAGES).for_each(|page| self.io.flush(page));
        fence(Ordering::SeqCst);
        for p in 0..ROOT {
            let i = self.ring as usize / 4096 + p;
            if self.io.pte(i) != 0 {
                return Err("GGTT reservation changed");
            }
            let entry = self.phys(p) | 1;
            self.io.map(i, entry);
            self.mapped += 1;
            if self.io.pte(i) != entry {
                return Err("GGTT write did not stick");
            }
        }
        self.invalidate()
            .then_some(u64::from(limit))
            .ok_or("GGTT flush failed")
    }

    fn enable(&mut self) -> bool {
        if !self.own() || !self.pristine() {
            return false;
        }
        self.old_mask = self.io.read(MASK);
        self.io.write(MASK, u32::MAX);
        self.io.write(MODE, self.mode() << 16 | self.mode());
        let mode = self.io.read(MODE);
        if mode == u32::MAX {
            // Cannot establish whether the enable reached the engine.
            self.enabled = true;
            return false;
        }
        if mode & self.mode() == 0 {
            self.io.write(MASK, self.old_mask);
            return false;
        }
        self.enabled = true;
        if self.needs_pat && !self.change_pat() {
            return false;
        }
        if !self.bdw && !self.icl {
            let mocs = self.io.read(BLT_MOCS);
            if mocs == u32::MAX {
                return false;
            }
            if mocs & 3 != 1 {
                self.old_mocs = Some(mocs);
                self.io.write(BLT_MOCS, MOCS_UNCACHED);
                if self.io.read(BLT_MOCS) != MOCS_UNCACHED {
                    return false;
                }
            }
        }
        // The execlist registers are undefined until RUN_LIST_ENABLE is set.
        let csb = self.io.read(CSB);
        if csb == u32::MAX {
            return false;
        }
        self.old_csb = csb & (self.ptr_mask() * 0x101);
        if self.old_csb & self.ptr_mask() != self.old_csb >> 8
            || !self.idle_engine()
            || (self.icl && !self.queue_matches([0; 4]))
        {
            return false;
        }
        self.io
            .write(CSB, (self.ptr_mask() << 16 | self.head) * 0x101);
        self.io
            .store(STATUS, if self.icl { 47 } else { 31 }, self.head);
        self.sync(STATUS);
        fence(Ordering::SeqCst);
        self.io.write(HWS, self.address(STATUS));
        self.status_set = true;
        self.idle()
    }

    fn lri(&mut self, at: usize, offsets: &[u32]) {
        let posted = if self.bdw { 0 } else { 1 << 12 };
        self.io.store(
            REGS,
            at,
            (0x22 << 23) | posted | (2 * offsets.len() as u32 - 1),
        );
        for (i, &offset) in offsets.iter().enumerate() {
            self.io.store(REGS, at + 1 + 2 * i, BCS + offset);
        }
    }

    fn context(&mut self, bytes: u32) {
        // Gen9 BCS also saves engine state beyond the first five cache
        // lines. Rebuild that area too, even on a reused logical context.
        // We restore no previous engine payload. Firmware and userspace
        // supply neither context words nor register addresses.
        let gen9 = !self.bdw && !self.icl;
        let words = if gen9 { 171 } else { 80 };
        for i in 0..words {
            self.io.store(REGS, i, 0);
        }
        let common = [
            0x244, 0x34, 0x30, 0x38, 0x3c, 0x168, 0x140, 0x110, 0x11c, 0x114, 0x118, 0x1c0, 0x1c4,
            0x1c8,
        ];
        self.lri(1, &common[..if self.bdw { 11 } else { 14 }]);
        self.lri(
            33,
            &[
                0x3a8, 0x28c, 0x288, 0x284, 0x280, 0x27c, 0x278, 0x274, 0x270,
            ],
        );
        self.lri(65, if self.bdw { &[0x200, 0x28] } else { &[0x200] });
        if gen9 {
            // Gen9 non-render logical ring, DW81-DW169. Hardware expects
            // this block at a fixed offset, including all 32 GPR halves.
            let mut state = [0; 44];
            state[..11].copy_from_slice(&[
                0x28, 0x9c, 0xc0, 0x178, 0x17c, 0x358, 0x170, 0x150, 0x154, 0x158, 0x41c,
            ]);
            for (i, offset) in state[11..43].iter_mut().enumerate() {
                *offset = 0x600 + (i as u32 * 4);
            }
            state[43] = 0x68;
            self.lri(81, &state);
            // Masked clear of STOP_RING in this private context only.
            self.io.store(REGS, 85, 1 << 24);
            self.io.store(REGS, 170, 0x0a << 23); // MI_BATCH_BUFFER_END
        }
        self.io.store(REGS, 3, 0x000f_0009); // inhibit engine restore, preserve context save
        self.io.store(REGS, 7, bytes);
        self.io.store(REGS, 9, self.ring);
        self.io.store(REGS, 11, 1);
        self.io.store(REGS, 51, self.phys(ROOT) as u32);
    }

    fn retire(&mut self) -> bool {
        let first = (self.head + 1) % self.entries();
        let last = (self.head + 2) % self.entries();
        if !self.wait(CSB, self.ptr_mask(), last) {
            return false;
        }
        // CSB entry 0 describes idle -> active. Only the completing
        // active -> idle entry contains a defined context identifier.
        let start = self.io.micros();
        for _ in 0..100_000 {
            self.sync(STATUS);
            fence(Ordering::Acquire);
            if self.io.load(STATUS, 16 + first as usize * 2) & 1 != 0
                && self.io.load(STATUS, 16 + last as usize * 2) & 31 == 0x18
                && self.io.load(STATUS, 17 + last as usize * 2) == self.tag
                && self.idle_engine()
            {
                if !self.own() || self.io.read(HWS) != self.address(STATUS) || !self.execlist_mode()
                {
                    return false;
                }
                if self.icl {
                    // ELSQ retains the last submission. Retire only our own
                    // descriptor, before any page can be unmapped or reused.
                    if !self.queue_matches([self.address(LRCA) | 0x11f, self.tag, 0, 0]) {
                        return false;
                    }
                    self.io.write(ELSQ, 0);
                    self.io.write(ELSQ + 4, 0);
                    if !self.queue_matches([0; 4]) {
                        return false;
                    }
                }
                self.io.write(CSB, (self.ptr_mask() << 24) | (last << 8));
                self.head = last;
                self.in_flight = false;
                return self.idle();
            }
            if self.io.micros().wrapping_sub(start) >= 5000 {
                break;
            }
            core::hint::spin_loop();
        }
        false
    }

    fn release(&mut self) -> bool {
        if self.in_flight {
            return false;
        }
        if self.enabled {
            if !self.own() || !self.idle_engine() || !self.execlist_mode() {
                return false;
            }
            if self.status_set {
                if self.io.read(CSB) & (self.ptr_mask() * 0x101) != self.head * 0x101
                    || (self.icl && !self.queue_matches([0; 4]))
                    || self.io.read(HWS) != self.address(STATUS)
                {
                    return false;
                }
                self.io.write(HWS, 0);
                if self.io.read(HWS) != 0 {
                    return false;
                }
                self.io
                    .write(CSB, (self.ptr_mask() * 0x101 << 16) | self.old_csb);
            }
            // Jobs that never end may still use it, then we do not get here.
            if self.pat_kept() {
                if let Some(pat) = self.old_pat.take() {
                    self.io.write(self.spare_pat().0, pat);
                    self.invalidate();
                }
            }
            if let Some(mocs) = self.old_mocs.take() {
                self.io.write(BLT_MOCS, mocs);
            }
            self.io.write(MODE, self.mode() << 16);
            self.io.write(MASK, self.old_mask);
            if self.io.read(MODE) & self.mode() != 0 {
                return false;
            }
        }
        if self.mapped == 0 {
            return true;
        }
        if !self.awake() {
            return false;
        }
        let base = self.ring as usize / 4096;
        if !(0..self.mapped).all(|p| self.io.pte(base + p) == (self.phys(p) | 1)) {
            return false;
        }
        for p in 0..self.mapped {
            self.io.map(base + p, 0);
            if self.io.pte(base + p) != 0 {
                return false;
            }
        }
        self.invalidate()
    }
}

impl<H: LogicalIo> Queue for Logical<H> {
    fn idle(&self) -> bool {
        self.enabled
            && self.status_set
            && !self.in_flight
            && self.own()
            && self.pat_kept()
            && self.idle_engine()
            && self.io.read(HWS) == self.address(STATUS)
            && self.execlist_mode()
            && (!self.icl || self.queue_matches([0; 4]))
            && self.io.read(CSB) & (self.ptr_mask() * 0x101) == self.head * 0x101
    }
    fn submit(&mut self, cmd: &[u32]) -> bool {
        if cmd.is_empty() || cmd.len() > 14 || cmd.len() % 2 != 0 || !self.idle() {
            return false;
        }
        for (i, &v) in cmd.iter().enumerate() {
            self.io.store(RING, i, v);
        }
        self.context(cmd.len() as u32 * 4);
        self.tag = if self.icl {
            // BCS0, engine class 3, nonzero 11-bit software context ID.
            (3 << 29) | ((self.tag + 32) & 0xffe0).max(32)
        } else {
            ((self.tag + 1) & 0x1f_ffff).max(1)
        };
        // Valid privileged kernel ring, legacy 48-bit PPGTT, reload the
        // directory and context. Broadwell additionally needs L3/LLC coherence.
        let desc = self.address(LRCA) | 0x11f | if self.bdw { 1 << 5 } else { 0 };
        self.sync(RING);
        self.sync(REGS);
        fence(Ordering::SeqCst);
        if !self.idle() {
            return false;
        }
        self.in_flight = true;
        if self.icl {
            // The enhanced queue retains previous slots. Write the empty
            // second descriptor as well before committing with EL_CTRL.
            for (i, word) in [desc, self.tag, 0, 0].into_iter().enumerate() {
                self.io.write(ELSQ + i as u32 * 4, word);
            }
            if !self.queue_matches([desc, self.tag, 0, 0]) {
                return false;
            }
            self.io.write(LOAD, 1);
        } else {
            // Slot 1 is empty. The low DWORD of slot 0 commits the list.
            for word in [0, 0, self.tag, desc] {
                self.io.write(ELSP, word);
            }
        }
        self.retire()
    }
    fn completed(&self) -> u32 {
        self.sync(SCRATCH);
        self.io.scratch(16)
    }
    fn scratch_pixel(&self, x: u32) -> u32 {
        // Pixels bypass the caches, see find_uncached.
        self.io.flush(SCRATCH);
        self.io.scratch(x as usize)
    }
    fn micros(&self) -> u64 {
        self.io.micros()
    }
}

impl<H: LogicalIo> Drop for Logical<H> {
    fn drop(&mut self) {
        if !self.release() {
            self.io.retain_pages();
        }
        for &(request, ack) in self.domains()[..self.wake].iter().rev() {
            self.io.write(request, 1 << 16);
            self.wait(ack, 1, 0);
        }
    }
}

pub(super) fn probe<H: LogicalIo + 'static>(
    dev: &PciDevice,
    fb: &FramebufferInfo,
    io: H,
    may_change_pat: bool,
) -> Result<Box<dyn Blitter>, &'static str> {
    if dev.vendor_id != 0x8086
        || dev.class_code != 3
        || (dev.bus, dev.device, dev.function) != (0, 2, 0)
        || Encoding::for_id(dev.device_id) != Some(Encoding::Wide)
        || fb.gop_owner != Some((0, 2, 0))
        || fb.bpp != 32
        || dev.bars[2] & 15 != 12
        || io.physical() == 0
        || io.physical() % 4096 != 0
        || io.physical() > (1u64 << 32) - PAGES as u64 * 4096
    {
        return Err("invalid device, GOP ownership or DMA address");
    }
    let aperture = (u64::from(dev.bars[3]) << 32) | u64::from(dev.bars[2] & !15);
    let surface = Surface::linear(
        aperture,
        PREFIX.into(),
        fb.addr,
        fb.pitch,
        fb.width,
        fb.height,
    )
    .ok_or("GOP layout outside linear aperture")?;
    let icl = super::blt::ice_lake(dev.device_id);
    let mut q = Logical {
        icl,
        vdbox2: false,
        io,
        bdw: dev.device_id >> 8 == 0x16,
        start: (fb.addr - aperture) as u32,
        pitch: fb.pitch,
        size: (fb.height - 1) << 16 | (fb.width - 1),
        length: fb.pitch.checked_mul(fb.height).ok_or("scanout too large")?,
        plane: 0,
        seen: [0; PLANE.len()],
        coherent: false,
        uncached: 0,
        old_mocs: None,
        may_change_pat,
        needs_pat: false,
        old_pat: None,
        ring: 0,
        wake: 0,
        mapped: 0,
        old_mask: 0,
        old_csb: 0,
        enabled: false,
        status_set: false,
        in_flight: false,
        head: if icl { 11 } else { 5 },
        tag: 0,
    };
    if !q.wake() {
        return Err("GT forcewake unavailable");
    }
    if !q.pristine() {
        return Err("engine busy or already configured");
    }
    // SKL universal plane registers are spaced 0x100 per plane, 0x1000
    // per pipe. Prefer the original primary plane on every pipe first.
    let gen9 = super::blt::gen9(dev.device_id);
    let lines = q.describe();
    lines.iter().for_each(|line| crate::serial_println!("{}", line));
    for (register, why) in KEEPERS {
        if q.io.read(register) & (1 << 31) != 0 {
            super::keep_report(lines);
            return Err(why);
        }
    }
    let mut refused = "no firmware picture is on";
    for candidate in 0..if gen9 { 6 } else { 3 } {
        q.plane = 0x70180 + (candidate % 3) * 0x1000 + (candidate / 3) * 0x100;
        let admitted = q.admit();
        if let Err(why) = admitted {
            if why != "off" {
                refused = why;
            }
        } else {
            let scratch_limit = q.reserve()?;
            if !q.enable() {
                return Err("BCS enable or status buffer failed");
            }
            let scratch = q.address(SCRATCH);
            let engine = Engine::probe_checked(q, dev.device_id, surface, scratch, scratch_limit)?;
            return Ok(Box::new(engine));
        }
    }
    super::keep_report(lines);
    Err(refused)
}

#[cfg(test)]
#[path = "../../../tests/graphics/intel_execlists.rs"]
mod tests;
