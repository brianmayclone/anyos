//! Error numbers.
//!
//! musl stores Linux numbers in its own thread-local variable. The program
//! only sees the address returned by `__error`, which it asks for on every
//! access. That call moves a pending Linux number into the variable of the
//! program, so functions of musl need no wrapper for this purpose.
//!
//! Go asks for the address once for each thread and then only reads. So calls of
//! the system, which end in `__syscall_ret`, also store their number at once.
use std::cell::UnsafeCell;
use std::ffi::{c_char, c_int, c_long, c_ulong, CStr};

thread_local!(static VALUE: UnsafeCell<c_int> = const { UnsafeCell::new(0) });

/// Linux number and macOS number where they differ.
const TABLE: &[(c_int, c_int)] = &[
    (11, 35), (35, 11), (36, 63), (37, 77), (38, 78), (39, 66), (40, 62), (42, 91), (43, 90),
    (61, 96), (62, 101), (63, 98), (60, 99), (67, 97), (71, 100), (72, 95), (74, 94), (75, 84),
    (84, 92), (87, 68), (88, 38), (89, 39), (90, 40), (91, 41), (92, 42), (93, 43), (94, 44),
    (95, 102), (96, 46), (97, 47), (98, 48), (99, 49), (100, 50), (101, 51), (102, 52), (103, 53),
    (104, 54), (105, 55), (106, 56), (107, 57), (108, 58), (109, 59), (110, 60), (111, 61),
    (112, 64), (113, 65), (114, 37), (115, 36), (116, 70), (122, 69), (125, 89), (126, 93), (130, 105),
    (131, 104),
];

pub fn to_mac(linux: c_int) -> c_int {
    TABLE.iter().find(|(l, _)| *l == linux).map_or(linux, |(_, m)| *m)
}

fn to_linux(mac: c_int) -> c_int {
    TABLE.iter().find(|(_, m)| *m == mac).map_or(mac, |(l, _)| *l)
}

pub unsafe extern "C" fn __error() -> *mut c_int {
    let pending = libc::__errno_location();
    VALUE.with(|v| {
        if *pending != 0 {
            *v.get() = to_mac(*pending);
            *pending = 0;
        }
        v.get()
    })
}

/// Records a Linux error number and returns -1.
pub fn fail(linux: c_int) -> c_int {
    unsafe { *libc::__errno_location() = linux };
    VALUE.with(|v| unsafe { *v.get() = to_mac(linux) });
    -1
}

/// Takes the place of the function in musl through which all its system calls return.
#[no_mangle]
pub extern "C" fn __syscall_ret(result: c_ulong) -> c_long {
    if result > -4096i64 as c_ulong { fail(-(result as i64) as c_int) as c_long } else { result as c_long }
}

/// For functions that return the error instead of setting it.
pub fn returned(linux: c_int) -> c_int {
    to_mac(linux)
}

/// `sys_errlist` and `sys_nerr`: the texts as a table, which some programs read.
pub static mut TEXTS: [*const c_char; 107] = [std::ptr::null(); 107];
pub static COUNT: c_int = 107;
pub unsafe fn fill_texts() {
    for n in 0..COUNT {
        TEXTS[n as usize] = strerror(n);
    }
}
pub unsafe extern "C" fn strerror(mac: c_int) -> *mut c_char {
    libc::strerror(to_linux(mac))
}

pub unsafe extern "C" fn strerror_r(mac: c_int, buffer: *mut c_char, len: usize) -> c_int {
    let text = CStr::from_ptr(strerror(mac)).to_bytes_with_nul();
    if len < text.len() {
        return 34;
    }
    std::ptr::copy_nonoverlapping(text.as_ptr() as *const c_char, buffer, text.len());
    0
}

pub unsafe extern "C" fn perror(prefix: *const c_char) {
    let message = CStr::from_ptr(strerror(*__error())).to_string_lossy();
    if prefix.is_null() || *prefix == 0 {
        eprintln!("{message}");
    } else {
        eprintln!("{}: {message}", CStr::from_ptr(prefix).to_string_lossy());
    }
}
