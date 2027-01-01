// SPDX-License-Identifier: MIT
//! Runtime routines of the Windows kernel that only work on memory: bit maps,
//! text, security identifiers and descriptors, sorted tables. They know
//! nothing of the system, so the same code runs in host tests.
use core::ptr;

const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const SMALL: u32 = 0xc000_0023;
const REVISION: u32 = 0xc000_0059;
const NO_ROOM: u32 = 0xc000_0099; // STATUS_ALLOTTED_SPACE_EXCEEDED
const BAD_SID: u32 = 0xc000_0078;
const NONE: u32 = u32::MAX;

unsafe fn get<T: Copy>(p: *const u8, at: usize) -> T {
    p.add(at).cast::<T>().read_unaligned()
}
unsafe fn put<T>(p: *mut u8, at: usize, value: T) {
    p.add(at).cast::<T>().write_unaligned(value)
}

// ---- RTL_BITMAP: number of bits, then the address of 32-bit words -------------------------------
unsafe fn word(map: *const u8, bit: u32) -> *mut u32 {
    get::<*mut u32>(map, 8).add(bit as usize / 32)
}
unsafe fn bits(map: *const u8) -> u32 {
    get(map, 0)
}
unsafe extern "win64" fn test_bit(map: *const u8, bit: u32) -> u8 {
    (bit < bits(map) && word(map, bit).read() >> (bit % 32) & 1 != 0).into()
}
unsafe fn change(map: *const u8, first: u32, count: u32, on: bool) {
    let end = first.saturating_add(count).min(bits(map));
    for bit in first..end {
        let (p, mask) = (word(map, bit), 1 << (bit % 32));
        p.write(if on { p.read() | mask } else { p.read() & !mask });
    }
}
unsafe extern "win64" fn set_bit(map: *const u8, bit: u32) {
    change(map, bit, 1, true);
}
unsafe extern "win64" fn clear_bit(map: *const u8, bit: u32) {
    change(map, bit, 1, false);
}
unsafe extern "win64" fn set_bits(map: *const u8, first: u32, count: u32) {
    change(map, first, count, true);
}
unsafe extern "win64" fn clear_bits(map: *const u8, first: u32, count: u32) {
    change(map, first, count, false);
}
unsafe extern "win64" fn clear_all(map: *const u8) {
    ptr::write_bytes(word(map, 0), 0, bits(map).div_ceil(32) as usize);
}
unsafe extern "win64" fn are_clear(map: *const u8, first: u32, count: u32) -> u8 {
    let end = first.checked_add(count).filter(|e| *e <= bits(map) && count != 0);
    end.is_some_and(|end| (first..end).all(|b| test_bit(map, b) == 0)).into()
}
unsafe extern "win64" fn are_set(map: *const u8, first: u32, count: u32) -> u8 {
    let end = first.checked_add(count).filter(|e| *e <= bits(map) && count != 0);
    end.is_some_and(|end| (first..end).all(|b| test_bit(map, b) != 0)).into()
}
unsafe extern "win64" fn count_set(map: *const u8) -> u32 {
    (0..bits(map)).map(|b| u32::from(test_bit(map, b))).sum()
}
unsafe extern "win64" fn count_clear(map: *const u8) -> u32 {
    bits(map) - count_set(map)
}
/// First run of matching bits in `from..to`, or `NONE`
unsafe fn bit_run(map: *const u8, from: u32, to: u32, count: u32, want: u8) -> u32 {
    let mut start = from;
    for bit in from..to {
        if test_bit(map, bit) != want {
            start = bit + 1;
        } else if bit + 1 - start >= count {
            return start;
        }
    }
    NONE
}
unsafe fn find_bits(map: *const u8, count: u32, hint: u32, want: u8) -> u32 {
    let size = bits(map);
    let hint = if hint < size { hint } else { 0 };
    if count == 0 || count > size {
        // As documented for an empty request: the hint, rounded to a byte
        return if count == 0 { hint & !7 } else { NONE };
    }
    // A run can start before the hint and end after it. Never join
    // the last bits of the bitmap to the first ones.
    match bit_run(map, hint, size, count, want) {
        NONE if hint != 0 => bit_run(map, 0, hint.saturating_add(count - 1).min(size), count, want),
        found => found,
    }
}
unsafe extern "win64" fn find_clear(map: *const u8, count: u32, hint: u32) -> u32 {
    find_bits(map, count, hint, 0)
}
unsafe extern "win64" fn find_set(map: *const u8, count: u32, hint: u32) -> u32 {
    find_bits(map, count, hint, 1)
}
unsafe extern "win64" fn find_and_set(map: *const u8, count: u32, hint: u32) -> u32 {
    let found = find_clear(map, count, hint);
    if found != NONE {
        change(map, found, count, true);
    }
    found
}
unsafe extern "win64" fn next_clear_run(map: *const u8, from: u32, start: *mut u32) -> u32 {
    let size = bits(map);
    let first = (from..size).find(|b| test_bit(map, *b) == 0).unwrap_or(size);
    let end = (first..size).find(|b| test_bit(map, *b) != 0).unwrap_or(size);
    start.write(if first < size { first } else { from });
    end - first
}

