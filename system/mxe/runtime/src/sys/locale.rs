//! Character classes and locale numbers.
use super::{given, put, stream};
use std::ffi::{c_char, c_int};

/// `_RuneLocale`. Inline functions such as `isalpha` read it directly.
#[repr(C, align(16))]
pub struct Runes([u8; 3264]);
pub static mut DEFAULT: Runes = Runes([0; 3264]);
pub static mut CURRENT: *const Runes = &raw const DEFAULT;

const TYPES: usize = 60;
const LOWER: usize = TYPES + 256 * 4;
const UPPER: usize = LOWER + 256 * 4;

fn class(c: u8) -> u32 {
    let mut t = 0;
    let mut set = |yes: bool, bit: u32| if yes { t |= bit };
    set(c.is_ascii_alphabetic(), 0x100);
    set(c.is_ascii_control(), 0x200);
    set(c.is_ascii_digit(), 0x400);
    set(c.is_ascii_graphic(), 0x800);
    set(c.is_ascii_lowercase(), 0x1000);
    set(c.is_ascii_punctuation(), 0x2000);
    set(matches!(c, 9..=13 | 32), 0x4000);
    set(c.is_ascii_uppercase(), 0x8000);
    set(c.is_ascii_hexdigit(), 0x10000);
    set(matches!(c, 9 | 32), 0x20000);
    set(c.is_ascii_graphic() || c == 32, 0x40000);
    t | (c as char).to_digit(16).unwrap_or(0)
}

pub fn init() {
    unsafe {
        let base = &raw mut DEFAULT as *mut u8;
        std::ptr::copy_nonoverlapping(b"RuneMagA".as_ptr(), base, 8);
        std::ptr::copy_nonoverlapping(b"NONE".as_ptr(), base.add(8), 4);
        for c in 0..=255u8 {
            let i = c as usize * 4;
            put(base, TYPES + i, if c < 128 { class(c) } else { 0 });
            put(base, LOWER + i, c.to_ascii_lowercase() as i32);
            put(base, UPPER + i, c.to_ascii_uppercase() as i32);
        }
        extern "C" {
            fn setlocale(category: c_int, name: *const c_char) -> *mut c_char;
        }
        // Programs start in the C locale. musl always handles UTF-8 there
        // once a character set has been chosen explicitly.
        setlocale(6, c"C".as_ptr());
    }
}

fn wide_class(c: c_int) -> u32 {
    if (0..128).contains(&c) {
        return class(c as u8);
    }
    let Some(c) = char::from_u32(c as u32) else { return 0 };
    let mut t = 0;
    let mut set = |yes: bool, bit: u32| if yes { t |= bit };
    set(c.is_alphabetic(), 0x100);
    set(c.is_control(), 0x200);
    set(!c.is_whitespace() && !c.is_control(), 0x800);
    set(c.is_lowercase(), 0x1000);
    set(!c.is_alphanumeric() && !c.is_whitespace() && !c.is_control(), 0x2000);
    set(c.is_whitespace(), 0x4000);
    set(c.is_uppercase(), 0x8000);
    set(!c.is_control(), 0x40000);
    t
}
pub extern "C" fn maskrune(c: c_int, mask: u64) -> c_int {
    (wide_class(c) & mask as u32) as c_int
}
pub extern "C" fn istype(c: c_int, mask: u64) -> c_int {
    (maskrune(c, mask) != 0) as c_int
}
pub extern "C" fn to_lower(c: c_int) -> c_int {
    char::from_u32(c as u32).and_then(|c| c.to_lowercase().next()).map_or(c, |c| c as c_int)
}
pub extern "C" fn to_upper(c: c_int) -> c_int {
    char::from_u32(c as u32).and_then(|c| c.to_uppercase().next()).map_or(c, |c| c as c_int)
}

