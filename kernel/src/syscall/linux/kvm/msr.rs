//! KVM guest MSR enumeration and partial batch transfers.
use super::*;
use handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
use virt::svm;

fn count(ptr: u64) -> Result<usize, u64> {
    let n = copy_user_bytes(ptr, 4, 4).ok_or(linux_err(EFAULT))?;
    Ok(u32::from_ne_bytes(n[..].try_into().unwrap()) as usize)
}

pub(super) fn list(ptr: u64) -> u64 {
    let n = match count(ptr) {
        Ok(n) => n,
        Err(e) => return e,
    };
    let total = svm::GUEST_MSRS.len();
    let mut result = Vec::with_capacity((total + 1) * 4);
    result.extend_from_slice(&(total as u32).to_ne_bytes());
    if n >= total {
        for &index in svm::GUEST_MSRS {
            result.extend_from_slice(&index.to_ne_bytes());
        }
    }
    if !copy_to_user_bytes(ptr, &result, result.len()) {
        return linux_err(EFAULT);
    }
    if n < total {
        linux_err(E2BIG)
    } else {
        0
    }
}

pub(super) fn access(id: u32, cpu: u32, ptr: u64, write: bool) -> u64 {
    const MAX: usize = 256;
    let n = match count(ptr) {
        Ok(n) => n,
        Err(e) => return e,
    };
    if n > MAX {
        return linux_err(E2BIG);
    }
    let Some(mut bytes) = copy_user_bytes(ptr, 8 + 16 * n, 8 + 16 * MAX) else {
        return linux_err(EFAULT);
    };
    let mut completed = 0;
    for entry in bytes[8..].chunks_exact_mut(16) {
        let index = u32::from_ne_bytes(entry[..4].try_into().unwrap());
        let value = write.then(|| u64::from_ne_bytes(entry[8..].try_into().unwrap()));
        let Some(out) = svm::access_guest_msr(id, cpu, index, value) else {
            break;
        };
        if !write {
            entry[8..].copy_from_slice(&out.to_ne_bytes());
        }
        completed += 1;
    }
    if !write
        && completed != 0
        && !copy_to_user_bytes(ptr + 8, &bytes[8..8 + 16 * completed], 16 * MAX)
    {
        return linux_err(EFAULT);
    }
    completed as u64
}
