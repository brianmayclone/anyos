//! Entries of the last page table level.
//!
//! Shared code describes a page with the flags in `soft`. The tables hold
//! VMSAv8-64 descriptors. `encode` and `decode` are the only translation.
//!
//! What the processor ignores in a valid descriptor carries the rest:
//! bit 51 says that the page may be written, also while the processor still
//! refuses it, and bits 55 to 58 hold the kind of the page. Bit 51 is free
//! only while TCR_EL1.HD is 0.
//!
//! A page without access is not valid for the processor. With a valid
//! descriptor, EL0 could still execute a page that it may not read.

/// The flags of shared code. Some callers write them as numbers.
pub mod soft {
    pub const PRESENT: u64 = 1 << 0;
    pub const WRITABLE: u64 = 1 << 1;
    pub const USER: u64 = 1 << 2;
    /// Write-combining, used for picture memory.
    pub const COMBINING: u64 = 1 << 3;
    pub const UNCACHED: u64 = 1 << 4;
    /// Only here: not written since `clear_pte_dirty`.
    pub const CLEAN: u64 = 1 << 5;
    pub const DIRTY: u64 = 1 << 6;
    pub const BORROWED: u64 = 1 << 9;
    /// Copy on write if present, else a guard page.
    pub const COW: u64 = 1 << 10;
    pub const GUARD: u64 = 1 << 10;
    pub const COW_READONLY: u64 = 1 << 11;
    pub const SHARED: u64 = 1 << 52;
    pub const USER_NONE: u64 = 1 << 53;
    pub const SHARED_READONLY: u64 = 1 << 54;
    pub const FILE_COW: u64 = 1 << 55;
    pub const PRIVATE_DEVICE: u64 = 1 << 56;
    pub const GUEST_RAM: u64 = 1 << 57;
    pub const COW_SETTLING: u64 = 1 << 58;
    pub const NX: u64 = 1 << 63;
}
use soft::*;

pub const ADDRESS: u64 = 0x0000_FFFF_FFFF_F000;

const VALID: u64 = 1 << 0;
const PAGE: u64 = 1 << 1;
// Numbers of the memory types in MAIR_EL1, see boot.S and mmu.rs.
const DEVICE: u64 = 0 << 2;
const WRITE_BACK: u64 = 1 << 2;
const NOT_CACHED: u64 = 2 << 2;
const MEMORY_TYPE: u64 = 7 << 2;
const EL0: u64 = 1 << 6;
const READ_ONLY: u64 = 1 << 7;
const INNER_SHAREABLE: u64 = 3 << 8;
const ACCESSED: u64 = 1 << 10;
const NOT_GLOBAL: u64 = 1 << 11;
const MAY_WRITE: u64 = 1 << 51;
const PXN: u64 = 1 << 53;
const UXN: u64 = 1 << 54;
const KIND: u32 = 55;
// Only in descriptors that are not valid, where the processor reads nothing.
const NO_ACCESS: u64 = 1 << 59;
const ABSENT: u64 = 1 << 60;
const ABSENT_GUARD: u64 = 1 << 61;
const ABSENT_NONE: u64 = 1 << 62;

/// The position is the number in bits 55 to 58. Pages with `CLEAN` have
/// numbers of their own, so that a page keeps it when it may not be written.
const KINDS: [u64; 14] = [
    0,
    GUEST_RAM,
    COW,
    COW | FILE_COW,
    COW | COW_SETTLING,
    SHARED,
    SHARED | CLEAN,
    SHARED | SHARED_READONLY,
    SHARED | SHARED_READONLY | CLEAN,
    SHARED | GUEST_RAM,
    SHARED | SHARED_READONLY | GUEST_RAM,
    SHARED | BORROWED,
    BORROWED,
    BORROWED | PRIVATE_DEVICE,
];
const KIND_FLAGS: u64 = GUEST_RAM | COW | FILE_COW | COW_SETTLING | SHARED | SHARED_READONLY
    | CLEAN | BORROWED | PRIVATE_DEVICE;
const KNOWN: u64 = PRESENT | WRITABLE | USER | COMBINING | UNCACHED | DIRTY | COW_READONLY
    | USER_NONE | NX | KIND_FLAGS | ADDRESS;

/// The descriptor for a page, or None for flags that contradict each other
/// or that ARM64 does not know.
///
/// A page counts as written unless `CLEAN` is set. So a new page needs no
/// fault for its first write.
pub fn encode(entry: u64) -> Option<u64> {
    // Only a present page can have been written.
    let entry = if entry & PRESENT == 0 { entry & !DIRTY } else { entry };
    if entry == 0 {
        return Some(0);
    }
    if entry & !KNOWN != 0
        || entry & (USER | USER_NONE) == USER | USER_NONE
        || entry & (CLEAN | DIRTY) == CLEAN | DIRTY
    {
        return None;
    }
    let present = entry & PRESENT != 0;
    let guard = !present && entry & GUARD != 0;
    let flags = if guard { entry & !GUARD } else { entry };
    let kind = KINDS.iter().position(|&k| k == flags & KIND_FLAGS)? as u64;
    let cow = flags & COW != 0;
    if (cow && flags & WRITABLE != 0) || (!cow && flags & COW_READONLY != 0) {
        return None;
    }

    // A copy on write is written after copying, if that is allowed at all.
    let may_write = if cow { flags & COW_READONLY == 0 } else { flags & WRITABLE != 0 };
    let mut d = flags & ADDRESS | PAGE | ACCESSED | INNER_SHAREABLE | kind << KIND;
    d |= if flags & UNCACHED != 0 {
        DEVICE
    } else if flags & COMBINING != 0 {
        NOT_CACHED
    } else {
        WRITE_BACK
    };
    if may_write {
        d |= MAY_WRITE;
    }
    if flags & WRITABLE == 0 || flags & CLEAN != 0 {
        d |= READ_ONLY;
    }
    // The kernel never executes pages of programs, and programs never those
    // of the kernel.
    if flags & (USER | USER_NONE) != 0 {
        d |= NOT_GLOBAL | PXN;
        if flags & NX != 0 {
            d |= UXN;
        }
        if flags & USER != 0 {
            d |= EL0;
        }
    } else {
        d |= UXN;
        if flags & NX != 0 {
            d |= PXN;
        }
    }
    if !present {
        d |= ABSENT;
        if guard {
            d |= ABSENT_GUARD;
        }
        if flags & USER_NONE != 0 {
            d |= ABSENT_NONE;
        }
    } else if flags & USER_NONE != 0 {
        d |= NO_ACCESS;
    } else {
        d |= VALID;
    }
    Some(d)
}

