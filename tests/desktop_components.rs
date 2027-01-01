//! Geometry, installer selection, motion and the update process protocol.
extern crate alloc;
extern crate self as anyos_std;
#[path = "../libs/stdlib/src/dock.rs"]
pub mod dock;
#[path = "../system/compositor/dock/src/progress.rs"]
mod progress;
#[path = "../system/compositor/dock/src/motion.rs"]
mod motion;
#[path = "../apps/installer/src/target.rs"]
mod installer;
#[path = "../system/compositor/login/src/motion.rs"]
mod login;
#[path = "../system/compositor/dock/src/raster.rs"]
mod raster;
#[path = "../system/compositor/settings/src/page_update/protocol.rs"]
mod update;
#[path = "../system/compositor/settings/src/page_update/activity.rs"]
mod update_activity;
#[path = "../system/compositor/dock/src/artwork.rs"]
mod artwork;
#[path = "../system/compositor/dock/src/identity.rs"]
mod identity;
#[path = "../system/compositor/dock/src/types.rs"]
mod types;
#[path = "../system/compositor/dock/src/replaced.rs"]
mod replaced;
#[path = "../system/compositor/dock/src/starting.rs"]
mod starting;
#[path = "../libs/libanyui/src/resample.rs"]
mod resample;
#[path = "../libs/libpeinfo/src/lib.rs"]
mod pe;
#[path = "../libs/libdesktop/src/program_start.rs"]
mod program_start;
#[path = "../system/compositor/dock/src/tracking.rs"]
mod tracking;
#[path = "../system/compositor/dock/src/grouping.rs"]
mod grouping;
#[path = "../system/compositor/dock/src/fan_layout.rs"]
mod fan_layout;
#[path = "../libs/libdesktop/src/label.rs"]
mod label;
#[path = "../system/compositor/dock/src/caption.rs"]
mod caption;
#[path = "../system/compositor/dock/src/launcher_layout.rs"]
mod launcher_layout;
#[path = "../libs/libdesktop/src/window_previews.rs"]
mod window_previews;
#[path = "../libs/libdesktop/src/wheel.rs"]
mod wheel;
/// One shared region per number, mapped below 4 GiB like in the guest.
pub mod ipc {
    use std::sync::Mutex;
    extern "C" {
        fn mmap(at: usize, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> usize;
    }
    static REGIONS: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
    pub static SENT: Mutex<Vec<[u32; 5]>> = Mutex::new(Vec::new());
    pub fn shm_create(size: u32) -> u32 {
        // Read, write; private, anonymous, 32 bit.
        let at = unsafe { mmap(0, size as usize, 3, 0x62, -1, 0) };
        assert!(at != usize::MAX && at >> 32 == 0);
        let mut all = REGIONS.lock().unwrap();
        all.push((at as u32, size));
        all.len() as u32
    }
    pub fn shm_map(shm: u32) -> u32 { REGIONS.lock().unwrap()[shm as usize - 1].0 }
    pub fn shm_map_transfer(shm: u32, owner: u32, bytes: u32) -> u32 {
        let (at, size) = REGIONS.lock().unwrap()[shm as usize - 1];
        if owner == crate::process::getpid() && size == bytes { at } else { 0 }
    }
    pub fn shm_unmap(_: u32) -> u32 { 0 }
    pub fn shm_destroy(_: u32) -> u32 { 0 }
    pub fn evt_chan_create(_: &str) -> u32 { 1 }
    pub fn evt_chan_emit(_: u32, event: &[u32; 5]) { SENT.lock().unwrap().push(*event) }
}
#[test]
fn the_dock_learns_what_was_started() {
    let lease = program_start::publish(42, "/System/bin/wxe", "\"/System/bin/wxe\" /ä b.exe").unwrap();
    let mut sent = ipc::SENT.lock().unwrap();
    let at = sent.iter().position(|e| e[0] == program_start::STARTED).unwrap();
    let event = sent.remove(at);
    drop(sent);
    let got = program_start::receive(event).unwrap();
    assert_eq!(got, (42, "/System/bin/wxe".into(), "\"/System/bin/wxe\" /ä b.exe".into()));
    assert!(program_start::receive([event[0], 78, event[2], event[3], 42]).is_none());
    assert!(program_start::receive([event[0], event[1], event[2], u32::MAX, 42]).is_none());
    assert!(program_start::publish(u32::MAX, "/a", "").is_none());
    drop(lease);
}

pub mod process {
    pub fn getpid() -> u32 { 77 }
}

#[test]
fn the_dock_receives_titles_and_pictures_in_the_order_it_asked() {
    use window_previews::{answer, Request};
    let request = Request::send(1, &[8, 5, 6], 40, 20).unwrap();
    assert!(request.poll().is_none());
    // Tests run side by side and share this list.
    let sent = {
        let mut all = ipc::SENT.lock().unwrap();
        let at = all.iter().position(|e| e[0] != program_start::STARTED).unwrap();
        all.remove(at)
    };
    let pixels = vec![0xff102030; 400 * 100];
    // A region of another size or owner stays untouched.
    answer([sent[0], 78, sent[2], sent[3], sent[4]], 5, |_| panic!());
    answer([sent[0], sent[1], sent[2], sent[3], sent[4] + 1], 5, |_| panic!());
    assert!(request.poll().is_none());
    answer(sent, 5, |tid| match tid {
        8 => Some(("Größe", 400, 100, &pixels)),
        5 => Some(("no pixels", 400, 100, &[])),
        _ => None,
    });
    let (got, front) = request.poll().unwrap();
    assert_eq!(front, 5);
    assert_eq!(got.len(), 3);
    assert_eq!((got[0].title.as_str(), got[0].width, got[0].height), ("Größe", 40, 10));
    assert!(got[0].pixels.len() == 400 && got[0].pixels.iter().all(|p| *p == 0xff102030));
    assert_eq!((got[1].title.as_str(), got[1].width), ("no pixels", 0));
    assert!(got[2].title.is_empty() && got[2].pixels.is_empty());
}

use libpixel::sampling;

#[test]
fn dock_entries_follow_programs_that_were_replaced() {
    let item = |name: &str| types::DockItem {
        name: name.into(),
        bin_path: format!("/Applications/{name}.app"),
        icon: None,
        icon_hires: None,
        running: false,
        tid: 0,
        others: Vec::new(),
        pinned: true,
        start: None,
        bounce: None,
        own_edge: 0,
    };
    let names = |items: &[types::DockItem]| items.iter().map(|i| (i.name.clone(), i.bin_path.clone())).collect::<Vec<_>>();
    // The successor may already be there. It takes the first place.
    let mut items = vec![item("VM Manager"), item("Surf"), item("AVM"), item("anyOS Code")];
    assert!(replaced::rename(&mut items));
    assert_eq!(names(&items), names(&[item("AVM"), item("Surf"), item("anyOS Studio")]));
    assert!(!replaced::rename(&mut items));
}
