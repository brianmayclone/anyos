//! Tries a driver from outside during a visit of Remote Driver Assistance.
//!
//! The kernel itself checks the signature of the developer. It counts for one
//! file, one device, this kernel and this start of the visit. The driver is
//! never written to the disk, so nothing loads it again after a crash.
use super::{live, own, services, visit};
use crate::{
    crypto::{
        bignum::BigUint,
        rsa::{verify_pkcs1_v15, HashAlgorithm, RsaPublicKey},
        sha256::sha256,
    },
    drivers::pci,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

#[path = "../../../../drivers/module/permit.rs"]
mod permit;
pub(super) use permit::service;
use permit::{Permit, Purpose};

pub const KEY: usize = 384;
/// Its private half is on the developer's computer only.
const TRUSTED: &[u8; KEY] = include_bytes!("../../../../drivers/module/visit.modulus");
/// Length of the permission, the permission, its signature, the driver
pub const MOST: usize = 4 + permit::MOST + KEY + (8 << 20);
/// For the drivers of a visit to start and to go again.
const WAIT_MS: u32 = 10_000;
/// More devices than a notebook has.
const DRIVERS: usize = 32;

type At = (u8, u8, u8);

/// Made anew whenever a visit begins or goes on.
static NUMBER: Spinlock<[u8; 16]> = Spinlock::new([0; 16]);
/// Names of the drivers of this start and their devices, the newest last. Those
/// that work stay loaded while the next one is tried.
static TRIED: Spinlock<Vec<(String, At)>> = Spinlock::new(Vec::new());
/// Thread that loads one now.
static LOADING: AtomicU32 = AtomicU32::new(0);

pub(super) fn begins() {
    let mut number = [0; 16];
    crate::random::fill_random(&mut number);
    *NUMBER.lock() = number;
}

/// Whether it is still the visit with this number.
fn same(number: &[u8; 16]) -> bool {
    *number != [0; 16] && *NUMBER.lock() == *number
}

/// What a permission has to name: number of the visit, line break, kernel.
pub fn wanted() -> String {
    let number = *NUMBER.lock();
    let hex: String = number.iter().map(|b| format!("{b:02x}")).collect();
    format!("{hex}\n{}", crate::boot::SOURCE)
}

fn signed(text: &[u8], signature: &[u8]) -> bool {
    signature.len() == KEY && signature < &TRUSTED[..] && {
        let key = RsaPublicKey { n: BigUint::from_be_bytes(TRUSTED), e: BigUint::from_be_bytes(&[1, 0, 1]) };
        verify_pkcs1_v15(&key, signature, &sha256(text), HashAlgorithm::Sha256)
    }
}

/// Every reason against it, before anything is mapped.
fn check(data: &[u8], number: &[u8; 16], kernel: &str) -> Result<(Permit, usize), &'static str> {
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
    let Purpose::Visit { number: visit, kernel: built } = &permit.purpose else {
        return Err("the permission is not for a visit");
    };
    if visit != number || *number == [0; 16] {
        return Err("the permission is for another visit");
    }
    if kernel.is_empty() || built != kernel {
        return Err("the permission is for another kernel");
    }
    if permit.sum != sha256(file) {
        return Err("the permission is for another driver");
    }
    Ok((permit, data.len() - file.len()))
}

fn device(permit: &Permit) -> Result<(), &'static str> {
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

/// Only the program of the visit may ask. The start goes on in a thread.
pub fn load(data: &[u8]) -> Result<(), String> {
    if visit::state().is_none() {
        return Err("there is no visit".into());
    }
    // The program can be killed meanwhile, so it holds no lock.
    let before = LOADING.load(SeqCst);
    if loading() || LOADING.compare_exchange(before, scheduler::current_tid(), SeqCst, SeqCst).is_err() {
        return Err("another driver is being loaded".into());
    }
    let result = load_checked(data);
    LOADING.store(0, SeqCst);
    result
}
fn load_checked(data: &[u8]) -> Result<(), String> {
    let number = *NUMBER.lock();
    let (permit, file) = check(data, &number, crate::boot::SOURCE)?;
    let loaded: Vec<(String, At)> = tried().into_iter().filter(|(name, _)| live::outcome(name).is_some()).collect();
    // If the computer stops, it is clear which one it was.
    if loaded.iter().any(|(name, _)| live::outcome(name).is_some_and(|o| o.0 == "starting")) {
        return Err("another driver is still starting".into());
    }
    if loaded.iter().any(|(_, at)| *at == permit.at) {
        return Err("another driver is loaded for this device".into());
    }
    if loaded.len() >= DRIVERS {
        return Err("too many drivers are loaded".into());
    }
    let name = &permit.name;
    if !live::valid(name) || live::outcome(name).is_some() || own::known(name) {
        return Err("a driver of this computer has the same name".into());
    }
    device(&permit)?;
    {
        let mut visited = services::VISITED.lock();
        visited.retain(|v| v.0 != permit.at && loaded.iter().any(|(_, at)| *at == v.0));
        visited.push((permit.at, Default::default()));
    }
    {
        let mut tried = TRIED.lock();
        tried.retain(|(other, _)| other != name);
        if tried.len() >= DRIVERS * 2 {
            tried.retain(|(other, _)| loaded.iter().any(|(name, _)| name == other));
        }
        tried.push((name.clone(), permit.at));
    }
    // The firmware may have left it on. The driver switches it on when its memory is ready.
    pci::disable_bus_master(permit.at);
    // Nothing that is still in memory may be lost if it crashes.
    crate::fs::vfs::sync_all();
    let (bus, slot, function) = permit.at;
    crate::serial_println!("driver visit: tries {} for {:02x}:{:02x}.{}", name, bus, slot, function);
    // Saving took a while. From here on `leave` waits until it is loaded.
    if !same(&number) {
        return Err("the visit is over".into());
    }
    if live::link_and_start(name, &data[file..], live::Origin::Visit) == 0 {
        return Ok(());
    }
    let status = live::status_any(name).unwrap_or_default();
    Err(status.split_once('\n').map_or("", |s| s.1).into())
}