// ---- text -------------------------------------------------------------------------------------
/// The system code page is Latin-1 here. Other characters become '?'.
fn narrow(unit: u16) -> u8 {
    u8::try_from(unit).unwrap_or(b'?')
}
extern "win64" fn upper(unit: u16) -> u16 {
    match unit {
        0x61..=0x7a | 0xe0..=0xf6 | 0xf8..=0xfe => unit - 0x20,
        0xff => 0x178,
        _ => unit,
    }
}
extern "win64" fn lower(unit: u16) -> u16 {
    match unit {
        0x41..=0x5a | 0xc0..=0xd6 | 0xd8..=0xde => unit + 0x20,
        0x178 => 0xff,
        _ => unit,
    }
}
extern "win64" fn lower_ascii(c: i32) -> i32 {
    if (0x41..=0x5a).contains(&c) { c + 0x20 } else { c }
}
/// Whether the second text begins with the first
unsafe extern "win64" fn begins(start: *const u8, text: *const u8, any_case: u8) -> u8 {
    let n = get::<u16>(start, 0) / 2;
    let (a, b): (*const u16, *const u16) = (get(start, 8), get(text, 8));
    let same = |i: usize| {
        let (x, y) = (a.add(i).read_unaligned(), b.add(i).read_unaligned());
        x == y || any_case != 0 && upper(x) == upper(y)
    };
    (n <= get::<u16>(text, 0) / 2 && (0..usize::from(n)).all(same)).into()
}
/// Bytes of the text in one byte each, with the zero at its end
unsafe extern "win64" fn bytes_with_end(text: *const u8) -> u32 {
    u32::from(get::<u16>(text, 0) / 2) + 1
}
unsafe extern "win64" fn number_text(value: u64, base: u32, out: *mut u8) -> u32 {
    let base = if base == 0 { 10 } else { base };
    if ![2, 8, 10, 16].contains(&base) {
        return INVALID;
    }
    let (mut digits, mut n, mut left) = ([0u16; 64], 64, value);
    loop {
        n -= 1;
        digits[n] = b"0123456789ABCDEF"[(left % u64::from(base)) as usize].into();
        left /= u64::from(base);
        if left == 0 {
            break;
        }
    }
    let (used, room) = (64 - n, usize::from(get::<u16>(out, 2)) / 2);
    if used > room {
        return 0x8000_0005; // STATUS_BUFFER_OVERFLOW
    }
    let to: *mut u16 = get(out, 8);
    for (i, d) in digits[n..].iter().enumerate() {
        to.add(i).write_unaligned(*d);
    }
    if used < room {
        to.add(used).write_unaligned(0);
    }
    put(out, 0, used as u16 * 2);
    OK
}
/// Set the first characters of a text, but not its end.
unsafe extern "win64" fn fill_wide(text: *mut u16, room: usize, unit: u16, count: usize) -> i32 {
    if text.is_null() || room == 0 || !(0..room).any(|i| text.add(i).read_unaligned() == 0) {
        return 22; // EINVAL
    }
    let mut i = 0;
    while i < count && text.add(i).read_unaligned() != 0 {
        text.add(i).write_unaligned(unit);
        i += 1;
    }
    0
}
/// Of a path: where its first name starts and ends, and where the rest starts
pub fn first_name(path: &[u16]) -> (usize, usize, usize) {
    const SLASH: u16 = b'\\' as u16;
    let from = usize::from(path.first() == Some(&SLASH));
    let end = path[from..].iter().position(|c| *c == SLASH).map_or(path.len(), |n| from + n);
    (from, end, (end + 1).min(path.len()))
}
/// Whether a format for reading asks for anything but numbers
pub fn scans_text(format: &[u8]) -> bool {
    let mut left = format.split(|c| *c == 0).next().unwrap_or(&[]).iter();
    while left.any(|c| *c == b'%') {
        match left.find(|c| !b"*0123456789hlI".contains(c)) {
            Some(b'd' | b'i' | b'u' | b'x' | b'X' | b'%') => {}
            _ => return true,
        }
    }
    false
}
unsafe extern "win64" fn to_unicode(out: *mut u16, room: u32, used: *mut u32, text: *const u8, bytes: u32) -> u32 {
    let n = (room / 2).min(bytes);
    for i in 0..n as usize {
        out.add(i).write_unaligned(text.add(i).read().into());
    }
    if !used.is_null() {
        used.write(n * 2);
    }
    if n < bytes { 0x8000_0005 } else { OK } // STATUS_BUFFER_OVERFLOW
}
unsafe extern "win64" fn to_bytes(out: *mut u8, room: u32, used: *mut u32, text: *const u16, bytes: u32) -> u32 {
    let n = room.min(bytes / 2);
    for i in 0..n as usize {
        out.add(i).write(narrow(text.add(i).read_unaligned()));
    }
    if !used.is_null() {
        used.write(n);
    }
    if n < bytes / 2 { 0x8000_0005 } else { OK }
}
unsafe extern "win64" fn bytes_needed(used: *mut u32, _text: *const u16, bytes: u32) -> u32 {
    used.write(bytes / 2);
    OK
}
unsafe extern "win64" fn next_character(text: *mut *const u8) -> u16 {
    let at = text.read();
    text.write(at.add(1));
    at.read().into()
}
unsafe extern "win64" fn to_number(mut text: *const u8, base: u32, out: *mut u32) -> u32 {
    while text.read() != 0 && text.read() <= b' ' {
        text = text.add(1);
    }
    let negative = text.read() == b'-';
    if matches!(text.read(), b'-' | b'+') {
        text = text.add(1);
    }
    let mut base = base;
    if base == 0 {
        base = 10;
        if text.read() == b'0' {
            let found = match text.add(1).read() {
                b'x' => 16,
                b'o' => 8,
                b'b' => 2,
                _ => 10,
            };
            if found != 10 {
                (base, text) = (found, text.add(2));
            }
        }
    }
    if !matches!(base, 2 | 8 | 10 | 16) {
        return INVALID;
    }
    let mut value = 0u32;
    while let Some(digit) = (text.read() as char).to_digit(base) {
        value = value.wrapping_mul(base).wrapping_add(digit);
        text = text.add(1);
    }
    out.write(if negative { value.wrapping_neg() } else { value });
    OK
}
unsafe extern "win64" fn compare(a: *const u8, b: *const u8, any_case: u8) -> i32 {
    let (n, m) = (usize::from(get::<u16>(a, 0)), usize::from(get::<u16>(b, 0)));
    let (x, y): (*const u8, *const u8) = (get(a, 8), get(b, 8));
    let letter = |c: u8| if any_case != 0 { upper(c.into()) } else { c.into() };
    for i in 0..n.min(m) {
        let (c, d) = (letter(x.add(i).read()), letter(y.add(i).read()));
        if c != d {
            return i32::from(c) - i32::from(d);
        }
    }
    n as i32 - m as i32
}
unsafe extern "win64" fn append_wide(out: *mut u16, room: usize, text: *const u16, count: usize) -> i32 {
    const ERANGE: i32 = 34;
    if out.is_null() || room == 0 || (text.is_null() && count != 0) {
        return 22; // EINVAL
    }
    let Some(mut n) = (0..room).find(|i| out.add(*i).read() == 0) else {
        out.write(0);
        return 22;
    };
    for i in 0..count {
        let unit = text.add(i).read();
        if unit == 0 {
            break;
        }
        if n + 1 >= room {
            if count == usize::MAX {
                break; // _TRUNCATE
            }
            out.write(0);
            return ERANGE;
        }
        out.add(n).write(unit);
        n += 1;
    }
    out.add(n).write(0);
    OK as i32
}
unsafe extern "win64" fn clear(out: *mut u8, bytes: usize) {
    super::context::moving(out, out, bytes, || out.write_bytes(0, bytes));
}

