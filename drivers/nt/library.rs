// SPDX-License-Identifier: MIT
//! C library and runtime functions of the Windows kernel that only work on
//! the memory they are given. `tests/drivers/nt/library.rs` runs them on the
//! host.
use super::{
    memory,
    storport::{field, set},
};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const NO_MEMORY: u32 = 0xc000_009a;
const TOO_SMALL: u32 = 0xc000_0023;
const RANGE: i32 = 34;

// ---- characters -----------------------------------------------------------------------
unsafe fn length(p: *const u8) -> usize {
    (0..).find(|i| *p.add(*i) == 0).unwrap_or(0)
}
unsafe fn wide_length(p: *const u16) -> usize {
    (0..).find(|i| *p.add(*i) == 0).unwrap_or(0)
}
pub(super) unsafe extern "win64" fn strstr(text: *const u8, part: *const u8) -> *const u8 {
    let (n, k) = (length(text), length(part));
    let (all, part) = (core::slice::from_raw_parts(text, n), core::slice::from_raw_parts(part, k));
    (0..=n.saturating_sub(k))
        .find(|i| all.get(*i..i + k) == Some(part))
        .map_or(core::ptr::null(), |i| text.add(i))
}
pub(super) unsafe extern "win64" fn wcsstr(text: *const u16, part: *const u16) -> *const u16 {
    let (n, k) = (wide_length(text), wide_length(part));
    let (all, part) = (core::slice::from_raw_parts(text, n), core::slice::from_raw_parts(part, k));
    (0..=n.saturating_sub(k))
        .find(|i| all.get(*i..i + k) == Some(part))
        .map_or(core::ptr::null(), |i| text.add(i))
}
pub(super) unsafe extern "win64" fn strrchr(p: *const u8, c: i32) -> *const u8 {
    (0..=length(p)).rev().find(|i| *p.add(*i) == c as u8).map_or(core::ptr::null(), |i| p.add(i))
}
pub(super) unsafe extern "win64" fn wcsrchr(p: *const u16, c: u16) -> *const u16 {
    (0..=wide_length(p)).rev().find(|i| *p.add(*i) == c).map_or(core::ptr::null(), |i| p.add(i))
}
pub(super) unsafe extern "win64" fn wcsnlen(p: *const u16, limit: usize) -> usize {
    (0..limit).find(|i| *p.add(*i) == 0).unwrap_or(limit)
}
/// Splits in place. The third argument keeps the position between calls.
pub(super) unsafe extern "win64" fn strtok_s(
    text: *mut u8,
    marks: *const u8,
    rest: *mut *mut u8,
) -> *mut u8 {
    let marks = core::slice::from_raw_parts(marks, length(marks));
    let mut p = if text.is_null() { rest.read() } else { text };
    if p.is_null() {
        return p;
    }
    while *p != 0 && marks.contains(&*p) {
        p = p.add(1);
    }
    let start = p;
    while *p != 0 && !marks.contains(&*p) {
        p = p.add(1);
    }
    if start == p {
        rest.write(p);
        return core::ptr::null_mut();
    }
    if *p != 0 {
        *p = 0;
        p = p.add(1);
    }
    rest.write(p);
    start
}
pub(super) unsafe extern "win64" fn atoi(mut p: *const u8) -> i32 {
    while (*p).is_ascii_whitespace() || *p == 0x0b {
        p = p.add(1);
    }
    let minus = *p == b'-';
    if minus || *p == b'+' {
        p = p.add(1);
    }
    let mut n = 0i64;
    while (*p).is_ascii_digit() {
        n = (n * 10 + i64::from(*p - b'0')).min(1 << 40);
        p = p.add(1);
    }
    (if minus { -n } else { n }).clamp(i32::MIN.into(), i32::MAX.into()) as i32
}
pub(super) unsafe extern "win64" fn strnicmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    for i in 0..n {
        let (x, y) = ((*a.add(i)).to_ascii_lowercase(), (*b.add(i)).to_ascii_lowercase());
        if x != y || x == 0 {
            return i32::from(x) - i32::from(y);
        }
    }
    0
}
pub(super) unsafe extern "win64" fn stricmp(a: *const u8, b: *const u8) -> i32 {
    strnicmp(a, b, usize::MAX)
}
extern "win64" fn isxdigit(c: i32) -> i32 {
    u8::try_from(c).is_ok_and(|c| c.is_ascii_hexdigit()).into()
}
extern "win64" fn isspace(c: i32) -> i32 {
    matches!(c, 9..=13 | 32).into()
}
extern "win64" fn toupper(c: i32) -> i32 {
    u8::try_from(c).map_or(c, |c| c.to_ascii_uppercase().into())
}
pub(super) unsafe extern "win64" fn strncat(out: *mut u8, from: *const u8, n: usize) -> *mut u8 {
    let start = length(out);
    let k = (0..n).find(|i| *from.add(*i) == 0).unwrap_or(n);
    out.add(start).copy_from_nonoverlapping(from, k);
    *out.add(start + k) = 0;
    out
}
pub(super) unsafe extern "win64" fn wcsncpy_s(
    out: *mut u16,
    size: usize,
    from: *const u16,
    count: usize,
) -> i32 {
    if out.is_null() || size == 0 {
        return 22;
    }
    let n = wcsnlen(from, count);
    if n >= size && count != usize::MAX {
        *out = 0;
        return RANGE;
    }
    let n = n.min(size - 1);
    core::ptr::copy(from, out, n);
    *out.add(n) = 0;
    0
}
unsafe extern "win64" fn wcscpy_s(out: *mut u16, size: usize, from: *const u16) -> i32 {
    wcsncpy_s(out, size, from, wide_length(from))
}
/// Text of a driver is ASCII.
unsafe extern "win64" fn mbstowcs(out: *mut u16, from: *const u8, n: usize) -> usize {
    let mut i = 0;
    while (out.is_null() || i < n) && *from.add(i) != 0 {
        if !out.is_null() {
            *out.add(i) = u16::from(*from.add(i));
        }
        i += 1;
    }
    if !out.is_null() && i < n {
        *out.add(i) = 0;
    }
    i
}
unsafe extern "win64" fn wcstombs(out: *mut u8, from: *const u16, n: usize) -> usize {
    let k = wide_length(from);
    if out.is_null() {
        return k;
    }
    for i in 0..n.min(k + 1) {
        *out.add(i) = narrow(*from.add(i));
    }
    k.min(n)
}
fn narrow(c: u16) -> u8 {
    if c < 128 { c as u8 } else { b'?' }
}
unsafe extern "win64" fn wcslwr(p: *mut u16) -> *mut u16 {
    (0..wide_length(p)).for_each(|i| *p.add(i) = lower(*p.add(i)));
    p
}
unsafe extern "win64" fn wcsupr(p: *mut u16) -> *mut u16 {
    (0..wide_length(p)).for_each(|i| *p.add(i) = upper(*p.add(i)));
    p
}
fn lower(c: u16) -> u16 {
    if c < 128 { (c as u8).to_ascii_lowercase().into() } else { c }
}
fn upper(c: u16) -> u16 {
    if c < 128 { (c as u8).to_ascii_uppercase().into() } else { c }
}
unsafe extern "win64" fn memmove_s(out: *mut u8, size: usize, from: *const u8, n: usize) -> i32 {
    if n > size {
        return RANGE;
    }
    super::context::moving(out, from, n, || core::ptr::copy(from, out, n));
    0
}
/// Drive, folder, name and extension. Any of the outputs may be absent.
#[allow(clippy::too_many_arguments)]
pub(super) unsafe extern "win64" fn wsplitpath_s(
    path: *const u16,
    drive: *mut u16, drive_size: usize,
    folder: *mut u16, folder_size: usize,
    name: *mut u16, name_size: usize,
    extension: *mut u16, extension_size: usize,
) -> i32 {
    let all = core::slice::from_raw_parts(path, wide_length(path));
    let is = |c: &u16, text: &[u8]| *c < 128 && text.contains(&(*c as u8));
    let colon = if all.len() > 1 && is(&all[1], b":") { 2 } else { 0 };
    let slash = all.iter().rposition(|c| is(c, b"\\/")).map_or(colon, |i| i + 1).max(colon);
    let dot = all[slash..].iter().rposition(|c| is(c, b".")).map_or(all.len(), |i| slash + i);
    let parts = [
        (drive, drive_size, &all[..colon]),
        (folder, folder_size, &all[colon..slash]),
        (name, name_size, &all[slash..dot]),
        (extension, extension_size, &all[dot..]),
    ];
    for (out, size, part) in parts {
        if out.is_null() {
            continue;
        }
        if part.len() >= size {
            return RANGE;
        }
        out.copy_from_nonoverlapping(part.as_ptr(), part.len());
        *out.add(part.len()) = 0;
    }
    0
}

