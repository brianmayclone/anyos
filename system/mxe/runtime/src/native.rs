//! A native arm64 host calls guest code directly. No translation cache or thunks.
pub const fn active() -> bool { false }
pub fn callable(function: usize) -> usize { function }
pub fn leave_cache() {}
pub fn leave() {}
pub fn report() {}
pub fn caller() -> Option<usize> { None }
pub fn each_call(_: impl FnMut(usize) -> bool) {}
pub fn discard(_: usize, _: usize) {}
pub fn keep(_: &str) {}
/// Only the translator chooses places and has pages for its own entries.
pub fn image_place(_: usize) -> usize { unreachable!("no translator") }
pub fn native_pages(_: usize) -> usize { unreachable!("no translator") }
pub fn callers() -> [usize; 3] { [0; 3] }
pub fn place(address: usize) -> String {
    crate::dyld::describe(address).unwrap_or_else(|| format!("{address:#x}"))
}

/// Programs for Apple processors use atomic instructions that the oldest arm64
/// processors do not know. Say so instead of failing inside a library.
/// They also read the size of a page from variables.
pub fn require_processor() {
    crate::sys::pages::tell();
    let known = unsafe { libc::getauxval(libc::AT_HWCAP) };
    let missing: Vec<&str> = [(libc::HWCAP_ATOMICS, "LSE"), (libc::HWCAP_LRCPC, "LRCPC")]
        .into_iter().filter(|(bit, _)| known & bit == 0).map(|(_, name)| name).collect();
    if !missing.is_empty() {
        crate::fail(format_args!("this processor is too old for macOS programs, it lacks {}", missing.join(" and ")));
    }
}

pub const JUMP: &str = "/usr/lib/system/libmxe_jump.dylib";
// On anyOS, TPIDRRO_EL0 points to the thread block. On Linux it does not, so
// variables of threads go through the trampoline of the host.
pub const JUMP_NAMES: [&str; 8] = ["_setjmp", "__setjmp", "_sigsetjmp", "_longjmp",
    "__longjmp", "_siglongjmp", "____chkstk_darwin", "___chkstk_darwin"];

pub unsafe fn call(function: usize, arguments: &[usize]) -> usize {
    let a = |n: usize| arguments.get(n).copied().unwrap_or(0);
    let f: unsafe extern "C" fn(usize, usize, usize, usize) -> usize = std::mem::transmute(function);
    f(a(0), a(1), a(2), a(3))
}

/// Functions for `long double` are those for `double` here.
pub fn alias(name: &str) -> &str {
    const LONG: &[&str] = &[
        "acosl", "atan2l", "atanl", "ceill", "copysignl", "cosl", "expl", "fabsl", "floorl", "fmaxl", "fmodl", "frexpl",
        "hypotl", "ldexpl", "log10l", "log2l", "logl", "modfl", "powl", "rintl", "roundl", "sinl", "sqrtl", "tanl", "truncl",
        "acoshl", "asinhl", "atanhl", "asinl", "sinhl", "coshl", "tanhl", "exp2l", "expm1l", "log1pl", "erfl",
        "erfcl", "lgammal", "tgammal", "fmal", "fdiml", "nearbyintl", "nextafterl", "nexttowardl", "remainderl",
        "remquol", "logbl", "ilogbl", "scalbnl", "scalblnl", "lrintl", "llrintl", "lroundl", "llroundl", "nanl",
    ];
    match name {
        "strtold" => "strtod",
        "wcstold" => "wcstod",
        "strtold_l" => "strtod_l",
        _ if LONG.contains(&name) => &name[..name.len() - 1],
        _ => name,
    }
}

// Darwin passes anonymous arguments on the stack, including the first one.
// An AAPCS64 va_list with both register areas exhausted reads that same
// stack. The host receives its 32-byte va_list by reference.
pub fn formatted(name: &str) -> Option<usize> {
    macro_rules! bridge {
        ($target:literal, $arg:literal, $source:literal) => {{
            #[unsafe(naked)]
            unsafe extern "C" fn forward() {
                core::arch::naked_asm!(
                    concat!("mov x9, ", $source),
                    "stp x29, x30, [sp, #-48]!",
                    "mov x29, sp",
                    "stp x9, xzr, [sp, #16]",
                    "stp xzr, xzr, [sp, #32]",
                    concat!("add ", $arg, ", sp, #16"),
                    concat!("bl ", $target),
                    "ldp x29, x30, [sp], #48",
                    "ret",
                );
            }
            forward as *const () as usize
        }};
    }
    Some(match name {
        "fprintf" => bridge!("vfprintf", "x2", "sp"),
        "vfprintf" => bridge!("vfprintf", "x2", "x2"),
        "printf" => bridge!("vprintf", "x1", "sp"),
        "vprintf" => bridge!("vprintf", "x1", "x1"),
        "sprintf" => bridge!("vsprintf", "x2", "sp"),
        "vsprintf" => bridge!("vsprintf", "x2", "x2"),
        "sscanf" => bridge!("vsscanf", "x2", "sp"),
        "vsscanf" => bridge!("vsscanf", "x2", "x2"),
        "snprintf" => bridge!("vsnprintf", "x3", "sp"),
        "vsnprintf" => bridge!("vsnprintf", "x3", "x3"),
        _ => return None,
    })
}