// ---- security identifiers, lists, descriptors -----------------------------------------------------
unsafe extern "win64" fn sid_valid(sid: *const u8) -> u8 {
    (!sid.is_null() && sid.read() & 15 == 1 && sid.add(1).read() <= 15).into()
}
unsafe extern "win64" fn sid_length(sid: *const u8) -> u32 {
    8 + 4 * u32::from(sid.add(1).read())
}
unsafe extern "win64" fn sid_equal(a: *const u8, b: *const u8) -> u8 {
    let n = sid_length(a);
    (n == sid_length(b) && (0..n as usize).all(|i| a.add(i).read() == b.add(i).read())).into()
}
unsafe extern "win64" fn sid_start(sid: *mut u8, authority: *const u8, count: u8) -> u32 {
    if count > 15 {
        return INVALID;
    }
    sid.write(1);
    sid.add(1).write(count);
    sid.add(2).copy_from_nonoverlapping(authority, 6);
    OK
}
unsafe extern "win64" fn sid_part(sid: *mut u8, i: u32) -> *mut u8 {
    sid.add(8 + 4 * i as usize)
}
unsafe extern "win64" fn acl_start(acl: *mut u8, bytes: u32, revision: u32) -> u32 {
    if bytes < 8 {
        return SMALL;
    }
    if !(2..=4).contains(&revision) || bytes > 0xffff {
        return INVALID;
    }
    acl.write_bytes(0, 8);
    acl.write(revision as u8);
    put(acl, 2, (bytes & !3) as u16);
    OK
}
/// Bytes in use, or `None` for a damaged list
unsafe fn acl_used(acl: *const u8) -> Option<usize> {
    let (room, count): (u16, u16) = (get(acl, 2), get(acl, 4));
    let mut at = 8usize;
    for _ in 0..count {
        if at + 4 > room.into() {
            return None;
        }
        let bytes = usize::from(get::<u16>(acl, at + 2));
        if bytes < 4 {
            return None;
        }
        at += bytes;
    }
    (at <= room.into()).then_some(at)
}
unsafe extern "win64" fn allow(acl: *mut u8, revision: u32, mask: u32, sid: *const u8) -> u32 {
    if sid_valid(sid) == 0 {
        return BAD_SID;
    }
    if revision > 4 || acl.read() > 4 {
        return REVISION;
    }
    let bytes = 8 + sid_length(sid) as usize;
    let Some(at) = acl_used(acl) else { return 0xc000_0077 }; // STATUS_INVALID_ACL
    if at + bytes > usize::from(get::<u16>(acl, 2)) {
        return NO_ROOM;
    }
    put(acl, at, 0u16); // access allowed, not inherited
    put(acl, at + 2, bytes as u16);
    put(acl, at + 4, mask);
    acl.add(at + 8).copy_from_nonoverlapping(sid, bytes - 8);
    put(acl, 4, get::<u16>(acl, 4) + 1);
    acl.write(acl.read().max(revision as u8));
    OK
}