// ---- random numbers without secrets -------------------------------------------------------
static SEED: AtomicU32 = AtomicU32::new(1);
extern "win64" fn srand(seed: u32) {
    SEED.store(seed, Ordering::Relaxed);
}
extern "win64" fn rand() -> i32 {
    let next = SEED.load(Ordering::Relaxed).wrapping_mul(214_013).wrapping_add(2_531_011);
    SEED.store(next, Ordering::Relaxed);
    (next >> 16 & 0x7fff) as i32
}
unsafe extern "win64" fn random_ex(seed: *mut u32) -> u32 {
    let next = (u64::from(*seed) * 0x7fff_ffed + 0x7fff_ffc3) % 0x7fff_ffff;
    *seed = next as u32;
    next as u32
}

// ---- counted strings ---------------------------------------------------------------------------
/// The characters of a UNICODE_STRING
unsafe fn units<'a>(p: *const u8) -> &'a [u16] {
    let n = usize::from(field::<u16>(p, 0)) / 2;
    if n == 0 { &[] } else { core::slice::from_raw_parts(field(p, 8), n) }
}
unsafe fn bytes<'a>(p: *const u8) -> &'a [u8] {
    let n = usize::from(field::<u16>(p, 0));
    if n == 0 { &[] } else { core::slice::from_raw_parts(field(p, 8), n) }
}
pub(super) unsafe extern "win64" fn compare_unicode(a: *const u8, b: *const u8, fold: u8) -> i32 {
    let same = |c: u16| if fold != 0 { upper(c) } else { c };
    let (a, b) = (units(a), units(b));
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (same(*x), same(*y));
        if x != y {
            return i32::from(x) - i32::from(y);
        }
    }
    a.len() as i32 - b.len() as i32
}
unsafe extern "win64" fn equal_unicode(a: *const u8, b: *const u8, fold: u8) -> u8 {
    (compare_unicode(a, b, fold) == 0).into()
}
unsafe extern "win64" fn equal_ansi(a: *const u8, b: *const u8, fold: u8) -> u8 {
    let (a, b) = (bytes(a), bytes(b));
    (if fold != 0 { a.eq_ignore_ascii_case(b) } else { a == b }).into()
}
pub(super) unsafe extern "win64" fn append_text(out: *mut u8, text: *const u16) -> u32 {
    if text.is_null() {
        return OK;
    }
    let used = usize::from(field::<u16>(out, 0));
    let n = wide_length(text) * 2;
    let room = usize::from(field::<u16>(out, 2));
    if used + n > room {
        return TOO_SMALL;
    }
    let target = field::<*mut u8>(out, 8).add(used);
    target.copy_from_nonoverlapping(text.cast(), n);
    if used + n + 2 <= room {
        set(target, n, 0u16);
    }
    set(out, 0, (used + n) as u16);
    OK
}
pub(super) unsafe extern "win64" fn unicode_to_ansi(out: *mut u8, from: *const u8, allocate: u8) -> u32 {
    let from = units(from);
    let n = from.len();
    if allocate != 0 {
        let p = memory::allocate(n + 1);
        if p.is_null() {
            return NO_MEMORY;
        }
        set(out, 2, n as u16 + 1);
        set(out, 8, p as u64);
    }
    let room = usize::from(field::<u16>(out, 2));
    let target = field::<*mut u8>(out, 8);
    let k = n.min(room.saturating_sub(1));
    for (i, c) in from.iter().enumerate().take(k) {
        *target.add(i) = narrow(*c);
    }
    if room > 0 {
        *target.add(k) = 0;
    }
    set(out, 0, k as u16);
    if k < n { 0x8000_0005 } else { OK } // STATUS_BUFFER_OVERFLOW
}
unsafe extern "win64" fn free_ansi(p: *mut u8) {
    memory::free(field(p, 8));
    p.write_bytes(0, 16);
}
/// Leading blanks and a sign, and the base from a prefix if none is given
pub(super) unsafe extern "win64" fn unicode_to_integer(p: *const u8, base: u32, out: *mut u32) -> u32 {
    let mut text = units(p);
    while let [c, rest @ ..] = text {
        if *c > 32 {
            break;
        }
        text = rest;
    }
    let minus = text.first() == Some(&u16::from(b'-'));
    if minus || text.first() == Some(&u16::from(b'+')) {
        text = &text[1..];
    }
    let mut base = base;
    if base == 0 {
        base = 10;
        if text.first() == Some(&u16::from(b'0')) {
            let found = match text.get(1).map(|c| narrow(*c)) {
                Some(b'x') => 16,
                Some(b'o') => 8,
                Some(b'b') => 2,
                _ => 0,
            };
            if found != 0 {
                (base, text) = (found, &text[2..]);
            }
        }
    }
    if !matches!(base, 2 | 8 | 10 | 16) {
        return INVALID;
    }
    let digits = text.iter().map_while(|c| (narrow(*c) as char).to_digit(base));
    let n = digits.fold(0u32, |n, d| n.wrapping_mul(base).wrapping_add(d));
    out.write(if minus { n.wrapping_neg() } else { n });
    OK
}
pub(super) unsafe extern "win64" fn integer_to_unicode(mut v: u32, base: u32, out: *mut u8) -> u32 {
    let base = if base == 0 { 10 } else { base };
    if !matches!(base, 2 | 8 | 10 | 16) {
        return INVALID;
    }
    let mut digits = Vec::new();
    loop {
        digits.push(core::char::from_digit(v % base, base).unwrap_or('0').to_ascii_uppercase() as u16);
        v /= base;
        if v == 0 {
            break;
        }
    }
    let (n, room) = (digits.len() * 2, usize::from(field::<u16>(out, 2)));
    if n > room {
        return 0x8000_0005;
    }
    let target = field::<*mut u8>(out, 8);
    digits.iter().rev().enumerate().for_each(|(i, c)| set(target, i * 2, *c));
    if n + 2 <= room {
        set(target, n, 0u16);
    }
    set(out, 0, n as u16);
    OK
}

