//! Regular expressions of the C library. macOS has a smaller `regex_t` and other
//! values for the flags than the library of this host.
use std::ffi::{c_char, c_int, c_void};

#[repr(C)]
pub struct Regex {
    magic: c_int,
    groups: usize,
    end: *const c_char,
    /// The expression of this host.
    inner: *mut libc::regex_t,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Match {
    from: i64,
    to: i64,
}

const EXTENDED: c_int = 1;
const ICASE: c_int = 2;
const NOSUB: c_int = 4;
const NEWLINE: c_int = 8;
const LITERAL: c_int = 16;
const PEND: c_int = 32;
/// For `regexec`: the text is where the first match says.
const STARTEND: c_int = 4;
const MAGIC: c_int = 0xf265;
const NO_MEMORY: c_int = 12;
const BAD_ARGUMENT: c_int = 16;

/// Text that only means itself, in the basic syntax.
fn literal(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 2);
    for &c in text {
        if matches!(c, b'\\' | b'.' | b'[' | b'*' | b'^' | b'$') {
            out.push(b'\\');
        }
        out.push(c);
    }
    out
}

pub unsafe extern "C" fn regcomp(to: *mut Regex, pattern: *const c_char, flags: c_int) -> c_int {
    let length = match flags & PEND != 0 {
        true => (*to).end.offset_from(pattern).max(0) as usize,
        false => libc::strlen(pattern),
    };
    let mut text = std::slice::from_raw_parts(pattern.cast::<u8>(), length).to_vec();
    let mut own = 0;
    if flags & LITERAL != 0 {
        text = literal(&text);
    } else if flags & EXTENDED != 0 {
        own |= libc::REG_EXTENDED;
    }
    for (theirs, ours) in [(ICASE, libc::REG_ICASE), (NOSUB, libc::REG_NOSUB), (NEWLINE, libc::REG_NEWLINE)] {
        if flags & theirs != 0 {
            own |= ours;
        }
    }
    text.push(0);
    let inner = libc::calloc(1, size_of::<libc::regex_t>()).cast::<libc::regex_t>();
    if inner.is_null() {
        return NO_MEMORY;
    }
    let result = libc::regcomp(inner, text.as_ptr().cast(), own);
    if result != 0 {
        libc::free(inner.cast());
        (*to).inner = std::ptr::null_mut();
        return result;
    }
    // The number of groups comes first on every system.
    (*to).magic = MAGIC;
    (*to).groups = *inner.cast::<usize>();
    (*to).inner = inner;
    0
}

pub unsafe extern "C" fn regexec(r: *const Regex, text: *const c_char, count: usize, to: *mut Match, flags: c_int) -> c_int {
    if (*r).magic != MAGIC || (*r).inner.is_null() {
        return BAD_ARGUMENT;
    }
    let own = flags & (libc::REG_NOTBOL | libc::REG_NOTEOL);
    if flags & STARTEND == 0 {
        return libc::regexec((*r).inner, text, count, to.cast(), own);
    }
    let Match { from, to: end } = *to;
    if from < 0 || end < from {
        return BAD_ARGUMENT;
    }
    // This part need not end with a zero, and one within it ends the search.
    let mut part = std::slice::from_raw_parts(text.cast::<u8>().add(from as usize), (end - from) as usize).to_vec();
    part.push(0);
    let result = libc::regexec((*r).inner, part.as_ptr().cast(), count, to.cast(), own);
    if result == 0 {
        for m in std::slice::from_raw_parts_mut(to, count) {
            if m.from >= 0 {
                m.from += from;
                m.to += from;
            }
        }
    }
    result
}

pub unsafe extern "C" fn regfree(r: *mut Regex) {
    if (*r).magic == MAGIC && !(*r).inner.is_null() {
        libc::regfree((*r).inner);
        libc::free((*r).inner.cast::<c_void>());
    }
    (*r).magic = 0;
    (*r).inner = std::ptr::null_mut();
}

pub unsafe extern "C" fn regerror(error: c_int, _: *const Regex, to: *mut c_char, size: usize) -> usize {
    libc::regerror(error, std::ptr::null(), to, size)
}