const RELATIVE: u16 = 0x8000;
const DEFAULTED: u16 = 8;
const PRESENT: u16 = 4;
unsafe extern "win64" fn descriptor_start(d: *mut u8, revision: u32) -> u32 {
    if revision != 1 {
        return REVISION;
    }
    d.write_bytes(0, 40);
    d.write(1);
    OK
}
unsafe extern "win64" fn set_dacl(d: *mut u8, present: u8, acl: u64, defaulted: u8) -> u32 {
    let control: u16 = get(d, 2);
    if d.read() != 1 {
        return REVISION;
    }
    if control & RELATIVE != 0 {
        return 0xc000_0079; // STATUS_INVALID_SECURITY_DESCR
    }
    let mut control = control & !(PRESENT | DEFAULTED);
    if present != 0 {
        control |= PRESENT | if defaulted != 0 { DEFAULTED } else { 0 };
    }
    put(d, 2, control);
    put(d, 32, if present != 0 { acl } else { 0 });
    OK
}
/// Part 0 owner, 1 group, 2 system list, 3 access list, in both forms
pub unsafe fn part(d: *const u8, i: usize) -> *const u8 {
    let control: u16 = get(d, 2);
    let listed = i < 2 || control & if i == 2 { 0x10 } else { PRESENT } != 0;
    if !listed {
        return ptr::null();
    }
    if control & RELATIVE == 0 {
        return get(d, 8 + i * 8);
    }
    match get::<u32>(d, 4 + i * 4) {
        0 => ptr::null(),
        offset => d.add(offset as usize),
    }
}
unsafe fn part_bytes(d: *const u8, i: usize) -> usize {
    let p = part(d, i);
    match i {
        _ if p.is_null() => 0,
        0 | 1 => sid_length(p) as usize,
        _ => usize::from(get::<u16>(p, 2)).next_multiple_of(4),
    }
}
unsafe extern "win64" fn owner(d: *const u8, out: *mut *const u8, defaulted: *mut u8) -> u32 {
    out.write(part(d, 0));
    defaulted.write((get::<u16>(d, 2) & 1 != 0).into());
    OK
}
unsafe extern "win64" fn group(d: *const u8, out: *mut *const u8, defaulted: *mut u8) -> u32 {
    out.write(part(d, 1));
    defaulted.write((get::<u16>(d, 2) & 2 != 0).into());
    OK
}
unsafe fn list(d: *const u8, i: usize, flag: u16, present: *mut u8, out: *mut *const u8, defaulted: *mut u8) -> u32 {
    let control: u16 = get(d, 2);
    let there = control & flag != 0;
    present.write(there.into());
    if there {
        out.write(part(d, i));
        defaulted.write((control & flag << 1 != 0).into());
    }
    OK
}
unsafe extern "win64" fn dacl(d: *const u8, present: *mut u8, out: *mut *const u8, defaulted: *mut u8) -> u32 {
    list(d, 3, PRESENT, present, out, defaulted)
}
unsafe extern "win64" fn sacl(d: *const u8, present: *mut u8, out: *mut *const u8, defaulted: *mut u8) -> u32 {
    list(d, 2, 0x10, present, out, defaulted)
}
unsafe extern "win64" fn descriptor_length(d: *const u8) -> u32 {
    let head = if get::<u16>(d, 2) & RELATIVE != 0 { 20 } else { 40 };
    (head + (0..4).map(|i| part_bytes(d, i)).sum::<usize>()) as u32
}
unsafe extern "win64" fn to_relative(d: *const u8, out: *mut u8, room: *mut u32) -> u32 {
    if get::<u16>(d, 2) & RELATIVE != 0 {
        return 0xc000_00e7; // STATUS_BAD_DESCRIPTOR_FORMAT
    }
    let all = 20 + (0..4).map(|i| part_bytes(d, i)).sum::<usize>();
    if (room.read() as usize) < all {
        room.write(all as u32);
        return SMALL;
    }
    room.write(all as u32);
    out.write_bytes(0, 20);
    out.write(1);
    put(out, 2, get::<u16>(d, 2) | RELATIVE);
    let mut at = 20;
    for i in [2, 3, 0, 1] {
        let bytes = part_bytes(d, i);
        if bytes != 0 {
            put(out, 4 + i * 4, at as u32);
            out.add(at).copy_from_nonoverlapping(part(d, i), bytes);
            at += bytes;
        }
    }
    OK
}

