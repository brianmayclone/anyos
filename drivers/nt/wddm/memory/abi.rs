// SPDX-License-Identifier: MIT
//! Layouts for memory of the card in the display driver interface for x64, after
//! Microsoft's public description of d3dkmddi.h, and d3dukmdt.h (MIT License).
//! Plain data: addresses stay numbers here.
use super::tables::Place;
use alloc::vec::Vec;

/// DXGK_QUERYADAPTERINFOTYPE
pub mod query {
    pub const DRIVER_CAPS: u32 = 1;
    pub const POWER_COMPONENTS: u32 = 6;
    pub const SEGMENTS: u32 = 11;
    pub const GPU_MMU_CAPS: u32 = 13;
    pub const PAGE_TABLE_LEVEL: u32 = 14;
    pub const PHYSICAL_ADAPTER: u32 = 15;
}

/// DXGKARG_QUERYADAPTERINFO
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Query {
    pub kind: u32,
    pub input: u64,
    pub input_bytes: u32,
    pub output: u64,
    pub output_bytes: u32,
    pub flags: u32,
    pub process: u64,
}

/// DXGK_QUERYSEGMENTOUT4. Asked twice: first without a list, for the number.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Segments {
    pub count: u32,
    pub list: u64,
    pub paging_segment: SegmentId,
    pub paging_bytes: u32,
    pub paging_private_bytes: u32,
    pub stride: u64,
}

/// DXGK_SEGMENTDESCRIPTOR4
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Segment {
    pub flags: u32,
    pub base: u64,
    pub size: u64,
    pub commit_limit: u64,
    pub system_end: u64,
    /// Where the processor sees it, or the window of the card for that
    pub cpu: u64,
    pub window_pages: u32,
    pub padding: u32,
    pub invalid_ranges: u32,
    pub protected_start: u64,
    pub protected_size: u64,
    pub protected_align: u32,
    pub protected_count: u32,
    pub protected_reserve: u32,
    pub firmware_ranges: u32,
}

/// DXGK_GPUMMUCAPS
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MmuCaps {
    pub flags: u32,
    pub update_mode: u32,
    pub address_bits: u32,
    pub leaf_64k_bytes: u32,
    pub levels: u32,
    pub legacy: u32,
}

/// Bits of `MmuCaps::flags`
pub mod can {
    pub const READ_ONLY: u32 = 1 << 0;
    pub const NO_EXECUTE: u32 = 1 << 1;
    pub const ZERO: u32 = 1 << 2;
    pub const COHERENT: u32 = 1 << 4;
    /// Tables of a program change only while nothing of it runs.
    pub const ONLY_IDLE: u32 = 1 << 5;
    /// An entry one level above the pages names two tables: one for small pages and
    /// one for those of 64 KiB.
    pub const TWO_TABLES: u32 = 1 << 7;
}

/// DXGK_PAGE_TABLE_LEVEL_DESC
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Level {
    pub index_bits: u32,
    pub segment: SegmentId,
    pub paging_segment: SegmentId,
    pub bytes: u32,
    pub align: u32,
}

/// DXGKARG_SETROOTPAGETABLE
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SetRoot {
    pub context: u64,
    pub table: Physical,
    pub entries: u32,
}

/// DXGK_ALLOCATIONINFO
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct AllocationInfo {
    pub private: u64,
    pub private_bytes: u32,
    pub align: u32,
    pub size: u64,
    pub pitch_size: u64,
    pub bank: u32,
    pub preferred: u32,
    pub read_segments: u32,
    /// The one that counts since WDDM 2. Bit 0 is segment 1.
    pub segments: u32,
    pub eviction_segments: u32,
    pub adapter: u32,
    pub handle: u64,
    pub flags: u32,
    pub hint: u64,
    pub priority: u32,
    pub flags2: u32,
}

