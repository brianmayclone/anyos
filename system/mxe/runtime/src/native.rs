//! A native arm64 host calls guest code directly. No translation cache or thunks.
pub const fn active() -> bool { false }
pub fn callable(function: usize) -> usize { function }
pub fn leave_cache() {}
pub fn leave() {}
pub fn report() {}
pub fn caller() -> Option<usize> { None }
pub fn each_call(_: impl FnMut(usize) -> bool) {}
pub fn discard(_: usize, _: usize) {}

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
