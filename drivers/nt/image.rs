// SPDX-License-Identifier: MIT
//! PE32+ kernel driver images. Everything here works on bytes, so the same
//! code runs in host tests. The file is untrusted: each offset is checked
//! before use.
use alloc::{string::String, vec::Vec};

pub const PAGE: usize = 4096;
/// The driver of NVIDIA takes 98 MiB.
const LIMIT: usize = 128 << 20;

pub struct Section {
    pub start: usize,
    pub end: usize,
    pub write: bool,
    pub execute: bool,
}
pub struct Image {
    /// The image as it lies in memory, relocated to the requested base.
    pub bytes: Vec<u8>,
    pub entry: usize,
    pub sections: Vec<Section>,
}
pub type Result<T> = core::result::Result<T, String>;

fn bad<T>(why: &str) -> Result<T> {
    Err(String::from(why))
}
fn get<const N: usize>(b: &[u8], at: usize) -> Result<[u8; N]> {
    at.checked_add(N)
        .and_then(|end| b.get(at..end))
        .map(|s| s.try_into().unwrap())
        .ok_or_else(|| String::from("field outside the image"))
}
fn u16_at(b: &[u8], at: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(get(b, at)?).into())
}
fn u32_at(b: &[u8], at: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(get(b, at)?) as usize)
}
fn u64_at(b: &[u8], at: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(get(b, at)?))
}
fn put(b: &mut [u8], at: usize, v: u64) -> Result<()> {
    at.checked_add(8)
        .and_then(|end| b.get_mut(at..end))
        .ok_or_else(|| String::from("field outside the image"))?
        .copy_from_slice(&v.to_le_bytes());
    Ok(())
}
fn text(b: &[u8], at: usize) -> Result<&str> {
    let tail = b.get(at..).unwrap_or(&[]);
    let n = tail.iter().take(256).position(|c| *c == 0);
    n.and_then(|n| core::str::from_utf8(&tail[..n]).ok())
        .ok_or_else(|| String::from("invalid name"))
}

/// Size in memory, for reserving addresses before the image is laid out.
pub fn size(file: &[u8]) -> Result<usize> {
    let pe = u32_at(file, 60)?;
    if get(file, 0)? != *b"MZ" || get(file, pe)? != *b"PE\0\0" {
        return bad("not a PE file");
    }
    let opt = pe + 24;
    if u16_at(file, pe + 4)? != 0x8664 || u16_at(file, opt)? != 0x20b {
        return bad("not a 64-bit x86 driver");
    }
    if u16_at(file, opt + 68)? != 1 {
        return bad("not a kernel driver");
    }
    let size = u32_at(file, opt + 56)?;
    if size == 0 || size % PAGE != 0 || size > LIMIT || u32_at(file, opt + 32)? != PAGE {
        return bad("unsupported image layout");
    }
    Ok(size)
}

/// Driver model of a file by the libraries and functions it names, or `None`
/// for a file that is no driver of a known kind.
pub fn model(file: &[u8]) -> Option<&'static str> {
    size(file).ok()?;
    // First, because such a driver may look like another kind as well. It must
    // not start without the order that display drivers need.
    if display(file) {
        return Some("display");
    }
    let pe = u32_at(file, 60).ok()?;
    let opt = pe + 24;
    let count = u16_at(file, pe + 6).ok()?;
    let table = opt + u16_at(file, pe + 20).ok()?;
    // Position in the file of an address in the loaded image
    let place = |at: usize| {
        (0..count).find_map(|i| {
            let s = table + i * 40;
            let start = u32_at(file, s + 12).ok()?;
            let raw = u32_at(file, s + 16).ok()?;
            let offset = at.checked_sub(start).filter(|o| *o < raw)?;
            Some(u32_at(file, s + 20).ok()? + offset)
        })
    };
    let mut at = place(u32_at(file, opt + 120).ok()?)?;
    let (mut network, mut frameworks, mut stacked) = (false, false, false);
    for _ in 0..256 {
        let name = u32_at(file, at + 12).ok()?;
        if name == 0 {
            break;
        }
        let library = text(file, place(name)?).ok()?;
        if library.eq_ignore_ascii_case("storport.sys") {
            return Some("storport");
        }
        frameworks |= library.eq_ignore_ascii_case("wdfldr.sys");
        let kernel = library.eq_ignore_ascii_case("ntoskrnl.exe");
        if kernel || library.eq_ignore_ascii_case("ndis.sys") {
            let names = match u32_at(file, at).ok()? {
                0 => u32_at(file, at + 16).ok()?,
                n => n,
            };
            for i in 0..4096 {
                let entry = u64_at(file, place(names + i * 8)?).ok()?;
                if entry == 0 {
                    break;
                }
                if entry >> 63 == 0 {
                    let function = text(file, place(entry as usize + 2)?).ok()?;
                    // A driver that puts its device on another one by itself
                    stacked |= function == "IoAttachDeviceToDeviceStack";
                    network |= matches!(
                        function,
                        "NdisMRegisterMiniportDriver" | "NdisMRegisterWdiMiniportDriver"
                    );
                }
            }
        }
        at += 20;
    }
    match (network, stacked, frameworks) {
        (true, ..) => Some("ndis"),
        (_, true, _) => Some("wdm"),
        (.., true) => Some("wdf"),
        _ => None,
    }
}

/// A Wi-Fi driver from the time before WDI. It registers like a wired one, so
/// this is only asked for wireless cards.
pub fn before_wdi(file: &[u8]) -> bool {
    let names = |name: &[u8]| file.windows(name.len()).any(|w| w == name);
    names(b"NdisMRegisterMiniportDriver\0") && !names(b"NdisMRegisterWdiMiniportDriver\0")
}