// ---- memory ranges in resource lists ----------------------------------------------------------------
/// Type, flags and length field of a range. Long ones count in larger units.
pub fn range(bytes: u64) -> Option<(u8, u16, u32)> {
    if let Ok(bytes) = u32::try_from(bytes) {
        return Some((3, 0, bytes));
    }
    [(8, 0x200), (16, 0x400), (32, 0x800)].into_iter().find_map(|(shift, flag)| {
        let units = u32::try_from(bytes >> shift).ok()?;
        (u64::from(units) << shift == bytes).then_some((7, flag, units))
    })
}
unsafe extern "win64" fn range_read(entry: *const u8, start: *mut u64) -> u64 {
    let (kind, flags, units): (u8, u16, u32) = (get(entry, 0), get(entry, 2), get(entry, 12));
    if !start.is_null() {
        start.write(get(entry, 4));
    }
    let shift = match flags & 0xe00 {
        _ if kind != 7 => 0,
        0x200 => 8,
        0x400 => 16,
        0x800 => 32,
        _ => 0,
    };
    u64::from(units) << shift
}
unsafe extern "win64" fn range_write(entry: *mut u8, kind: u8, bytes: u64, start: u64) -> u32 {
    let coded = match kind {
        3 | 7 => range(bytes),
        1 => u32::try_from(bytes).ok().map(|n| (1, 0, n)),
        _ => None,
    };
    let Some((kind, flag, units)) = coded else { return INVALID };
    entry.write(kind);
    put(entry, 2, get::<u16>(entry, 2) & !0xe00 | flag);
    put(entry, 4, start);
    put(entry, 12, units);
    OK
}

