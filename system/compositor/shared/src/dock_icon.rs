//! Live ARGB icon exchange on the Dock channel. The window owner keeps the
//! region alive until the next publication. Receivers take a private copy.
//! No path or launch command is transferred by an application.
use anyos_std::ipc;

pub const SET_ICON: u32 = 3;
pub const MAX_EDGE: u32 = 512;
const TAG: u32 = u32::from_le_bytes(*b"ICON");

fn size(w: u32, h: u32) -> Option<u32> {
    ((1..=MAX_EDGE).contains(&w) && (1..=MAX_EDGE).contains(&h)).then(|| (w * h + 3) * 4)
}

#[allow(dead_code)]
pub struct Published(u32);

impl Drop for Published {
    fn drop(&mut self) {
        ipc::shm_destroy(self.0);
    }
}

#[allow(dead_code)]
pub fn publish(w: u32, h: u32, argb_le: &[u8]) -> Option<Published> {
    let len = size(w, h)?;
    if argb_le.len() != len as usize - 12 {
        return None;
    }
    let shm = ipc::shm_create(len);
    if shm == 0 || shm == u32::MAX {
        return None;
    }
    let lease = Published(shm);
    let addr = ipc::shm_map(shm);
    if addr == 0 || addr == u32::MAX {
        return None;
    }
    // The shared pages are new and word aligned. X11 payloads need not be.
    unsafe {
        let header = addr as *mut u32;
        core::ptr::copy_nonoverlapping([TAG, w, h].as_ptr(), header, 3);
        core::ptr::copy_nonoverlapping(argb_le.as_ptr(), header.add(3).cast(), argb_le.len());
    }
    ipc::shm_unmap(shm);
    let chan = ipc::evt_chan_create("dock");
    ipc::evt_chan_emit(chan, &[SET_ICON, anyos_std::process::getpid(), shm, w, h]);
    Some(lease)
}

#[allow(dead_code)]
pub fn receive([_, tid, shm, w, h]: [u32; 5]) -> Option<alloc::vec::Vec<u32>> {
    let len = size(w, h)?;
    let addr = ipc::shm_map_transfer(shm, tid, len);
    if addr == 0 {
        return None;
    }
    // Copy before interpreting the header. All offsets and lengths depend
    // solely on the bounded event dimensions, never on a mutable SHM field.
    let mut copy = alloc::vec![0u32; (w * h) as usize];
    let mut header = [0u32; 3];
    unsafe {
        let ptr = addr as *const u32;
        core::ptr::copy_nonoverlapping(ptr, header.as_mut_ptr(), 3);
        core::ptr::copy_nonoverlapping(ptr.add(3), copy.as_mut_ptr(), copy.len());
    }
    ipc::shm_unmap(shm);
    (header == [TAG, w, h]).then_some(copy)
}
