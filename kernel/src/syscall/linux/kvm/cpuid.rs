//! Translate variable-length kvm_cpuid2 buffers. The ABI has an eight-byte
//! header followed by 40-byte entries with three reserved dwords each.
use super::*;
use handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
use virt::{svm, CpuidEntry};
const MAX: usize = 256;
const HEADER: usize = 8;
const SIZE: usize = 40;

fn count(ptr: u64) -> Result<usize, u64> {
    let bytes = copy_user_bytes(ptr, HEADER, HEADER).ok_or(linux_err(EFAULT))?;
    Ok(u32::from_ne_bytes(bytes[..4].try_into().unwrap()) as usize)
}

// These leaves describe the guest ABI implemented by LXE, independently
// of the outer CPU. Native AVM keeps its own hypervisor signature.
const CLOCK_FEATURES: u32 = (1 << 0) | (1 << 3);

fn filter(entry: &mut CpuidEntry, supported: bool) {
    match entry.function {
        0x4000_0000 => {
            entry.eax = if supported {
                0x4000_0001
            } else {
                entry.eax.min(0x4000_0001)
            };
            entry.ebx = u32::from_le_bytes(*b"KVMK");
            entry.ecx = u32::from_le_bytes(*b"VMKV");
            entry.edx = u32::from_le_bytes([b'M', 0, 0, 0]);
        }
        0x4000_0001 => {
            entry.eax = if supported {
                CLOCK_FEATURES
            } else {
                entry.eax & CLOCK_FEATURES
            };
            entry.ebx = 0;
            entry.ecx = 0;
            entry.edx = 0;
        }
        _ => svm::filter_cpuid(entry),
    }
}

fn supported() -> Vec<svm::IndexedCpuid> {
    let mut list = Vec::new();
    let max = crate::arch::x86::cpuid::cpuid(0, 0).0.min(7);
    let ext = crate::arch::x86::cpuid::cpuid(0x80000000, 0)
        .0
        .min(0x80000008);
    for function in (0..=max)
        .chain(0x4000_0000..=0x4000_0001)
        .chain(0x80000000..=ext)
    {
        let (eax, ebx, ecx, edx) = crate::arch::x86::cpuid::cpuid(function, 0);
        let mut entry = CpuidEntry {
            function,
            index: 0,
            eax,
            ebx,
            ecx,
            edx,
        };
        filter(&mut entry, true);
        match function {
            0 => entry.eax = max,
            1 => {
                entry.ebx = (entry.ebx & 0xffff) | (1 << 16);
                entry.edx &= !(1 << 28);
            }
            2..=6 => continue,
            0x8000_0001 => entry.ecx &= !(1 << 22),
            0x8000_0008 => entry.ecx = 0,
            _ => {}
        }
        list.push(svm::IndexedCpuid {
            entry,
            indexed: function == 7,
            stateful: false,
            next: AtomicBool::new(false),
        });
    }
    list
}

pub(super) fn get(ptr: u64, cpu: Option<(u32, u32)>) -> u64 {
    let n = match count(ptr) {
        Ok(n) => n,
        Err(e) => return e,
    };
    let entries = cpu
        .and_then(|(id, cpu)| svm::vcpu_cpuid(id, cpu))
        .unwrap_or_else(|| Arc::new(supported()));
    if entries.len() > n {
        return linux_err(E2BIG);
    }
    let mut bytes = alloc::vec![0;HEADER+entries.len()*SIZE];
    bytes[..4].copy_from_slice(&(entries.len() as u32).to_ne_bytes());
    for (out, item) in bytes[HEADER..].chunks_exact_mut(SIZE).zip(entries.iter()) {
        let e = &item.entry;
        let values = [
            e.function,
            e.index,
            item.indexed as u32
                | ((item.stateful as u32) << 1)
                | ((item.next.load(Ordering::Relaxed) as u32) << 2),
            e.eax,
            e.ebx,
            e.ecx,
            e.edx,
        ];
        for (dst, val) in out.chunks_exact_mut(4).zip(values) {
            dst.copy_from_slice(&val.to_ne_bytes());
        }
    }
    if copy_to_user_bytes(ptr, &bytes, bytes.len()) {
        0
    } else {
        linux_err(EFAULT)
    }
}

pub(super) fn set(id: u32, cpu: u32, ptr: u64) -> u64 {
    let n = match count(ptr) {
        Ok(n) => n,
        Err(e) => return e,
    };
    if n > MAX {
        return linux_err(E2BIG);
    }
    let Some(bytes) = copy_user_bytes(ptr, HEADER + n * SIZE, HEADER + MAX * SIZE) else {
        return linux_err(EFAULT);
    };
    let mut list = Vec::with_capacity(n);
    for item in bytes[HEADER..].chunks_exact(SIZE) {
        let at = |i: usize| u32::from_ne_bytes(item[4 * i..4 * i + 4].try_into().unwrap());
        if at(2) & !7 != 0 {
            return linux_err(EINVAL);
        }
        let mut entry = CpuidEntry {
            function: at(0),
            index: at(1),
            eax: at(3),
            ebx: at(4),
            ecx: at(5),
            edx: at(6),
        };
        filter(&mut entry, false);
        list.push(svm::IndexedCpuid {
            entry,
            indexed: at(2) & 1 != 0,
            stateful: at(2) & 2 != 0,
            next: AtomicBool::new(at(2) & 4 != 0),
        });
    }
    if svm::set_vcpu_cpuid(id, cpu, Arc::new(list)) {
        0
    } else {
        linux_err(EIO)
    }
}