/// The flags of a descriptor that `encode` made. `UNCACHED` stands for every
/// kind of device memory.
pub fn decode(d: u64) -> u64 {
    if d == 0 {
        return 0;
    }
    // An unknown number never lets the caller free the frame.
    let kind = KINDS.get((d >> KIND & 15) as usize).copied().unwrap_or(BORROWED);
    let mut entry = d & ADDRESS | kind;
    let valid = d & VALID != 0;
    if valid || d & NO_ACCESS != 0 {
        entry |= PRESENT;
    } else if d & ABSENT_GUARD != 0 {
        entry |= GUARD;
    }
    if !valid && d & (NO_ACCESS | ABSENT_NONE) != 0 {
        entry |= USER_NONE;
    }
    if d & EL0 != 0 {
        entry |= USER;
    }
    if kind & COW != 0 {
        if d & MAY_WRITE == 0 {
            entry |= COW_READONLY;
        }
    } else if d & MAY_WRITE != 0 {
        entry |= WRITABLE;
    }
    if kind & CLEAN == 0 && entry & PRESENT != 0 {
        entry |= DIRTY;
    }
    entry |= match d & MEMORY_TYPE {
        DEVICE => UNCACHED,
        NOT_CACHED => COMBINING,
        _ => 0,
    };
    let never = if d & NOT_GLOBAL != 0 { UXN } else { PXN };
    if d & never != 0 {
        entry |= NX;
    }
    entry
}

/// Stands in a table while an entry is replaced. The processor sees no page,
/// readers wait for the new entry. `encode` never makes it.
pub const CHANGING: u64 = 1 << 63;

/// The processor uses this descriptor and may keep it in its TLB.
pub fn is_valid(d: u64) -> bool {
    d & VALID != 0
}

/// Whether a page can no longer be written. The loader of a program maps it
/// for all, writes the code and then takes the right to write back.
pub fn seals(old: u64, new: u64) -> bool {
    old & (VALID | READ_ONLY) == VALID && new & READ_ONLY != 0
}

/// Programs may execute this page.
pub fn runs_code(d: u64) -> bool {
    d & (VALID | EL0 | UXN) == VALID | EL0
}

/// The write is allowed, and only the note that the page is clean stops it.
pub fn is_first_write(d: u64) -> bool {
    const REFUSED: u64 = VALID | MAY_WRITE | READ_ONLY;
    d & REFUSED == REFUSED && decode(d) & CLEAN != 0
}

/// Whether the old descriptor has to be invalid for a moment before the new
/// one is written. Only rights and own marks may change in place.
pub fn needs_break(old: u64, new: u64) -> bool {
    const FIXED: u64 = ADDRESS | MEMORY_TYPE | INNER_SHAREABLE | NOT_GLOBAL;
    old & VALID != 0 && new & VALID != 0 && (old ^ new) & FIXED != 0
}

/// Tries every combination of flags. It must be refused, or come back
/// unchanged with a descriptor that allows exactly what the flags say.
/// Returns how many were accepted, or the first wrong one.
#[cfg(any(test, feature = "kunit"))]
pub fn check() -> Result<usize, u64> {
    const BITS: [u64; 19] = [
        PRESENT, WRITABLE, USER, COMBINING, UNCACHED, CLEAN, DIRTY, BORROWED, COW, COW_READONLY,
        SHARED, USER_NONE, SHARED_READONLY, FILE_COW, PRIVATE_DEVICE, GUEST_RAM, COW_SETTLING, NX,
        0x0000_1234_5678_9000,
    ];
    let mut accepted = 0;
    for choice in 1u32..1 << BITS.len() {
        let mut entry = 0;
        for (i, bit) in BITS.iter().enumerate() {
            if choice >> i & 1 != 0 {
                entry |= bit;
            }
        }
        let Some(d) = encode(entry) else { continue };
        accepted += 1;
        let mut want = entry & !DIRTY;
        if entry & UNCACHED != 0 {
            want &= !COMBINING;
        }
        let valid = entry & PRESENT != 0 && entry & USER_NONE == 0;
        let user = entry & USER != 0;
        let write = entry & WRITABLE != 0;
        let clean = entry & CLEAN != 0;
        let run = entry & NX == 0;
        let same = (d != 0 || want == 0) && decode(d) & !DIRTY == want && encode(decode(d)) == Some(d);
        let rights = !valid
            || (d >> 59 & 15 == 0
                && (d & EL0 != 0) == user
                && (d & READ_ONLY == 0) == (write && !clean)
                && is_first_write(d) == (write && clean)
                && (d & UXN == 0) == (user && run)
                && (d & PXN == 0) == (!user && run));
        if !same || (d & VALID != 0) != valid || !rights {
            return Err(entry);
        }
    }
    Ok(accepted)
}