/// `IO_RESOURCE_DESCRIPTOR`: length at 8, alignment at 12, lowest and highest
/// address behind. Length and alignment count in the same units.
unsafe extern "win64" fn wish_read(entry: *const u8, align: *mut u64, low: *mut u64, high: *mut u64) -> u64 {
    let (kind, flags): (u8, u16) = (get(entry, 1), get(entry, 4));
    let shift = match flags & 0xe00 {
        0x200 if kind == 7 => 8,
        0x400 if kind == 7 => 16,
        0x800 if kind == 7 => 32,
        _ => 0,
    };
    let values = [u64::from(get::<u32>(entry, 12)) << shift, get(entry, 16), get(entry, 24)];
    for (out, value) in [align, low, high].into_iter().zip(values) {
        if !out.is_null() {
            out.write(value);
        }
    }
    u64::from(get::<u32>(entry, 8)) << shift
}
unsafe extern "win64" fn wish_write(entry: *mut u8, kind: u8, bytes: u64, align: u64, low: u64, high: u64) -> u32 {
    let small = |n: u64| u32::try_from(n).ok();
    let coded = match (small(bytes), small(align)) {
        (Some(bytes), Some(align)) if matches!(kind, 1 | 3 | 7) => Some((if kind == 7 { 3 } else { kind }, 0, bytes, align)),
        _ if matches!(kind, 3 | 7) => [(8, 0x200u16), (16, 0x400), (32, 0x800)].into_iter().find_map(|(shift, flag)| {
            let exact = |n: u64| small(n >> shift).filter(|u| u64::from(*u) << shift == n);
            Some((7, flag, exact(bytes)?, exact(align)?))
        }),
        _ => None,
    };
    let Some((kind, flag, bytes, align)) = coded else { return INVALID };
    entry.add(1).write(kind);
    put(entry, 4, get::<u16>(entry, 4) & !0xe00 | flag);
    put(entry, 8, [bytes, align]);
    put(entry, 16, [low, high]);
    OK
}

