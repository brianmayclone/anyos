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
pub fn require_processor() {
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
    use crate::sys::{fs, locale, misc, stream, tty};

    // In v-functions the Darwin list is already a pointer in the next
    // argument register. Otherwise the first anonymous argument is at sp.
    let listed = name.trim_start_matches("__").starts_with('v');
    macro_rules! bridge {
        ($arg:literal, $target:literal $(, $path:path)?) => {{
            macro_rules! entry {
                ($source:literal) => {{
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
                            $(f = sym $path,)?
                        );
                    }
                    forward as *const () as usize
                }};
            }
            if listed { entry!($arg) } else { entry!("sp") }
        }};
    }
    // These functions take one optional integer or pointer on the Darwin stack.
    // The host wrappers take it in a register and ignore it when unused.
    macro_rules! integer {
        ($reg:literal, $target:path) => {{
            #[unsafe(naked)]
            unsafe extern "C" fn forward() {
                core::arch::naked_asm!(
                    concat!("ldr ", $reg, ", [sp]"),
                    "b {f}", f = sym $target,
                );
            }
            forward as *const () as usize
        }};
    }
    Some(match name {
        // CoreFoundation passes NULL for the C locale. glibc's _l
        // functions require a real locale even for decimal conversions.
        "strtod_l" | "strtold_l" => locale::strtod_l as *const () as usize,
        "strtof_l" => locale::strtof_l as *const () as usize,
        "fcntl" => integer!("x2", fs::fcntl),
        "ioctl" => integer!("x2", tty::ioctl),
        "open" => integer!("w2", fs::open),
        "openat" => integer!("w3", fs::openat),
        "printf" | "vprintf" => bridge!("x1", "vprintf"),
        "sprintf" | "vsprintf" => bridge!("x2", "vsprintf"),
        "snprintf" | "vsnprintf" => bridge!("x3", "vsnprintf"),
        "dprintf" | "vdprintf" => bridge!("x2", "vdprintf"),
        "scanf" | "vscanf" => bridge!("x1", "vscanf"),
        "sscanf" | "vsscanf" => bridge!("x2", "vsscanf"),
        "wprintf" | "vwprintf" => bridge!("x1", "vwprintf"),
        "swprintf" | "vswprintf" => bridge!("x3", "vswprintf"),
        "swscanf" | "vswscanf" => bridge!("x2", "vswscanf"),
        // Keep MXE's allocator, Darwin FILE wrappers, locale and size checks.
        "asprintf" | "vasprintf" => bridge!("x2", "{f}", locale::vasprintf),
        "fprintf" | "vfprintf" => bridge!("x2", "{f}", stream::vfprintf),
        "fscanf" | "vfscanf" => bridge!("x2", "{f}", stream::vfscanf),
        "fwprintf" | "vfwprintf" => bridge!("x2", "{f}", stream::vfwprintf),
        "fwscanf" | "vfwscanf" => bridge!("x2", "{f}", stream::vfwscanf),
        "printf_l" | "vprintf_l" => bridge!("x2", "{f}", locale::vprintf_l),
        "fprintf_l" | "vfprintf_l" => bridge!("x3", "{f}", locale::vfprintf_l),
        "sprintf_l" | "vsprintf_l" => bridge!("x3", "{f}", locale::vsprintf_l),
        "snprintf_l" | "vsnprintf_l" => bridge!("x4", "{f}", locale::vsnprintf_l),
        "asprintf_l" | "vasprintf_l" => bridge!("x3", "{f}", locale::vasprintf_l),
        "sscanf_l" | "vsscanf_l" => bridge!("x3", "{f}", locale::vsscanf_l),
        "__snprintf_chk" | "__vsnprintf_chk" => bridge!("x5", "{f}", misc::vsnprintf_chk),
        "__sprintf_chk" | "__vsprintf_chk" => bridge!("x4", "{f}", misc::vsprintf_chk),
        _ => return None,
    })
}