// ---- numbers, time, versions ----------------------------------------------------------------------
extern "win64" fn lowest_bit(v: u64) -> i8 {
    if v == 0 { -1 } else { v.trailing_zeros() as i8 }
}
/// 100 ns since 1601 to year, month, day, hour, minute, second, millisecond
/// and day of the week
pub(super) unsafe extern "win64" fn time_fields(time: *const i64, out: *mut u8) {
    let ms = time.read_unaligned().max(0) / 10_000;
    let (days, rest) = (ms / 86_400_000, ms % 86_400_000);
    // Days since 1 March 0000 in the Gregorian calendar
    let z = days + 584_694;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    // 1 January 1601 was a Monday.
    let fields = [
        year, month, day, rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60, rest % 1000,
        (days + 1) % 7,
    ];
    fields.iter().enumerate().for_each(|(i, v)| set(out, i * 2, *v as i16));
}
/// Three bits per field: which comparison applies to it
pub(super) extern "win64" fn condition_mask(mask: u64, fields: u32, condition: u8) -> u64 {
    (0..8)
        .filter(|i| fields & 1 << i != 0)
        .fold(mask, |mask, i| mask | u64::from(condition & 7) << (i * 3))
}
/// Compare with RTL_OSVERSIONINFOEXW: size, major, minor, build, platform
pub(super) unsafe extern "win64" fn verify_version(info: *const u8, fields: u32, mask: u64) -> u32 {
    let condition = |bit: u32| (mask >> (bit * 3) & 7) as u32;
    let holds = |own: u32, wanted: u32, how: u32| match how {
        1 => own == wanted,
        2 => own > wanted,
        3 => own >= wanted,
        4 => own < wanted,
        5 => own <= wanted,
        _ => false,
    };
    // Build, platform and product type on their own
    for (bit, at, own) in [(2, 0x0c, memory::BUILD), (3, 0x10, 2)] {
        if fields & 1 << bit != 0 && !holds(own, field(info, at), condition(bit)) {
            return 0xc000_0059;
        }
    }
    if fields & 0x80 != 0 && !holds(1, field::<u8>(info, 0x11a).into(), condition(7)) {
        return 0xc000_0059;
    }
    // Major, minor and service pack as one number
    let parts = [(1, 0x04, 10u32), (0, 0x08, 0)];
    let used: Vec<_> = parts.iter().filter(|(bit, _, _)| fields & 1 << bit != 0).collect();
    for (i, (bit, at, own)) in used.iter().enumerate() {
        let wanted = field::<u32>(info, *at);
        if *own != wanted || i + 1 == used.len() {
            let how = condition(*bit);
            return if holds(*own, wanted, how) { OK } else { 0xc000_0059 };
        }
    }
    OK
}

