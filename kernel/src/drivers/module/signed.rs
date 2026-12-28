//! Drivers with the signature of the developer: whether the kernel may load
//! one, and which device it finds. `trying` loads them during a visit, `stay`
//! after it.
use super::{live, services};
use crate::{
    crypto::{
        bignum::BigUint,
        rsa::{verify_pkcs1_v15, HashAlgorithm, RsaPublicKey},
        sha256::sha256,
    },
    drivers::pci,
};
use alloc::{string::String, vec::Vec};

#[path = "../../../../drivers/module/permit.rs"]
mod permit;
pub(super) use permit::{service, Permit, Purpose};
#[cfg(feature = "kept-drivers")]
pub(super) use permit::INTERFACE;

pub const KEY: usize = 384;
/// The private halves are on the developer's computer only. To change the key,
/// a version has both here, and a later one only the new one.
const TRUSTED: [&[u8; KEY]; 1] = [include_bytes!("../../../../drivers/module/visit.modulus")];
/// Checksums of drivers that were withdrawn, a line each. An update can bring it.
const REVOKED: &str = "/System/Drivers/revoked";
/// Length of the permission, the permission, its signature, the driver
pub const MOST: usize = 4 + permit::MOST + KEY + (8 << 20);

pub(super) type At = (u8, u8, u8);

fn signed(text: &[u8], signature: &[u8]) -> bool {
    TRUSTED.iter().any(|key| {
        signature.len() == KEY && signature < &key[..] && {
            let key = RsaPublicKey { n: BigUint::from_be_bytes(&key[..]), e: BigUint::from_be_bytes(&[1, 0, 1]) };
            verify_pkcs1_v15(&key, signature, &sha256(text), HashAlgorithm::Sha256)
        }
    })
}

/// The permission and where the driver begins, if the signature is valid and
/// counts for this file. For what it counts is for the caller to see.
pub(super) fn open(data: &[u8]) -> Result<(Permit, usize), &'static str> {
    let (length, rest) = data.split_first_chunk::<4>().ok_or("incomplete")?;
    let length = u32::from_le_bytes(*length) as usize;
    if length > permit::MOST || rest.len() <= length + KEY {
        return Err("incomplete");
    }
    let (text, rest) = rest.split_at(length);
    let (signature, file) = rest.split_at(KEY);
    if !signed(text, signature) {
        return Err("the signature is not valid");
    }
    let permit = Permit::parse(text).ok_or("the permission cannot be read")?;
    if permit.sum != sha256(file) {
        return Err("the permission is for another driver");
    }
    Ok((permit, data.len() - file.len()))
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| alloc::format!("{b:02x}")).collect()
}

/// Without the list nothing is withdrawn. One that cannot be read may have it.
pub(super) fn withdrawn(permit: &Permit) -> Result<(), &'static str> {
    use crate::fs::vfs::{read_file_to_vec, FsError};
    let list = match read_file_to_vec(REVOKED) {
        Ok(list) => list,
        Err(FsError::NotFound) => return Ok(()),
        Err(_) => return Err("the list of withdrawn drivers cannot be read"),
    };
    let sum = hex(&permit.sum);
    let there = list.split(|&b| b == b'\n').any(|line| line.trim_ascii().eq_ignore_ascii_case(sum.as_bytes()));
    if there { Err("the driver was withdrawn") } else { Ok(()) }
}

/// Whether the device is there and free.
pub(super) fn device(permit: &Permit) -> Result<(), &'static str> {
    let device = pci::devices().into_iter().find(|d| (d.bus, d.device, d.function) == permit.at);
    let device = device.filter(|d| (d.vendor_id, d.device_id) == (permit.vendor, permit.device)).ok_or("the device is not there")?;
    if !permit::device_class(device.class_code, device.subclass) {
        return Err("no driver may be tried for this kind of device");
    }
    if live::occupied(&device) {
        return Err("anyOS uses the device itself");
    }
    Ok(())
}

/// The loaded driver that has this device.
pub(super) fn user(at: At) -> Option<String> {
    let holders: Vec<String> = services::VISITED.lock().iter().filter(|v| v.at == at).map(|v| v.name.clone()).collect();
    holders.into_iter().find(|name| live::outcome(name).is_some())
}
pub(super) fn device_of(name: &str) -> Option<At> {
    services::VISITED.lock().iter().find(|v| v.name == name).map(|v| v.at)
}
pub(super) fn holds(at: At) -> bool {
    services::VISITED.lock().iter().any(|v| v.at == at)
}
/// From here on the driver with this name finds this device, and no other.
pub(super) fn grant(name: &str, at: At) {
    let names: Vec<String> = services::VISITED.lock().iter().map(|v| v.name.clone()).collect();
    let gone: Vec<String> = names.into_iter().filter(|n| live::outcome(n).is_none()).collect();
    {
        let mut visited = services::VISITED.lock();
        visited.retain(|v| v.at != at && v.name != name && !gone.contains(&v.name));
        visited.push(services::Visited { name: name.into(), at, bars: Default::default() });
    }
    // The firmware may have left it on. The driver switches it on when its memory is ready.
    pci::disable_bus_master(at);
}