/// all, collate, ctype, monetary, numeric, time, messages
const CATEGORY: [c_int; 7] = [6, 3, 0, 4, 1, 2, 5];
pub unsafe extern "C" fn setlocale(category: c_int, name: *const c_char) -> *mut c_char {
    match CATEGORY.get(category as usize) {
        Some(&c) => {
            let result = libc::setlocale(c, name);
            MB_CUR_MAX = mb_cur_max_now();
            result
        }
        None => std::ptr::null_mut(),
    }
}
/// Mask bits: collate, ctype, messages, monetary, numeric, time.
pub unsafe extern "C" fn newlocale(mask: c_int, name: *const c_char, base: *mut libc::c_void) -> *mut libc::c_void {
    let mask = super::bits(mask as u32, &[(1, 1 << 3), (2, 1), (4, 1 << 5), (8, 1 << 4), (16, 1 << 1), (32, 1 << 2)]);
    // `base` stays with the caller here. The C library below would change and return it.
    let copy = if base.is_null() { base.cast() } else { libc::duplocale(base.cast()) };
    let made = libc::newlocale(mask as c_int, name, copy);
    if made.is_null() && !copy.is_null() {
        libc::freelocale(copy);
    }
    made.cast()
}

/// The name of the locale for the first category in `mask`.
pub unsafe extern "C" fn querylocale(mask: c_int, _locale: *mut libc::c_void) -> *const c_char {
    let names = [libc::LC_COLLATE, libc::LC_CTYPE, libc::LC_MESSAGES, libc::LC_MONETARY, libc::LC_NUMERIC, libc::LC_TIME];
    let at = names.iter().enumerate().find(|(i, _)| mask & 1 << i != 0).map_or(libc::LC_CTYPE, |(_, c)| *c);
    libc::setlocale(at, std::ptr::null())
}

type Locale = *mut libc::c_void;

/// `_c_locale`: programs only use the address, for the C locale.
pub static C_LOCALE: usize = 0;

/// Selects a locale for one call. No locale stands for the C locale.
struct Using(libc::locale_t);
impl Using {
    unsafe fn new(locale: Locale) -> Using {
        static C: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let locale = match locale as usize {
            l if l == 0 || l == &raw const C_LOCALE as usize => *C.get_or_init(|| libc::newlocale(0x3f, c"C".as_ptr(), std::ptr::null_mut()) as usize),
            l => l,
        };
        Using(libc::uselocale(locale as libc::locale_t))
    }
}
impl Drop for Using {
    fn drop(&mut self) {
        // The program sees the error of the call, not of this one.
        unsafe {
            let e = *libc::__errno_location();
            libc::uselocale(self.0);
            *libc::__errno_location() = e;
        }
    }
}

macro_rules! localized {
    ($($name:ident = $plain:ident($($a:ident: $t:ty),*) -> $r:ty;)*) => { $(
        pub unsafe extern "C" fn $name($($a: $t,)* locale: Locale) -> $r {
            extern "C" { fn $plain($($a: $t),*) -> $r; }
            let _using = Using::new(locale);
            $plain($($a),*)
        }
    )* };
}
// `State` is 128 bytes on macOS and 8 bytes in musl, so it fits.
type State = *mut libc::c_void;
type Wide = *mut u32;
localized! {
    btowc_l = btowc(c: c_int) -> u32;
    wctob_l = wctob(c: u32) -> c_int;
    mbrlen_l = mbrlen(s: *const c_char, n: usize, state: State) -> usize;
    mbtowc_l = mbtowc(out: Wide, s: *const c_char, n: usize) -> c_int;
    mbrtowc_l = mbrtowc(out: Wide, s: *const c_char, n: usize, state: State) -> usize;
    mbsrtowcs_l = mbsrtowcs(out: Wide, s: *mut *const c_char, n: usize, state: State) -> usize;
    mbsnrtowcs_l = mbsnrtowcs(out: Wide, s: *mut *const c_char, bytes: usize, n: usize, state: State) -> usize;
    mbstowcs_l = mbstowcs(out: Wide, s: *const c_char, n: usize) -> usize;
    wcstombs_l = wcstombs(out: *mut c_char, s: *const u32, n: usize) -> usize;
    wctomb_l = wctomb(out: *mut c_char, c: u32) -> c_int;
    wcrtomb_l = wcrtomb(out: *mut c_char, c: u32, state: State) -> usize;
    wcsrtombs_l = wcsrtombs(out: *mut c_char, s: *mut *const u32, n: usize, state: State) -> usize;
    wcsnrtombs_l = wcsnrtombs(out: *mut c_char, s: *mut *const u32, wide: usize, n: usize, state: State) -> usize;
    strtol_l = strtol(s: *const c_char, end: *mut *mut c_char, base: c_int) -> i64;
    strtoul_l = strtoul(s: *const c_char, end: *mut *mut c_char, base: c_int) -> u64;
    strtoll_l = strtoll(s: *const c_char, end: *mut *mut c_char, base: c_int) -> i64;
    strtoull_l = strtoull(s: *const c_char, end: *mut *mut c_char, base: c_int) -> u64;
    atof_l = atof(s: *const c_char) -> f64;
}