// ---- lists ---------------------------------------------------------------------------------------------
/// SLIST_HEADER: depth in 16 bits and a counter, then the first entry
pub(super) unsafe extern "win64" fn list_init(head: *mut u64) {
    head.write(0);
    head.add(1).write(0);
}
pub(super) unsafe extern "win64" fn list_push(head: *mut u64, entry: *mut u64) -> u64 {
    let first = head.add(1).read() & !15;
    entry.write(first);
    head.write((head.read() & 0xffff).wrapping_add(1) & 0xffff | (head.read() >> 16).wrapping_add(1) << 16);
    head.add(1).write(entry as u64);
    first
}
pub(super) unsafe extern "win64" fn list_pop(head: *mut u64) -> u64 {
    let first = head.add(1).read() & !15;
    if first != 0 {
        head.add(1).write((first as *const u64).read());
        head.write((head.read() & 0xffff).wrapping_sub(1) & 0xffff | (head.read() >> 16).wrapping_add(1) << 16);
    }
    first
}
/// Take all entries at once. Returns the first one, linked to the others.
pub(super) unsafe extern "win64" fn list_flush(head: *mut u64) -> u64 {
    let first = head.add(1).read() & !15;
    list_init(head);
    first
}
pub(super) unsafe extern "win64" fn list_depth(head: *const u64) -> u16 {
    head.read() as u16
}
/// Doubly linked: a new first entry
unsafe extern "win64" fn insert_head(head: *mut [u64; 2], entry: *mut [u64; 2], _lock: u64) -> u64 {
    let first = (*head)[0] as *mut [u64; 2];
    *entry = [first as u64, head as u64];
    (*first)[1] = entry as u64;
    (*head)[0] = entry as u64;
    if first == head { 0 } else { first as u64 }
}