impl AllocationInfo {
    /// The segments that are allowed, as `Place` counts them: first those that the driver
    /// prefers, the best one first, then the others. One may be fast memory of the card
    /// and another one an aperture, so the order decides how fast the card works.
    pub fn allowed(&self) -> Vec<u32> {
        // DXGK_SEGMENTPREFERENCE: five times the number of a segment and a direction.
        let wished = (0..5).filter_map(|i| (self.preferred >> (6 * i) & 31).checked_sub(1));
        let mut all = Vec::new();
        for i in wished.chain(0..32) {
            if self.segments & 1 << i != 0 && !all.contains(&i) {
                all.push(i);
            }
        }
        all
    }
}

/// DXGK_CREATECONTEXTALLOCATIONFLAGS: MapGpuVirtualAddress
pub const MAP_ADDRESS: u32 = 1 << 1;
/// DXGKARGCB_CREATECONTEXTALLOCATION: memory that the driver asks for itself
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DriverAllocation {
    /// `MAP_ADDRESS` and others
    pub kind: u32,
    pub adapter: u64,
    /// Our names of the device and the context, or 0 for those of the system
    pub device: u64,
    pub context: u64,
    pub theirs: u64,
    pub size: u64,
    pub align: u32,
    pub segments: u32,
    pub eviction_segments: u32,
    pub preferred: u32,
    pub bank: u32,
    pub flags: u32,
    pub ours: u64,
    pub index: u32,
}

/// DXGKARGCB_MAPCONTEXTALLOCATION
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DriverMap {
    pub base: u64,
    pub low: u64,
    pub high: u64,
    pub allocation: u64,
    pub first_page: u64,
    pub pages: u64,
    /// D3DDDIGPUVIRTUALADDRESS_PROTECTION_TYPE, see `protect`
    pub protection: u64,
    pub driver_protection: u64,
}
pub mod protect {
    pub const WRITE: u64 = 1 << 0;
    pub const EXECUTE: u64 = 1 << 1;
}

/// DXGKARGCB_UPDATECONTEXTALLOCATION
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DriverUpdate {
    pub allocation: u64,
    pub private: u64,
    pub private_bytes: u32,
}

/// DXGKARGCB_RESERVEGPUVIRTUALADDRESSRANGE
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DriverRange {
    pub process: u64,
    pub bytes: u64,
    pub align: u32,
    pub start: u64,
    pub base: u64,
    pub flags: u32,
}

/// DXGK_PHYSICALADAPTERCAPS
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PhysicalAdapter {
    pub nodes: u16,
    pub paging_node: u16,
    pub handle: u64,
    pub flags: u32,
    pub protected_node: u32,
    pub copy_node: u32,
}

/// DXGK_OPENALLOCATIONINFO
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct OpenInfo {
    pub ours: u32,
    pub private: u64,
    pub private_bytes: u32,
    pub handle: u64,
}

/// DXGKARG_OPENALLOCATION
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct OpenAllocation {
    pub count: u32,
    pub list: u64,
    pub private: u64,
    pub private_bytes: u32,
    pub flags: u32,
    pub part: u32,
    pub part_offset: u64,
    pub pitch: u32,
}

/// DXGKARG_DESTROYALLOCATION, and with its first two fields DXGKARG_CLOSEALLOCATION
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HandleList {
    pub count: u32,
    pub list: u64,
    pub resource: u64,
    pub flags: u32,
}

/// DXGKARG_CREATEALLOCATION
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct CreateAllocation {
    pub private: u64,
    pub private_bytes: u32,
    pub count: u32,
    pub list: u64,
    pub resource: u64,
    pub flags: u32,
}

/// How the driver counts segments: from 1, and 0 means memory of the computer. A
/// `Place` counts from 0. The number is private, so that the two can never be
/// taken for each other.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SegmentId(u32);

impl SegmentId {
    pub const COMPUTER: Self = Self(0);

    pub fn card(index: u32) -> Option<Self> {
        Some(Self(index.checked_add(1)?))
    }

    pub fn number(self) -> u32 {
        self.0
    }

    /// As `Place` counts, or None for memory of the computer
    pub fn index(self) -> Option<u32> {
        self.0.checked_sub(1)
    }
}

/// D3DGPU_PHYSICAL_ADDRESS
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Physical {
    segment: SegmentId,
    padding: u32,
    offset: u64,
}

