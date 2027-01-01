// SPDX-License-Identifier: MIT
//! Ordinal resources in the read-only section of generated PE32+ libraries.
use super::{align_up_u32, put_u16, put_u32};
use alloc::vec::Vec;

pub(super) fn append(name: &str, out: &mut Vec<u8>, section: u32) -> (u32, u32) {
    if name.eq_ignore_ascii_case("kernel32.dll") || name.eq_ignore_ascii_case("kernelbase.dll") {
        let (lang, version) = profile_version();
        directory(out, section, 16, lang, &[(1, version)])
    } else if name.eq_ignore_ascii_case("comctl32.dll") {
        // MFC reads the frame font before it resizes the individual pages.
        // Match open_sheet in property_sheet64.h, which adds controls at runtime.
        let tabs = frame(200);
        let wizard = frame(240);
        directory(out, section, 5, 0, &[(1006, &tabs), (1020, &wizard)])
    } else {
        (0, 0)
    }
}

/// Standard DLGTEMPLATE with DS_SETFONT. The 8 pt shell font corresponds
/// to the sheet's 16 eighths of a pixel per dialog unit at 96 DPI.
fn frame(width: u16) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0x80c800c0u32.to_le_bytes());
    bytes.extend_from_slice(&0x10000u32.to_le_bytes());
    // No children, origin, dimensions, no menu, default class, empty title, points.
    for word in [0, 0, 0, width, 180, 0, 0, 0, 8]
        .into_iter()
        .chain("MS Shell Dlg".encode_utf16())
        .chain([0])
    {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes
}

/// llvm-rc produces a null header followed by one ordinal resource.
/// Use exactly the same VS_VERSION_INFO bytes as the PE32 runtime.
fn profile_version() -> (u16, &'static [u8]) {
    const RES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/profile32.res"));
    const SIZE: usize = u32::from_le_bytes([RES[32], RES[33], RES[34], RES[35]]) as usize;
    const _: () = assert!(
        RES[4] == 32
            && RES[36] == 32
            && RES[42] == 16
            && RES[46] == 1
            && SIZE >= 52
            && SIZE + 64 <= RES.len()
    );
    let lang = u16::from_le_bytes([RES[54], RES[55]]);
    (lang, &RES[64..64 + SIZE])
}

/// One resource type, sorted integer names and one language per name.
/// Directory links are relative to the root, payload addresses are RVAs.
fn directory(
    out: &mut Vec<u8>,
    section: u32,
    kind: u32,
    lang: u16,
    entries: &[(u32, &[u8])],
) -> (u32, u32) {
    let start = align_up_u32(out.len() as u32, 4) as usize;
    let languages = start + 40 + entries.len() * 8;
    out.resize(languages + entries.len() * 40, 0);
    put_u16(out, start + 14, 1);
    put_u32(out, start + 16, kind);
    put_u32(out, start + 20, 0x80000018);
    put_u16(out, start + 38, entries.len() as u16);
    for (i, &(id, bytes)) in entries.iter().enumerate() {
        let entry = start + 40 + i * 8;
        let sub = languages + i * 40;
        put_u32(out, entry, id);
        put_u32(out, entry + 4, 0x80000000 | (sub - start) as u32);
        put_u16(out, sub + 14, 1);
        put_u32(out, sub + 16, lang as u32);
        put_u32(out, sub + 20, (sub + 24 - start) as u32);
        let offset = align_up_u32(out.len() as u32, 4);
        put_u32(out, sub + 24, section + offset);
        put_u32(out, sub + 28, bytes.len() as u32);
        out.resize(offset as usize, 0);
        out.extend_from_slice(bytes);
    }
    (section + start as u32, (out.len() - start) as u32)
}
