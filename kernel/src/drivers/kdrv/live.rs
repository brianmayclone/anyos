//! Runtime activation of one managed package, independent of the boot scan.
//! Userspace supplies an ID and optionally a signed catalog, never a path,
//! code address or executable. Pin a private copy through verification and init.
use super::{catalog, hal, load_bytes, parse_driver_type, ExternalDriver, PROBE_COMPLETE};
use crate::drivers::{pci, pci_drivers};
use crate::fs::{
    file::{FileFlags, FileType},
    vfs,
};
use alloc::{boxed::Box, format, vec::Vec};
use core::sync::atomic::Ordering;
use release::digest::Sha256;

#[path = "../../../../bin/sysupdate/src/driver_index.rs"]
mod index;
#[path = "../../../../bin/sysupdate/src/release.rs"]
mod release;

const UNSUPPORTED: u32 = (-95i32) as u32;
const INVALID: u32 = (-22i32) as u32;
const REJECTED: u32 = (-13i32) as u32;
const BUSY: u32 = (-16i32) as u32;

fn read_file(path: &str, max: usize) -> Option<Vec<u8>> {
    let stat = vfs::lstat(path).ok()?;
    if stat.is_symlink
        || stat.file_type != FileType::Regular
        || stat.size == 0
        || stat.size > max as u64
    {
        return None;
    }
    let fd = vfs::open(path, FileFlags::READ_ONLY).ok()?;
    let result = (|| {
        let (kind, size, _, _) = vfs::fstat(fd).ok()?;
        if kind != FileType::Regular || size != stat.size {
            return None;
        }
        let mut data = Vec::new();
        data.try_reserve_exact(size as usize).ok()?;
        data.resize(size as usize, 0);
        let mut n = 0;
        while n < data.len() {
            let got = vfs::read(fd, &mut data[n..]).ok()?;
            if got == 0 || got > data.len() - n {
                return None;
            }
            n += got;
        }
        Some(data)
    })();
    let _ = vfs::close(fd);
    result
}

fn hex(bytes: [u8; 32]) -> [u8; 64] {
    let digits = b"0123456789abcdef";
    let mut out = [0; 64];
    for (pair, b) in out.chunks_exact_mut(2).zip(bytes) {
        pair[0] = digits[(b >> 4) as usize];
        pair[1] = digits[(b & 15) as usize];
    }
    out
}

fn authorized(id: (u16, u16), info: &[u8], data: &[u8], proof: Option<(&[u8], &[u8])>) -> bool {
    if let Some((bytes, sig)) = proof {
        if release::verify(bytes, sig).is_err() {
            return false;
        }
        let key = format!("{:04x}{:04x}", id.0, id.1);
        let Ok(Some(pkg)) = index::find(bytes, option_env!("ANYOS_VERSION").unwrap_or("dev"), &key)
        else {
            return false;
        };
        if pkg.info != info.len() || pkg.size != info.len() + data.len() {
            return false;
        }
        let mut digest = Sha256::new();
        digest.update(info);
        digest.update(data);
        return hex(digest.finalize()) == pkg.digest.as_bytes();
    }
    // Local installation requires the same system-owned paired hashes as
    // Device Manager. A signed request never falls back to local approval.
    let Some(list) = read_file("/System/Drivers/approved.sha256", 256 * 1024) else {
        return false;
    };
    let expected = [info, data]
        .map(|bytes| hex(release::digest::sha256(bytes)))
        .concat();
    list.split(|b| *b == b'\n').any(|entry| entry == expected)
}

pub(crate) fn activate(id: (u16, u16), proof: Option<(&[u8], &[u8])>) -> u32 {
    if !PROBE_COMPLETE.load(Ordering::Acquire) {
        return BUSY;
    }
    let path = format!(
        "/System/Drivers/system/managed-{:04x}-{:04x}.ddv",
        id.0, id.1
    );
    let Some(text) = read_file(&format!("{path}/Info.conf"), 16384) else {
        return INVALID;
    };
    let Some(info) = core::str::from_utf8(&text).ok().and_then(catalog::parse) else {
        return INVALID;
    };
    // Only drivers with a polled character-device contract can publish
    // immediately. Storage, network and GPU changes need subsystem handoff.
    let dtype = parse_driver_type(&info.driver_type_str);
    if dtype != hal::DriverType::Char || !info.live_target(id) {
        return UNSUPPORTED;
    }
    // 0.4.2786 shipped its three serial bundles before live=1 existed.
    let initial_uart = option_env!("ANYOS_VERSION") == Some("0.4.2786")
        && matches!(id, (0x1b36, 2..=4))
        && info.driver_type_str == "serial"
        && info.exec == "driver.kdrv";
    if !info.live.unwrap_or(initial_uart) {
        return UNSUPPORTED;
    }
    let Some(image) = read_file(
        &format!("{path}/{}", info.exec),
        index::MAX_PACKAGE - text.len(),
    ) else {
        return INVALID;
    };
    if !authorized(id, &text, &image, proof) {
        return REJECTED;
    }

    let mut active = 0;
    let mut matched = 0;
    for dev in pci::devices()
        .into_iter()
        .filter(|d| (d.vendor_id, d.device_id) == id)
    {
        matched += 1;
        if dev.class_code == 6
            || pci_drivers::PCI_DRIVER_TABLE
                .iter()
                .any(|e| pci_drivers::matches_pci(&e.match_rule, &dev))
        {
            continue;
        }
        let Some(claim) = hal::LiveClaim::acquire(&dev) else {
            continue;
        };
        if pci::pci_config_read32(dev.bus, dev.device, dev.function, 0)
            != (id.0 as u32 | ((id.1 as u32) << 16))
        {
            continue;
        }
        let mut private = Vec::new();
        if private.try_reserve_exact(image.len()).is_err() {
            continue;
        }
        private.extend_from_slice(&image);
        let Ok((exports, name_str)) = load_bytes(&path, &info, &dev, private) else {
            continue;
        };
        claim.publish(
            Box::new(ExternalDriver {
                name_str,
                dtype,
                exports,
            }),
            dev,
        );
        active += 1;
    }
    if matched == 0 {
        return (-19i32) as u32;
    }
    if active == matched {
        return 0;
    }
    if active != 0 {
        1
    } else {
        BUSY
    }
}