impl Physical {
    /// In a segment of the card
    pub fn card(place: Place) -> Option<Self> {
        Some(Self { segment: SegmentId::card(place.segment)?, padding: 0, offset: place.offset })
    }

    /// In memory of the computer
    pub fn computer(address: u64) -> Self {
        Self { segment: SegmentId::COMPUTER, padding: 0, offset: address }
    }

    /// Not a place at all: DXGK_PAGETABLEUPDATEADDRESS has a virtual address here,
    /// if the page tables are changed through one.
    pub fn address(address: u64) -> Self {
        Self { segment: SegmentId(address as u32), padding: (address >> 32) as u32, offset: 0 }
    }

    pub fn segment(self) -> SegmentId {
        self.segment
    }

    pub fn offset(self) -> u64 {
        self.offset
    }
}

/// DXGK_PTE: what an entry shall say. The driver turns it into its own form.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub flags: u64,
    pub address: u64,
}

impl Entry {
    const VALID: u64 = 1 << 0;
    const ZERO: u64 = 1 << 1;
    const COHERENT: u64 = 1 << 2;
    const READ_ONLY: u64 = 1 << 3;
    const NO_EXECUTE: u64 = 1 << 4;

    /// The card must not touch it.
    pub const INVALID: Self = Self { flags: 0, address: 0 };
    /// Reads give zero.
    pub const EMPTY: Self = Self { flags: Self::ZERO, address: 0 };

    /// A page there. None for what an entry cannot say.
    pub fn page(at: Physical, write: bool, execute: bool) -> Option<Self> {
        let mut entry = Self::table(at)?;
        if !write {
            entry.flags |= Self::READ_ONLY;
        }
        if !execute {
            entry.flags |= Self::NO_EXECUTE;
        }
        Some(entry)
    }

    /// Without the bits that the card does not know. Where it cannot answer with
    /// zero, it finds nothing.
    pub fn fit(mut self, flags: u32) -> Self {
        for (known, bit) in [
            (can::READ_ONLY, Self::READ_ONLY),
            (can::NO_EXECUTE, Self::NO_EXECUTE),
            (can::ZERO, Self::ZERO),
            (can::COHERENT, Self::COHERENT),
        ] {
            if flags & known == 0 {
                self.flags &= !bit;
            }
        }
        self
    }

    /// The table below, for the higher levels. The card has to see memory of the
    /// computer as the processor left it.
    pub fn table(at: Physical) -> Option<Self> {
        if at.segment.0 > 31 || at.offset % super::PAGE != 0 {
            return None;
        }
        let coherent = if at.segment == SegmentId::COMPUTER { Self::COHERENT } else { 0 };
        Some(Self { flags: Self::VALID | coherent | u64::from(at.segment.0) << 5, address: at.offset >> 12 })
    }
}

/// DXGK_BUILDPAGINGBUFFER_OPERATION, those up to WDDM 2.7 that are used here
pub mod operation {
    pub const MAP_APERTURE: u32 = 5;
    pub const UNMAP_APERTURE: u32 = 6;
    pub const TRANSFER: u32 = 8;
    pub const FILL: u32 = 9;
    pub const INIT_CONTEXT: u32 = 10;
    pub const UPDATE_TABLE: u32 = 11;
    pub const FLUSH: u32 = 12;
    pub const UPDATE_CONTEXT: u32 = 13;
    pub const NOTIFY_RESIDENCY: u32 = 15;
}

/// DXGK_BUILDPAGINGBUFFER_TRANSFERVIRTUAL
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Transfer {
    pub allocation: u64,
    pub offset: u64,
    pub bytes: u64,
    pub source: u64,
    pub target: u64,
    pub source_table: u64,
    pub direction: u32,
    pub flags: u32,
    pub target_table: u64,
}

/// CpuVisible and Protected in the flags of memory for a context. If only apertures
/// are allowed for it, the processor sees it in one piece as long as it is there.
pub const SEEN_WHOLE: u32 = 1 << 0 | 1 << 3;

/// InitContextResource in DXGKARG_BUILDPAGINGBUFFER
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct InitContext {
    pub allocation: u64,
    pub segment: SegmentId,
    pub offset: u64,
    /// Where the processor sees it. Only for memory in an aperture, if the driver
    /// has asked for it, see `SEEN_WHOLE`.
    pub seen: u64,
    pub address: u64,
}

