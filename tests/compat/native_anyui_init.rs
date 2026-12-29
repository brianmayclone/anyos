// SPDX-License-Identifier: MIT
//! Exercise the library directly, bypassing libanyui_client's desktop check.
#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let Some(handle) = dynlink::dl_open("/Libraries/libanyui.so") else {
        anyos_std::process::exit(2);
    };
    let Some(symbol) = dynlink::dl_sym(&handle, "anyui_init") else {
        anyos_std::process::exit(3);
    };
    // SAFETY: anyui_init exports this C ABI in libanyui/src/exports/library.rs.
    let init: extern "C" fn() -> u32 = unsafe { core::mem::transmute(symbol) };
    let first = init();
    let second = init();
    anyos_std::println!("ANYUI_INIT {} {}", first, second);
}