/// Display drivers name the device of the display kernel instead of a library.
pub(super) fn display(file: &[u8]) -> bool {
    let name: Vec<u8> = "\\Device\\DxgKrnl\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    file.windows(name.len()).any(|w| w == name)
}

/// `import` returns the address of a function. An unknown one fails the load
/// with its name, because a silent stand-in would misbehave later.
pub fn load(
    file: &[u8],
    base: u64,
    cookie: u64,
    import: impl Fn(&str, &str) -> Option<u64>,
) -> Result<Image> {
    let size = size(file)?;
    let pe = u32_at(file, 60)?;
    let opt = pe + 24;
    let headers = u32_at(file, opt + 60)?;
    let count = u16_at(file, pe + 6)?;
    let table = opt + u16_at(file, pe + 20)?;
    if headers > size || headers > file.len() || table + count * 40 > headers {
        return bad("invalid headers");
    }
    let mut b = Vec::new();
    b.try_reserve_exact(size).map_err(|_| String::from("out of memory"))?;
    b.resize(size, 0);
    b[..headers].copy_from_slice(&file[..headers]);
    let mut sections: Vec<Section> = Vec::new();
    for i in 0..count {
        let at = table + i * 40;
        let start = u32_at(file, at + 12)?;
        let raw = u32_at(file, at + 16)?;
        let from = u32_at(file, at + 20)?;
        let span = u32_at(file, at + 8)?.max(raw);
        let flags = u32_at(file, at + 36)?;
        let end = start + span.next_multiple_of(PAGE);
        if start % PAGE != 0 || start < headers || end > size || span == 0 {
            return bad("invalid section");
        }
        if sections.iter().any(|s| start < s.end && s.start < end) {
            return bad("overlapping sections");
        }
        let data = file.get(from..from + raw).ok_or("truncated section")?;
        b[start..start + raw].copy_from_slice(data);
        let (execute, write) = (flags & 0x2000_0000 != 0, flags & 0x8000_0000 != 0);
        sections.push(Section { start, end, write, execute });
    }
    let directory = |b: &[u8], i: usize| -> Result<(usize, usize)> {
        if i >= u32_at(b, opt + 108)? {
            return Ok((0, 0));
        }
        Ok((u32_at(b, opt + 112 + i * 8)?, u32_at(b, opt + 116 + i * 8)?))
    };
    // Relocations
    let delta = base.wrapping_sub(u64_at(&b, opt + 24)?);
    let (mut at, bytes) = directory(&b, 5)?;
    let end = at + bytes;
    // Code without absolute addresses has no table. Only the flag says that
    // one was removed.
    if delta != 0 && at == 0 && u16_at(&b, opt - 2)? & 1 != 0 {
        return bad("image cannot be moved");
    }
    while at + 8 <= end {
        let (page, block) = (u32_at(&b, at)?, u32_at(&b, at + 4)?);
        if block < 8 || at + block > end {
            return bad("invalid relocation block");
        }
        for i in (at + 8..at + block).step_by(2) {
            let entry = u16_at(&b, i)?;
            match entry >> 12 {
                0 => {}
                10 => {
                    let field = page + (entry & 0xfff);
                    let value = u64_at(&b, field)?.wrapping_add(delta);
                    put(&mut b, field, value)?;
                }
                _ => return bad("unsupported relocation"),
            }
        }
        at += block;
    }
    put(&mut b, opt + 24, base)?;
    // Imports
    let (mut at, _) = directory(&b, 1)?;
    let mut missing = String::new();
    while at != 0 && u32_at(&b, at + 12)? != 0 {
        let names = match u32_at(&b, at)? {
            0 => u32_at(&b, at + 16)?,
            n => n,
        };
        let slots = u32_at(&b, at + 16)?;
        let module = String::from(text(&b, u32_at(&b, at + 12)?)?).to_ascii_lowercase();
        for i in (0..).step_by(8) {
            let name = u64_at(&b, names + i)?;
            if name == 0 {
                break;
            }
            let symbol = if name >> 63 != 0 {
                alloc::format!("#{}", name & 0xffff)
            } else {
                String::from(text(&b, name as usize + 2)?)
            };
            match import(&module, &symbol) {
                Some(address) => put(&mut b, slots + i, address)?,
                None => {
                    if missing.len() < 400 {
                        missing += &alloc::format!(" {}!{}", module, symbol);
                    }
                }
            }
        }
        at += 20;
    }
    if !missing.is_empty() {
        return Err(alloc::format!("needs functions anyOS lacks:{}", missing));
    }
    // The loader seeds the stack cookie. Drivers stop at once if it still
    // holds the value from the compiler.
    let (config, _) = directory(&b, 10)?;
    if config != 0 && u32_at(&b, config)? >= 96 {
        let field = u64_at(&b, config + 88)?;
        if field != 0 {
            let at = field.checked_sub(base).ok_or("invalid cookie")? as usize;
            let value = match cookie & 0xffff_ffff_ffff {
                0 | 0x2b99_2ddf_a232 => 0x5bd1_e995_4f1b,
                v => v,
            };
            put(&mut b, at, value)?;
        }
    }
    let entry = u32_at(&b, opt + 16)?;
    if !sections.iter().any(|s| s.execute && (s.start..s.end).contains(&entry)) {
        return bad("entry point outside code");
    }
    Ok(Image { bytes: b, entry, sections })
}