// ---- LZNT1 ----------------------------------------------------------------------------------------------
/// Chunks of up to 4096 bytes, each with a header of size and kind
pub(super) fn unpack(mut from: &[u8], room: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    while let [low, high, rest @ ..] = from {
        let header = u16::from_le_bytes([*low, *high]);
        if header == 0 {
            break;
        }
        let n = usize::from(header & 0xfff) + 1;
        let mut chunk = rest.get(..n)?;
        from = &rest[n..];
        if header & 0x8000 == 0 {
            out.extend_from_slice(chunk);
        } else {
            let start = out.len();
            while let [flags, rest @ ..] = chunk {
                chunk = rest;
                for bit in 0..8 {
                    if chunk.is_empty() {
                        break;
                    }
                    if flags & 1 << bit == 0 {
                        out.push(chunk[0]);
                        chunk = &chunk[1..];
                        continue;
                    }
                    let [a, b, rest @ ..] = chunk else { return None };
                    chunk = rest;
                    let pair = usize::from(u16::from_le_bytes([*a, *b]));
                    // The split between distance and length moves with the
                    // position in the chunk.
                    let position = out.len() - start;
                    let mut shift = 12;
                    while shift > 4 && position > 1 << (16 - shift) {
                        shift -= 1;
                    }
                    let distance = (pair >> shift) + 1;
                    let count = (pair & ((1 << shift) - 1)) + 3;
                    if distance > position {
                        return None;
                    }
                    for _ in 0..count {
                        out.push(out[out.len() - distance]);
                    }
                }
                if out.len() - start > 4096 {
                    return None;
                }
            }
        }
        if out.len() > room {
            return None;
        }
    }
    Some(out)
}
unsafe extern "win64" fn decompress(
    kind: u16,
    out: *mut u8,
    size: u32,
    from: *const u8,
    n: u32,
    used: *mut u32,
) -> u32 {
    if kind & 0xff != 2 {
        return 0xc000_025f; // STATUS_UNSUPPORTED_COMPRESSION
    }
    match unpack(core::slice::from_raw_parts(from, n as usize), size as usize) {
        Some(data) => {
            out.copy_from_nonoverlapping(data.as_ptr(), data.len());
            used.write(data.len() as u32);
            OK
        }
        None => 0xc000_0242, // STATUS_BAD_COMPRESSION_BUFFER
    }
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "strstr" => strstr as *const () as usize,
        "wcsstr" => wcsstr as *const () as usize,
        "strrchr" => strrchr as *const () as usize,
        "wcsrchr" => wcsrchr as *const () as usize,
        "wcsnlen" => wcsnlen as *const () as usize,
        "strtok_s" => strtok_s as *const () as usize,
        "atoi" | "atol" => atoi as *const () as usize,
        "_stricmp" => stricmp as *const () as usize,
        "_strnicmp" => strnicmp as *const () as usize,
        "isxdigit" => isxdigit as *const () as usize,
        "isspace" => isspace as *const () as usize,
        "toupper" => toupper as *const () as usize,
        "strncat" => strncat as *const () as usize,
        "wcsncpy_s" => wcsncpy_s as *const () as usize,
        "wcscpy_s" => wcscpy_s as *const () as usize,
        "wcstombs" => wcstombs as *const () as usize,
        "mbstowcs" => mbstowcs as *const () as usize,
        "_wcslwr" => wcslwr as *const () as usize,
        "_wcsupr" => wcsupr as *const () as usize,
        "memmove_s" => memmove_s as *const () as usize,
        "_wsplitpath_s" => wsplitpath_s as *const () as usize,
        "srand" => srand as *const () as usize,
        "rand" => rand as *const () as usize,
        "RtlRandomEx" => random_ex as *const () as usize,
        "RtlCompareUnicodeString" => compare_unicode as *const () as usize,
        "RtlEqualUnicodeString" => equal_unicode as *const () as usize,
        "RtlEqualString" => equal_ansi as *const () as usize,
        "RtlAppendUnicodeToString" => append_text as *const () as usize,
        "RtlUnicodeStringToAnsiString" => unicode_to_ansi as *const () as usize,
        "RtlFreeAnsiString" => free_ansi as *const () as usize,
        "RtlUnicodeStringToInteger" => unicode_to_integer as *const () as usize,
        "RtlIntegerToUnicodeString" => integer_to_unicode as *const () as usize,
        "RtlFindLeastSignificantBit" => lowest_bit as *const () as usize,
        "RtlTimeToTimeFields" => time_fields as *const () as usize,
        "VerSetConditionMask" => condition_mask as *const () as usize,
        "RtlVerifyVersionInfo" => verify_version as *const () as usize,
        "InitializeSListHead" => list_init as *const () as usize,
        "ExpInterlockedPushEntrySList" => list_push as *const () as usize,
        "ExpInterlockedPopEntrySList" => list_pop as *const () as usize,
        "ExQueryDepthSList" => list_depth as *const () as usize,
        "ExInterlockedInsertHeadList" => insert_head as *const () as usize,
        "RtlDecompressBuffer" => decompress as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
