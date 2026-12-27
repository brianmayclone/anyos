//! AXE bootstrap loader. Only immutable system-package paths are eligible.
//! The Store and external package signing workflow are separate from this path.
use super::{inspect_linux_elf, lxe_resolve_rootfs_path, LinuxElfInfo, LinuxImage, AXE_ROOT};
use alloc::string::String;

#[cfg(target_arch = "aarch64")]
#[path = "android_arm64.rs"]
mod arm64;
#[cfg(target_arch = "aarch64")]
use self::arm64::LIB_PREFIX;
#[cfg(not(target_arch = "aarch64"))]
const LIB_PREFIX: &str = "lib/x86_64/lib";

pub(super) fn validate(file: &LinuxImage) -> Result<LinuxElfInfo, &'static str> {
    let h = file.prefix();
    #[cfg(target_arch = "aarch64")]
    arm64::validate_header(h)?;
    #[cfg(not(target_arch = "aarch64"))]
    if h.len() < 64 || h[4..7] != [2, 1, 1] || h[16..20] != [3, 0, 62, 0] {
        return Err("AXE: expected x86-64 PIE");
    }
    let info = inspect_linux_elf(file)?;
    if info.interp_path.is_some() || info.segments.is_empty() {
        return Err("AXE: external interpreter unsupported");
    }
    // Disjoint ordered pages ensure the common loader never has to union
    // write and execute permissions at a shared segment boundary.
    let mut previous = 0;
    for &(addr, size, _, flags) in &info.segments {
        let end = addr.checked_add(size).ok_or("AXE: bad segment size")?;
        if end > 256 << 20 || addr < previous || flags & 6 == 6 {
            return Err("AXE: invalid segment permissions or range");
        }
        previous = (end + 4095) & !4095;
    }
    Ok(info)
}

pub(super) fn library(
    name: &str,
    offset: u32,
    length: u32,
) -> Result<(LinuxImage, LinuxElfInfo, String), &'static str> {
    if name.is_empty()
        || name.len() > 120
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return Err("AXE: invalid package name");
    }
    let guest = alloc::format!("/system/app/{0}/{0}.apk", name);
    let path = alloc::format!("{}{}", AXE_ROOT, guest);
    if !crate::fs::vfs::tmpfs::native_path(&path)
        || lxe_resolve_rootfs_path(AXE_ROOT, &path)? != path
    {
        return Err("AXE: invalid package location");
    }
    let apk = LinuxImage::open(&path)?;
    // Treat offsets from the client as hints. Verify the local record chain
    // from byte zero before granting the loader a view of one stored member.
    let mut pos = 0u64;
    for _ in 0..4096 {
        let mut h = [0; 30];
        apk.read_exact(pos, &mut h)?;
        let word = |n: usize| u16::from_le_bytes([h[n], h[n + 1]]);
        let size = u32::from_le_bytes(h[18..22].try_into().unwrap());
        if h[..4] != *b"PK\x03\x04" || word(6) & 9 != 0 {
            break;
        }
        let count = word(26) as usize;
        let start = pos + 30 + count as u64 + word(28) as u64;
        if start > offset as u64 {
            break;
        }
        if start == offset as u64 {
            if word(8) != 0 || size != length || h[18..22] != h[22..26] || count > 256 {
                break;
            }
            let mut buf = [0u8; 256];
            apk.read_exact(pos + 30, &mut buf[..count])?;
            let member =
                core::str::from_utf8(&buf[..count]).map_err(|_| "AXE: invalid APK entry")?;
            let Some(stem) = member
                .strip_prefix(LIB_PREFIX)
                .and_then(|v| v.strip_suffix(".so"))
            else {
                break;
            };
            if stem.is_empty()
                || !stem
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            {
                break;
            }
            let file = apk.region(start, length as u64)?;
            let info = validate(&file)?;
            if info.segments[0].0 != 0 || info.segments[0].3 & 1 == 0 {
                break;
            }
            return Ok((file, info, alloc::format!("{}!/{}", guest, member)));
        }
        pos = start + size as u64;
    }
    Err("AXE: invalid stored native library")
}
