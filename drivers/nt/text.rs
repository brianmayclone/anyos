// SPDX-License-Identifier: MIT
//! Functions of the C library for memory and text of a driver. The address may come from a
//! program and be wrong: then the driver gets an exception, which it can handle itself.

use super::context::moving_for;
use super::seh::{entry, Trap};

const RANGE: i32 = 34;
const INVALID: i32 = 22;
const PAGE: usize = 4096;

/// The first number below `limit` for which `ends` says so, otherwise `limit`. `ends` reads
/// only the item with this number in the texts `a` and `b`, whose items have `size` bytes.
/// Page by page, so that no other address counts as one of the driver.
unsafe fn find(trap: *mut Trap, a: *const u8, b: *const u8, size: usize, limit: usize, ends: impl Fn(usize) -> bool) -> usize {
    let mut n = 0;
    while n < limit {
        let (a, b) = (a.wrapping_add(n * size), b.wrapping_add(n * size));
        let left = |p: *const u8| (PAGE - p as usize % PAGE).div_ceil(size);
        let items = left(a).min(left(b)).min(limit - n);
        if let Some(at) = moving_for(trap, a, b, items * size, || (n..n + items).find(|i| ends(*i))) {
            return at;
        }
        n += items;
    }
    limit
}
unsafe fn length(trap: *mut Trap, p: *const u8, limit: usize) -> usize {
    find(trap, p, p, 1, limit, |i| *p.wrapping_add(i) == 0)
}
unsafe fn copy(trap: *mut Trap, out: *mut u8, from: *const u8, n: usize) {
    moving_for(trap, out, from, n, || core::ptr::copy(from, out, n));
}
unsafe fn end(trap: *mut Trap, at: *mut u8) {
    moving_for(trap, at, at, 1, || at.write(0));
}

entry!(strlen => strlen_for);
unsafe extern "win64" fn strlen_for(p: *const u8, _: u64, _: u64, trap: *mut Trap) -> usize {
    length(trap, p, usize::MAX)
}
entry!(strnlen => strnlen_for);
unsafe extern "win64" fn strnlen_for(p: *const u8, limit: usize, _: u64, trap: *mut Trap) -> usize {
    length(trap, p, limit)
}
entry!(wcslen => wcslen_for);
unsafe extern "win64" fn wcslen_for(p: *const u16, _: u64, _: u64, trap: *mut Trap) -> usize {
    find(trap, p.cast(), p.cast(), 2, usize::MAX / 2, |i| p.wrapping_add(i).read_unaligned() == 0)
}

unsafe fn copy_text(trap: *mut Trap, out: *mut u8, size: usize, from: *const u8, count: usize) -> i32 {
    if out.is_null() || size == 0 {
        return INVALID;
    }
    let n = length(trap, from, count);
    if n >= size && count != usize::MAX {
        end(trap, out);
        return RANGE;
    }
    let n = n.min(size - 1);
    copy(trap, out, from, n);
    end(trap, out.wrapping_add(n));
    0
}
entry!(strncpy_s => strncpy_for);
unsafe extern "win64" fn strncpy_for(out: *mut u8, size: usize, from: *const u8, trap: *mut Trap) -> i32 {
    copy_text(trap, out, size, from, (*trap).fourth() as usize)
}
entry!(strcpy_s => strcpy_for);
unsafe extern "win64" fn strcpy_for(out: *mut u8, size: usize, from: *const u8, trap: *mut Trap) -> i32 {
    copy_text(trap, out, size, from, length(trap, from, usize::MAX))
}
entry!(strcat_s => strcat_for);
unsafe extern "win64" fn strcat_for(out: *mut u8, size: usize, from: *const u8, trap: *mut Trap) -> i32 {
    let n = length(trap, out, size);
    copy_text(trap, out.wrapping_add(n), size - n, from, length(trap, from, usize::MAX))
}
entry!(memcpy_s => memcpy_for);
unsafe extern "win64" fn memcpy_for(out: *mut u8, size: usize, from: *const u8, trap: *mut Trap) -> i32 {
    let n = (*trap).fourth() as usize;
    if n > size {
        return RANGE;
    }
    copy(trap, out, from, n);
    0
}

entry!(compare_memory => compare_for);
unsafe extern "win64" fn compare_for(a: *const u8, b: *const u8, n: usize, trap: *mut Trap) -> usize {
    find(trap, a, b, 1, n, |i| *a.wrapping_add(i) != *b.wrapping_add(i))
}
unsafe fn compare_text(trap: *mut Trap, a: *const u8, b: *const u8, limit: usize) -> i32 {
    let both = |i: usize| (*a.wrapping_add(i), *b.wrapping_add(i));
    let last = core::cell::Cell::new((0, 0));
    let n = find(trap, a, b, 1, limit, |i| {
        last.set(both(i));
        let (x, y) = last.get();
        x != y || x == 0
    });
    let (x, y) = last.get();
    if n == limit { 0 } else { i32::from(x) - i32::from(y) }
}
entry!(strncmp => strncmp_for);
unsafe extern "win64" fn strncmp_for(a: *const u8, b: *const u8, n: usize, trap: *mut Trap) -> i32 {
    compare_text(trap, a, b, n)
}
entry!(strcmp => strcmp_for);
unsafe extern "win64" fn strcmp_for(a: *const u8, b: *const u8, _: u64, trap: *mut Trap) -> i32 {
    compare_text(trap, a, b, usize::MAX)
}