/// ExplicitResidencyNotification in DXGK_ALLOCATIONINFOFLAGS: the driver has to hear
/// where such memory is, or that it is gone.
pub const TELL_PLACE: u32 = 0x1_0000;

/// DXGK_BUILDPAGINGBUFFER_NOTIFYRESIDENCY. `place` is all zero when it goes away.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Residency {
    pub allocation: u64,
    pub place: Physical,
    pub there: u32,
}

/// DXGK_BUILDPAGINGBUFFER_UPDATECONTEXTALLOCATION
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct UpdateContext {
    pub address: u64,
    pub bytes: u64,
    pub private: u64,
    pub private_bytes: u32,
}

/// DXGK_BUILDPAGINGBUFFER_FILLVIRTUAL
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Fill {
    pub allocation: u64,
    pub offset: u64,
    pub bytes: u64,
    pub pattern: u32,
    pub target: u64,
}

/// DXGK_PAGETABLEUPDATEMODE
pub mod mode {
    pub const PROCESSOR: u32 = 0;
    pub const CARD_VIRTUAL: u32 = 1;
    pub const CARD_PHYSICAL: u32 = 2;
}

/// In `UpdateTable::flags`: one entry stands for all.
pub const REPEAT: u32 = 1;

/// DXGK_BUILDPAGINGBUFFER_UPDATEPAGETABLE
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct UpdateTable {
    pub level: u32,
    pub allocation: u64,
    /// A physical address, or a virtual one in the first half, as `MmuCaps` says
    pub table: Physical,
    pub entries: u64,
    pub first: u32,
    pub count: u32,
    pub reserved: u32,
    pub flags: u32,
    pub protection: u64,
    pub offset: u64,
    pub process: u64,
    pub mode: u32,
    pub entries_64k: u64,
    pub first_address: u64,
}

/// DXGKARG_MAPCPUHOSTAPERTURE. `window` and `memory` are lists of pages, counted in
/// the size of the segment's pages from the start of the window and of the segment.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MapWindow {
    pub allocation: u64,
    pub segment: u16,
    pub adapter: u16,
    pub count: u64,
    pub window: u64,
    pub memory: u64,
}

/// DXGKARG_UNMAPCPUHOSTAPERTURE
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct UnmapWindow {
    pub count: u64,
    pub window: u64,
    pub segment: u16,
    pub adapter: u16,
}

/// DXGK_BUILDPAGINGBUFFER_FLUSHTLB
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Flush {
    pub root: Physical,
    pub process: u64,
    pub start: u64,
    pub end: u64,
}

/// MapApertureSegment. `list` is an MDL.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MapAperture {
    pub device: u64,
    pub allocation: u64,
    pub segment: SegmentId,
    pub first_page: u64,
    pub pages: u64,
    pub list: u64,
    pub flags: u32,
    pub list_offset: u32,
}

/// UnmapApertureSegment
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct UnmapAperture {
    pub device: u64,
    pub allocation: u64,
    pub segment: SegmentId,
    pub first_page: u64,
    pub pages: u64,
    pub dummy: u64,
}

/// What belongs to the operation. The reserved words give it its size.
#[repr(C)]
#[derive(Clone, Copy)]
pub union Work {
    pub transfer: Transfer,
    pub fill: Fill,
    pub update: UpdateTable,
    pub flush: Flush,
    pub map: MapAperture,
    pub unmap: UnmapAperture,
    pub init: InitContext,
    pub context: UpdateContext,
    pub residency: Residency,
    pub reserved: [u32; 64],
}

/// DXGKARG_BUILDPAGINGBUFFER. The driver moves `buffer` on and lowers the sizes.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Paging {
    pub buffer: u64,
    pub bytes: u32,
    pub private: u64,
    pub private_bytes: u32,
    pub operation: u32,
    /// How far the driver came, if one buffer is not enough. Starts at 0.
    pub progress: u32,
    pub work: Work,
    pub context: u64,
    pub buffer_address: u64,
    pub written: u32,
}
