//! Tells the Dock which program was just started, before it has a window.
//! The sender keeps the region until the program ends or it needs the room.
use alloc::string::String;
use anyos_std::{ipc, process};

pub const STARTED: u32 = 8;
const MAX_BYTES: usize = 1024;

#[allow(dead_code)]
pub struct Published(u32);

impl Drop for Published {
    fn drop(&mut self) {
        ipc::shm_destroy(self.0);
    }
}

/// `args` is the command line of the program, with its own name in front.
#[allow(dead_code)]
pub fn publish(tid: u32, path: &str, args: &str) -> Option<Published> {
    let bytes = path.len() + 1 + args.len();
    if matches!(tid, 0 | u32::MAX) || path.is_empty() || bytes > MAX_BYTES {
        return None;
    }
    let shm = ipc::shm_create(bytes as u32);
    if matches!(shm, 0 | u32::MAX) {
        return None;
    }
    let lease = Published(shm);
    let addr = ipc::shm_map(shm);
    if matches!(addr, 0 | u32::MAX) {
        return None;
    }
    for (i, byte) in path.bytes().chain([0]).chain(args.bytes()).enumerate() {
        unsafe { (addr as *mut u8).add(i).write_volatile(byte) };
    }
    ipc::shm_unmap(shm);
    let dock = ipc::evt_chan_create("dock");
    ipc::evt_chan_emit(dock, &[STARTED, process::getpid(), shm, bytes as u32, tid]);
    Some(lease)
}

/// Thread, path and command line.
#[allow(dead_code)]
pub fn receive([_, owner, shm, bytes, tid]: [u32; 5]) -> Option<(u32, String, String)> {
    if tid == 0 || !(2..=MAX_BYTES as u32).contains(&bytes) {
        return None;
    }
    let addr = ipc::shm_map_transfer(shm, owner, bytes);
    if addr == 0 {
        return None;
    }
    let copy: alloc::vec::Vec<u8> = (0..bytes as usize)
        .map(|i| unsafe { (addr as *const u8).add(i).read_volatile() }).collect();
    ipc::shm_unmap(shm);
    let text = String::from_utf8(copy).ok()?;
    let (path, args) = text.split_once('\0')?;
    Some((tid, path.into(), args.into()))
}