// ---- RTL_GENERIC_TABLE ----------------------------------------------------------------------------------
// The driver supplies comparison and memory. Elements form one sorted chain in
// the list of the table, so a search walks it from the start.
const LINKS: usize = 24;
const DATA: usize = 40;
const EQUAL: u32 = 2;
type Compare = unsafe extern "win64" fn(*mut u8, *const u8, *const u8) -> u32;
type Allocate = unsafe extern "win64" fn(*mut u8, u32) -> *mut u8;
type Free = unsafe extern "win64" fn(*mut u8, *mut u8);

unsafe extern "win64" fn table_start(t: *mut u8, compare: u64, allocate: u64, free: u64, context: u64) {
    t.write_bytes(0, 72);
    let list = t.add(8) as u64;
    put(t, 8, [list, list]);
    put(t, 40, [compare, allocate, free, context]);
}
/// The element that equals `data`, or the place in the chain before which it goes
unsafe fn seek(t: *mut u8, data: *const u8) -> Result<*mut u8, *mut u8> {
    let compare: Compare = get(t, 40);
    let head = t.add(8);
    let mut at: *mut u8 = get(head, 0);
    while at != head {
        match compare(t, data, at.add(DATA - LINKS)) {
            EQUAL => return Ok(at),
            0 => break,
            _ => at = get(at, 0),
        }
    }
    Err(at)
}
unsafe extern "win64" fn table_find(t: *mut u8, data: *const u8) -> *mut u8 {
    seek(t, data).map_or(ptr::null_mut(), |at| at.add(DATA - LINKS))
}
unsafe extern "win64" fn table_insert(t: *mut u8, data: *const u8, bytes: u32, new: *mut u8) -> *mut u8 {
    let (result, fresh) = match seek(t, data) {
        Ok(at) => (at.add(DATA - LINKS), false),
        Err(next) => {
            let allocate: Allocate = get(t, 48);
            let node = allocate(t, bytes + DATA as u32);
            if !node.is_null() {
                node.write_bytes(0, DATA);
                node.add(DATA).copy_from_nonoverlapping(data, bytes as usize);
                let (own, last): (*mut u8, *mut u8) = (node.add(LINKS), get(next, 8));
                put(own, 0, [next, last]);
                put(last, 0, own);
                put(next, 8, own);
                put(t, 36, get::<u32>(t, 36) + 1);
                put(t, 0, node);
                (node.add(DATA), true)
            } else {
                (node, false)
            }
        }
    };
    if !new.is_null() {
        new.write(fresh.into());
    }
    result
}
unsafe extern "win64" fn table_delete(t: *mut u8, data: *const u8) -> u8 {
    let Ok(at) = seek(t, data) else { return 0 };
    let [next, last]: [*mut u8; 2] = get(at, 0);
    put(last, 0, next);
    put(next, 8, last);
    let count = get::<u32>(t, 36) - 1;
    put(t, 36, count);
    // Drivers test the root for an empty table.
    let first: *mut u8 = get(t, 8);
    put(t, 0, if count == 0 { ptr::null_mut() } else { first.sub(LINKS) });
    let free: Free = get(t, 56);
    free(t, at.sub(LINKS));
    1
}
unsafe extern "win64" fn table_next(t: *mut u8, restart: *mut *mut u8) -> *mut u8 {
    let head = t.add(8);
    let from = restart.read();
    let at: *mut u8 = get(if from.is_null() { head } else { from }, 0);
    if at == head {
        return ptr::null_mut();
    }
    restart.write(at);
    at.add(DATA - LINKS)
}