pub unsafe extern "C" fn mb_cur_max(locale: Locale) -> c_int {
    extern "C" {
        fn __ctype_get_mb_cur_max() -> usize;
    }
    let _using = Using::new(locale);
    __ctype_get_mb_cur_max() as c_int
}
/// MXE supports the single-byte C locale and UTF-8. Both use the same
/// date and numeric strings, indexed by macOS nl_item values.
pub unsafe extern "C" fn langinfo_l(item: c_int, locale: Locale) -> *const c_char {
    const CODESET: c_int = 0;
    if item == CODESET && mb_cur_max(locale) == 1 {
        return c"US-ASCII".as_ptr();
    }
    super::image::langinfo(item)
}

pub unsafe extern "C" fn mb_cur_max_now() -> c_int {
    mb_cur_max(usize::MAX as Locale)
}
/// The same number for programs that read it directly.
pub static mut MB_CUR_MAX: c_int = 1;

/// `wctype` names a mask here, the same one that `isalpha` uses.
pub unsafe extern "C" fn wctype(name: *const c_char) -> u32 {
    match std::ffi::CStr::from_ptr(name).to_bytes() {
        b"alnum" => 0x500,
        b"alpha" => 0x100,
        b"blank" => 0x20000,
        b"cntrl" => 0x200,
        b"digit" => 0x400,
        b"graph" => 0x800,
        b"lower" => 0x1000,
        b"print" => 0x40000,
        b"punct" => 0x2000,
        b"space" => 0x4000,
        b"upper" => 0x8000,
        b"xdigit" => 0x10000,
        _ => 0,
    }
}
pub unsafe extern "C" fn wctype_l(name: *const c_char, _locale: Locale) -> u32 {
    wctype(name)
}
pub extern "C" fn iswctype(c: c_int, class: u32) -> c_int {
    istype(c, class as u64)
}
pub extern "C" fn iswctype_l(c: c_int, class: u32, _locale: Locale) -> c_int {
    istype(c, class as u64)
}

/// `struct lconv`. The last six numbers have another order than in musl.
#[repr(C)]
pub struct Conventions {
    text: [*const c_char; 10],
    numbers: [c_char; 14],
}
pub unsafe extern "C" fn localeconv() -> *const Conventions {
    thread_local!(static RESULT: std::cell::UnsafeCell<Conventions> =
        const { std::cell::UnsafeCell::new(Conventions { text: [std::ptr::null(); 10], numbers: [0; 14] }) });
    let s = &*libc::localeconv();
    RESULT.with(|r| {
        *r.get() = Conventions {
            text: [
                s.decimal_point, s.thousands_sep, s.grouping, s.int_curr_symbol, s.currency_symbol,
                s.mon_decimal_point, s.mon_thousands_sep, s.mon_grouping, s.positive_sign, s.negative_sign,
            ].map(|p| p as *const c_char),
            numbers: [
                s.int_frac_digits, s.frac_digits, s.p_cs_precedes, s.p_sep_by_space, s.n_cs_precedes,
                s.n_sep_by_space, s.p_sign_posn, s.n_sign_posn, s.int_p_cs_precedes, s.int_n_cs_precedes,
                s.int_p_sep_by_space, s.int_n_sep_by_space, s.int_p_sign_posn, s.int_n_sign_posn,
            ],
        };
        r.get() as *const Conventions
    })
}
pub unsafe extern "C" fn localeconv_l(locale: Locale) -> *const Conventions {
    let _using = Using::new(locale);
    localeconv()
}

