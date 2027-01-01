// SPDX-License-Identifier: MIT
//! The keyboard layouts that Windows lists in the registry, with the library
//! that has the tables of each. See win32/keyboard_dll.c.
use crate::registry_store as store;
use alloc::format;
use alloc::vec::Vec;

const KEY: &str = "800000026/KSYSTEM/KCurrentControlSet/KControl/KKeyboard~0020Layouts";
/// Number, name and library of the layouts that anyOS has.
const LAYOUTS: [(&str, &str, &str); 6] = [
    ("00000409", "US", "KBDUS.DLL"),
    ("00000407", "German", "KBDGR.DLL"),
    ("00000807", "Swiss German", "KBDSG.DLL"),
    ("0000040C", "French", "KBDFR.DLL"),
    ("00000415", "Polish (Programmers)", "KBDPL1.DLL"),
    ("0000040A", "Spanish", "KBDSP.DLL"),
];

fn text(value: &str) -> Vec<u8> {
    1u32.to_le_bytes().into_iter().chain(value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes)).collect()
}

/// The library is written last, with it an entry is complete.
fn library(number: &str) -> alloc::string::String {
    format!("{KEY}/K{number}/VLayout~0020File")
}

pub(crate) fn present(drive: &str) -> bool {
    LAYOUTS.iter().all(|(number, _, _)| store::exists(drive, &library(number)))
}

pub(crate) fn seed(drive: &str) -> bool {
    LAYOUTS.iter().filter(|(number, _, _)| !store::exists(drive, &library(number))).all(|(number, name, file)| {
        let key = format!("{KEY}/K{number}");
        store::create(drive, &key)
            && store::write(drive, &format!("{key}/VLayout~0020Text"), &text(name))
            && store::write(drive, &library(number), &text(file))
    })
}