pub fn find(name: &str) -> Option<u64> {
    let f = match name {
        "RtlTestBit" => test_bit as *const (),
        "RtlSetBit" => set_bit as *const (),
        "RtlClearBit" => clear_bit as *const (),
        "RtlSetBits" => set_bits as *const (),
        "RtlClearBits" => clear_bits as *const (),
        "RtlClearAllBits" => clear_all as *const (),
        "RtlAreBitsClear" => are_clear as *const (),
        "RtlFindClearBits" => find_clear as *const (),
        "RtlFindSetBits" => find_set as *const (),
        "RtlFindClearBitsAndSet" => find_and_set as *const (),
        "RtlFindNextForwardRunClear" => next_clear_run as *const (),
        "RtlUpcaseUnicodeChar" => upper as *const (),
        "RtlDowncaseUnicodeChar" => lower as *const (),
        "tolower" => lower_ascii as *const (),
        "RtlPrefixUnicodeString" => begins as *const (),
        "RtlxUnicodeStringToAnsiSize" => bytes_with_end as *const (),
        "RtlInt64ToUnicodeString" => number_text as *const (),
        "_wcsnset_s" => fill_wide as *const (),
        "RtlAreBitsSet" => are_set as *const (),
        "RtlNumberOfSetBits" => count_set as *const (),
        "RtlNumberOfClearBits" => count_clear as *const (),
        "RtlMultiByteToUnicodeN" => to_unicode as *const (),
        "RtlUnicodeToMultiByteN" => to_bytes as *const (),
        "RtlUnicodeToMultiByteSize" => bytes_needed as *const (),
        "RtlAnsiCharToUnicodeChar" => next_character as *const (),
        "RtlCharToInteger" => to_number as *const (),
        "RtlCompareString" => compare as *const (),
        "wcsncat_s" => append_wide as *const (),
        "RtlZeroMemory" => clear as *const (),
        "RtlValidSid" => sid_valid as *const (),
        "RtlLengthSid" => sid_length as *const (),
        "RtlEqualSid" => sid_equal as *const (),
        "RtlInitializeSid" => sid_start as *const (),
        "RtlSubAuthoritySid" => sid_part as *const (),
        "RtlCreateAcl" => acl_start as *const (),
        "RtlAddAccessAllowedAce" => allow as *const (),
        "RtlCreateSecurityDescriptor" => descriptor_start as *const (),
        "RtlSetDaclSecurityDescriptor" => set_dacl as *const (),
        "RtlGetOwnerSecurityDescriptor" => owner as *const (),
        "RtlGetGroupSecurityDescriptor" => group as *const (),
        "RtlGetDaclSecurityDescriptor" => dacl as *const (),
        "RtlGetSaclSecurityDescriptor" => sacl as *const (),
        "RtlLengthSecurityDescriptor" => descriptor_length as *const (),
        "RtlAbsoluteToSelfRelativeSD" => to_relative as *const (),
        "RtlCmDecodeMemIoResource" => range_read as *const (),
        "RtlCmEncodeMemIoResource" => range_write as *const (),
        "RtlIoDecodeMemIoResource" => wish_read as *const (),
        "RtlIoEncodeMemIoResource" => wish_write as *const (),
        "RtlInitializeGenericTable" => table_start as *const (),
        "RtlLookupElementGenericTable" => table_find as *const (),
        "RtlInsertElementGenericTable" => table_insert as *const (),
        "RtlDeleteElementGenericTable" => table_delete as *const (),
        "RtlEnumerateGenericTableWithoutSplaying" => table_next as *const (),
        _ => return None,
    };
    Some(f as usize as u64)
}