// An argument list is a pointer when it is passed on.
type List = *mut libc::c_void;
mod raw {
    use super::*;
    extern "C" {
        pub fn vsnprintf(out: *mut c_char, len: usize, format: *const c_char, args: List) -> c_int;
        pub fn vasprintf(out: *mut *mut c_char, format: *const c_char, args: List) -> c_int;
        pub fn vsscanf(text: *const c_char, format: *const c_char, args: List) -> c_int;
        pub fn vprintf(format: *const c_char, args: List) -> c_int;
    }
}
/// The same functions for the list of a variadic function in Rust.
mod list {
    use super::*;
    use std::ffi::VaList;
    extern "C" {
        pub fn vsnprintf(out: *mut c_char, len: usize, format: *const c_char, args: VaList) -> c_int;
        pub fn vasprintf(out: *mut *mut c_char, format: *const c_char, args: VaList) -> c_int;
        pub fn vsscanf(text: *const c_char, format: *const c_char, args: VaList) -> c_int;
        pub fn vprintf(format: *const c_char, args: VaList) -> c_int;
    }
}
pub unsafe extern "C" fn vsnprintf_l(out: *mut c_char, len: usize, locale: Locale, format: *const c_char, args: List) -> c_int {
    let _using = Using::new(locale);
    raw::vsnprintf(out, len, format, args)
}
pub unsafe extern "C" fn vasprintf_l(out: *mut *mut c_char, locale: Locale, format: *const c_char, args: List) -> c_int {
    let _using = Using::new(locale);
    given::printed(out, raw::vasprintf(out, format, args))
}
pub unsafe extern "C" fn vasprintf(out: *mut *mut c_char, format: *const c_char, args: List) -> c_int {
    given::printed(out, raw::vasprintf(out, format, args))
}
pub unsafe extern "C" fn asprintf(out: *mut *mut c_char, format: *const c_char, args: ...) -> c_int {
    given::printed(out, list::vasprintf(out, format, args))
}
pub unsafe extern "C" fn vsscanf_l(text: *const c_char, locale: Locale, format: *const c_char, args: List) -> c_int {
    let _using = Using::new(locale);
    raw::vsscanf(text, format, args)
}
pub unsafe extern "C" fn vfprintf_l(file: *mut stream::File, locale: Locale, format: *const c_char, args: List) -> c_int {
    let _using = Using::new(locale);
    stream::vfprintf(file, format, args.cast())
}
/// `vsprintf_l`: the program vouches for the room.
pub unsafe extern "C" fn vsprintf_l(out: *mut c_char, locale: Locale, format: *const c_char, args: List) -> c_int {
    vsnprintf_l(out, i32::MAX as usize, locale, format, args)
}
pub unsafe extern "C" fn sprintf_l(out: *mut c_char, locale: Locale, format: *const c_char, args: ...) -> c_int {
    let _using = Using::new(locale);
    list::vsnprintf(out, i32::MAX as usize, format, args)
}
pub unsafe extern "C" fn vprintf_l(locale: Locale, format: *const c_char, args: List) -> c_int {
    let _using = Using::new(locale);
    raw::vprintf(format, args)
}
pub unsafe extern "C" fn printf_l(locale: Locale, format: *const c_char, args: ...) -> c_int {
    let _using = Using::new(locale);
    list::vprintf(format, args)
}
pub unsafe extern "C" fn snprintf_l(out: *mut c_char, len: usize, locale: Locale, format: *const c_char, args: ...) -> c_int {
    let _using = Using::new(locale);
    list::vsnprintf(out, len, format, args)
}
pub unsafe extern "C" fn asprintf_l(out: *mut *mut c_char, locale: Locale, format: *const c_char, args: ...) -> c_int {
    let _using = Using::new(locale);
    given::printed(out, list::vasprintf(out, format, args))
}
pub unsafe extern "C" fn sscanf_l(text: *const c_char, locale: Locale, format: *const c_char, args: ...) -> c_int {
    let _using = Using::new(locale);
    list::vsscanf(text, format, args)
}
pub unsafe extern "C" fn fprintf_l(file: *mut stream::File, locale: Locale, format: *const c_char, args: ...) -> c_int {
    let _using = Using::new(locale);
    stream::print(file, format, args)
}