fn tried() -> Vec<(String, At)> {
    TRIED.lock().clone()
}
pub(super) fn device_of(name: &str) -> Option<At> {
    TRIED.lock().iter().find(|t| t.0 == name).map(|t| t.1)
}
pub(super) fn holds(at: At) -> bool {
    services::VISITED.lock().iter().any(|v| v.0 == at)
}
/// Name, state and details of every driver of this start, separated by tabs,
/// a line each.
pub fn status() -> String {
    let line = |(name, _): (String, At)| {
        let status = live::status_any(&name).unwrap_or_default();
        let (state, why) = status.split_once('\n').unwrap_or(("", ""));
        format!("{name}\t{state}\t{}\n", why.replace(['\n', '\t'], " "))
    };
    tried().into_iter().map(line).collect()
}
/// What one of them printed: milliseconds, tab, text.
pub fn printed(name: &str, room: usize) -> String {
    if tried().iter().any(|(n, _)| n == name) { own::printed(name, room) } else { String::new() }
}

/// Begins to unload one. False if it cannot go, `status` tells why later.
pub fn unload(name: &str) -> bool {
    tried().iter().any(|(n, _)| n == name) && live::unload_any(name) == 0
}

fn loading() -> bool {
    let thread = LOADING.load(SeqCst);
    thread != 0 && scheduler::thread_exists(thread)
}

/// The visit is over: every driver has to go, also one that is just being
/// loaded or starts. False if one is still there after a while.
pub(super) fn leave() -> bool {
    // First, so that `load` either sees it, or is seen here.
    *NUMBER.lock() = [0; 16];
    for _ in 0..WAIT_MS / 10 {
        if !loading() {
            let mut left: Vec<(String, &str)> = tried().into_iter().filter_map(|(name, _)| live::outcome(&name).map(|o| (name, o.0))).collect();
            if left.is_empty() {
                return true;
            }
            left.reverse();
            for (name, _) in left.iter().filter(|(_, state)| matches!(*state, "running" | "failed")) {
                live::unload_any(name);
            }
            if left.iter().all(|(_, state)| *state == "defective") {
                break;
            }
        }
        services::ak_sleep_us(10_000);
    }
    crate::serial_println!("driver visit: a driver stays, the computer has to restart");
    false
}

/// A driver is being loaded while the visit ends: whether the end waits for it,
/// and whether that driver would have been refused.
#[cfg(feature = "kunit")]
pub fn ends_while_loading() -> (bool, bool) {
    static LOADED: AtomicU32 = AtomicU32::new(0);
    extern "C" fn load() {
        LOADING.store(scheduler::current_tid(), SeqCst);
        services::ak_sleep_us(300_000);
        LOADED.store(1 + same(&[7; 16]) as u32, SeqCst);
        LOADING.store(0, SeqCst);
        scheduler::exit_current(0);
    }
    *NUMBER.lock() = [7; 16];
    LOADED.store(0, SeqCst);
    scheduler::spawn(load, 100, "visit-test");
    for _ in 0..200 {
        if loading() {
            break;
        }
        services::ak_sleep_us(10_000);
    }
    let left = leave();
    let loaded = LOADED.load(SeqCst);
    (left && loaded != 0, loaded == 1)
}

#[cfg(feature = "kunit")]
pub fn accepted(data: &[u8], number: &[u8; 16], kernel: &str) -> Result<(), &'static str> {
    check(data, number, kernel).map(|_| ())
}
#[cfg(feature = "kunit")]
pub fn lookup(name: &str) -> Option<u64> {
    services::lookup_visit(name)
}
