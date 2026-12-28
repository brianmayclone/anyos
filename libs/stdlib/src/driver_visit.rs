//! The session in which Remote Driver Assistance goes on after a restart
//! without a sign-in. See `docs/remote-driver-assistance.md`.
use crate::raw::{syscall3, SYS_DRIVER_VISIT};
use alloc::{string::String, vec, vec::Vec};

/// What the program can keep over restarts.
pub const MOST_DATA: usize = 4096;

fn call(op: u64, data: &[u8]) -> u32 {
    syscall3(SYS_DRIVER_VISIT, op, data.as_ptr() as u64, data.len() as u64)
}

/// Restarts that are left without a connection. None without a visit.
pub fn restarts() -> Option<u32> {
    call(0, &[]).checked_sub(1)
}

/// Needs `Action::DriverVisit` on this thread. The desktop signs out then.
pub fn begin(data: &[u8]) -> bool {
    call(1, data) == 1
}

/// Only in the session of the visit, like `keep` and `restart`.
pub fn data() -> Option<Vec<u8>> {
    let mut data = vec![0; MOST_DATA];
    let n = syscall3(SYS_DRIVER_VISIT, 2, data.as_mut_ptr() as u64, data.len() as u64) as usize;
    data.truncate(n);
    (n != 0 && n <= MOST_DATA).then_some(data)
}

pub fn keep(data: &[u8]) -> bool {
    call(3, data) == 1
}

/// Whether this version loads drivers during a visit, or only reads.
pub fn tries_drivers() -> bool {
    call(13, &[]) == 1
}

/// The developer is connected again, so restarts count anew.
pub fn connected() {
    call(12, &[]);
}

/// The next start is an ordinary one.
pub fn end() {
    call(4, &[]);
}

/// Returns only if the visit has no restarts left.
pub fn restart() {
    call(5, &[]);
}

fn text(op: u64, room: usize) -> String {
    let mut text = vec![0; room];
    let n = syscall3(SYS_DRIVER_VISIT, op, text.as_mut_ptr() as u64, room as u64) as usize;
    text.truncate(n.min(room));
    String::from_utf8_lossy(&text).into_owned()
}
/// What a permission for a driver has to name: number of the visit in
/// hexadecimal digits, line break, commit of the kernel. Only in the session of
/// the visit, like the others about drivers.
pub fn wanted() -> String {
    text(7, 256)
}
/// Try a driver that the developer signed. The kernel checks it. It starts
/// afterwards, see `drivers`.
pub fn try_driver(permit: &[u8], signature: &[u8], driver: &[u8]) -> Result<(), String> {
    signed(8, permit, signature, driver)
}
fn signed(op: u64, permit: &[u8], signature: &[u8], driver: &[u8]) -> Result<(), String> {
    let mut data = Vec::with_capacity(256 + permit.len() + signature.len() + driver.len());
    data.extend((permit.len() as u32).to_le_bytes());
    [permit, signature, driver].iter().for_each(|part| data.extend_from_slice(part));
    match syscall3(SYS_DRIVER_VISIT, op, data.as_mut_ptr() as u64, data.len() as u64) {
        u32::MAX => Ok(()),
        0 => Err("this version of anyOS tries no drivers".into()),
        n => Err(String::from_utf8_lossy(&data[..data.len().min(n as usize)]).into_owned()),
    }
}
/// Name, state and details of every driver of this start, separated by tabs,
/// a line each.
pub fn drivers() -> String {
    text(9, 16 << 10)
}
/// The last lines of one of them: milliseconds, tab, text.
pub fn printed(name: &str) -> String {
    let mut text = vec![0; 16 << 10];
    let n = name.len().min(64);
    text[..n].copy_from_slice(&name.as_bytes()[..n]);
    let n = syscall3(SYS_DRIVER_VISIT, 10, text.as_mut_ptr() as u64, text.len() as u64) as usize;
    text.truncate(n);
    String::from_utf8_lossy(&text).into_owned()
}
fn bytes(op: u64, asked: &[u8], room: usize) -> Option<Vec<u8>> {
    let mut data = vec![0; room];
    data[..asked.len()].copy_from_slice(asked);
    let n = syscall3(SYS_DRIVER_VISIT, op, data.as_mut_ptr() as u64, room as u64) as usize;
    data.truncate(n);
    (n != 0 && n <= room).then_some(data)
}
/// Configuration space of the PCI device at bus, slot and function.
pub fn config(at: [u8; 3]) -> Option<Vec<u8>> {
    bytes(14, &at, 256)
}
/// The n-th ACPI table with this signature.
pub fn table(name: [u8; 4], n: u8) -> Option<Vec<u8>> {
    let [a, b, c, d] = name;
    bytes(15, &[a, b, c, d, n], 1 << 20)
}
/// The next start tests this driver for graphics, once. False if this version
/// of anyOS does not contain it.
pub fn test_graphics(name: &str) -> bool {
    call(16, name.as_bytes()) == 1
}

/// What a permission to stay has to name: number of this computer in
/// hexadecimal digits, line break, version of the services. Empty if this version
/// of anyOS keeps no drivers.
pub fn computer() -> String {
    text(17, 64)
}
/// A driver that runs now may stay after the visit, once `decide` was called.
pub fn offer(permit: &[u8], signature: &[u8], driver: &[u8]) -> Result<(), String> {
    signed(18, permit, signature, driver)
}
/// Asks an administrator whether those that were offered may stay. Call it again
/// until it no longer answers `Waiting`.
pub fn ask() -> Answer {
    match syscall3(SYS_DRIVER_VISIT, 23, 0, 0) {
        1 => Answer::Waiting,
        2 => Answer::Allowed,
        _ => Answer::Denied,
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Answer {
    Waiting,
    Allowed,
    Denied,
}
/// Whether those that were offered stay. True only works once after `ask` was
/// allowed, and only for the drivers that it asked about.
pub fn decide(yes: bool) -> bool {
    syscall3(SYS_DRIVER_VISIT, 19, 0, yes as u64) == 1
}
/// The drivers that stayed: name, device, state and reason, separated by tabs, a
/// line each. Those that wait for `decide` have the state "offered". For all.
pub fn stayed() -> String {
    text(20, 16 << 10)
}
/// Only driverctl with `Action::RemoveDriver` for this name.
pub fn forget(name: &str) -> bool {
    call(21, name.as_bytes()) == 1
}
/// Load a blocked one again. Only driverctl with `Action::InstallDriver`.
pub fn retry(name: &str) -> bool {
    call(22, name.as_bytes()) == 1
}

/// Begins to unload one.
pub fn unload_driver(name: &str) -> bool {
    call(11, name.as_bytes()) == 1
}

/// Only for the desktop before a sign-in: the TID of the program.
pub fn start_program() -> Option<u32> {
    Some(call(6, &[])).filter(|&tid| tid != 0 && tid != u32::MAX)
}
