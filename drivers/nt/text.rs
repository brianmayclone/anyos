// SPDX-License-Identifier: MIT
//! Functions of the C library for memory and text of a driver

use super::context;

const RANGE: i32 = 34;
pub(super) unsafe extern "win64" fn strlen(p: *const u8) -> usize {
    strnlen(p, usize::MAX)
}
pub(super) unsafe extern "win64" fn strnlen(p: *const u8, limit: usize) -> usize {
    let mut n = 0;
    while n < limit && *p.add(n) != 0 {
        n += 1;
    }
    n
}
pub(super) unsafe extern "win64" fn wcslen(p: *const u16) -> usize {
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    n
}
pub(super) unsafe extern "win64" fn strncpy_s(out: *mut u8, size: usize, from: *const u8, count: usize) -> i32 {
    if out.is_null() || size == 0 {
        return 22;
    }
    let n = strnlen(from, count);
    if n >= size && count != usize::MAX {
        *out = 0;
        return RANGE;
    }
    let n = n.min(size - 1);
    core::ptr::copy(from, out, n);
    *out.add(n) = 0;
    0
}
pub(super) unsafe extern "win64" fn strcpy_s(out: *mut u8, size: usize, from: *const u8) -> i32 {
    strncpy_s(out, size, from, strlen(from))
}
pub(super) unsafe extern "win64" fn strcat_s(out: *mut u8, size: usize, from: *const u8) -> i32 {
    let n = strnlen(out, size);
    strcpy_s(out.add(n), size - n, from)
}
pub(super) unsafe extern "win64" fn memcpy_s(out: *mut u8, size: usize, from: *const u8, n: usize) -> i32 {
    if n > size {
        return RANGE;
    }
    context::moving(out, from, n, || core::ptr::copy(from, out, n));
    0
}
super::seh::entry!(compare_memory => compare_for);
unsafe extern "win64" fn compare_for(a: *const u8, b: *const u8, n: usize, trap: *mut super::seh::Trap) -> usize {
    context::moving_for(trap, a, b, n, || (0..n).take_while(|i| *a.add(*i) == *b.add(*i)).count())
}
pub(super) unsafe extern "win64" fn strncmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    for i in 0..n {
        let (x, y) = (*a.add(i), *b.add(i));
        if x != y || x == 0 {
            return i32::from(x) - i32::from(y);
        }
    }
    0
}
pub(super) unsafe extern "win64" fn strcmp(a: *const u8, b: *const u8) -> i32 {
    strncmp(a, b, usize::MAX)
}
