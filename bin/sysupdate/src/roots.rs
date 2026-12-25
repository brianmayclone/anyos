//! Keeps the list of trusted authorities current between releases. The list has
//! the same signature as a release, so nobody on the way can add one.

use crate::{release, Result};
use alloc::format;
use anyos_std::{fs, println, process, timezone};
use libtls::roots::{Roots, MAX_SIZE, PATH};

const SOURCE: &str = "https://github.com/brianmayclone/anyos/releases/latest/download/anyos-roots";
/// When the last check succeeded, in seconds since 1970.
const CHECKED: &str = "/System/etc/ssl/checked";
const INTERVAL: i64 = 20 * 3600;

/// Runs every hour and asks the server once a day.
pub fn update() -> Result<()> {
    if process::getuid() != 0 {
        return Err("admin");
    }
    let now = timezone::now_utc();
    let last = fs::read_to_string(CHECKED).ok().and_then(|text| text.trim().parse::<i64>().ok());
    if last.is_some_and(|last| (last..last + INTERVAL).contains(&now)) {
        return Ok(());
    }
    if !libhttp_client::init() {
        return Err("network");
    }
    let Some(data) = get("bin", MAX_SIZE)? else {
        println!("ROOTS NONE");
        return Ok(());
    };
    let signature = get("sig", release::KEY_BYTES)?.ok_or("signature")?;
    release::verify(&data, &signature)?;
    let new = Roots::parse(&data).ok_or("manifest")?;
    // Never go back to an older list, even if its signature is right.
    if new.date > libtls::roots().date {
        let temporary = format!("{PATH}.new");
        let _ = fs::mkdir("/System/etc/ssl");
        fs::write_bytes(&temporary, &data).map_err(|_| "storage")?;
        if fs::rename(&temporary, PATH) != 0 {
            let _ = fs::unlink(&temporary);
            return Err("storage");
        }
        println!("ROOTS UPDATED {} {}", new.date, new.len());
    } else {
        println!("ROOTS LATEST {}", libtls::roots().date);
    }
    let _ = fs::write_bytes(CHECKED, format!("{now}\n").as_bytes());
    Ok(())
}

/// None if this release has no list.
fn get(kind: &str, limit: usize) -> Result<Option<alloc::vec::Vec<u8>>> {
    let data = libhttp_client::get(&format!("{SOURCE}.{kind}"));
    match libhttp_client::last_status() {
        200 => data.filter(|data| data.len() <= limit).map(Some).ok_or("manifest"),
        404 => Ok(None),
        _ => Err("network"),
    }
}
