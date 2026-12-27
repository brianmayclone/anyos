//! A stick that is pulled out soon after a file was closed has the file, and a
//! stick that does not answer holds up nobody on another disk.
use super::extent_test::{on_test_volume, remount, until, MOUNT};
use super::*;
use crate::fs::exfat::links_test::{DISK, MEDIUM};
use crate::kunit::TestContext;
use crate::task::scheduler;
use alloc::{format, vec};

const OTHER: u32 = DISK as u32 - 1;
static FLUSHED: AtomicBool = AtomicBool::new(false);

fn content(at: usize) -> u8 {
    (at / 512 * 7 + at) as u8
}

fn pulled_out(name: &str) -> Result<(), String> {
    let fail = |e: FsError| format!("{name}: {e:?}");
    let path = format!("{MOUNT}/{name}");
    let data: Vec<u8> = (0..70_000).map(content).collect();
    let fd = open(&path, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY }).map_err(fail)?;
    write_back(fd, &data).map_err(fail)?;
    close(fd).map_err(fail)?;
    unplug::put_away();
    let image = MEDIUM.lock().stored.clone();
    remount(image).map_err(fail)?;
    let fd = open(&path, FileFlags::READ_ONLY).map_err(fail)?;
    let mut found = vec![0; data.len() + 1];
    let mut size = 0;
    while let Ok(n @ 1..) = super::read(fd, &mut found[size..]) { size += n; }
    close(fd).map_err(fail)?;
    if found[..size] != data[..] { return Err(format!("{name}: {size} bytes, or wrong ones")); }
    Ok(())
}

extern "C" fn flusher() {
    flush_hardware_for_disks(&[DISK]);
    FLUSHED.store(true, Ordering::Release);
    scheduler::exit_current(0);
}

fn beside_a_busy_disk() -> Result<(), String> {
    const PLACE: &str = "/Volumes/kunit-busy";
    let mut fs = ExFatFs::new(DISK as u32, 0).map_err(|e| format!("{e:?}"))?;
    fs.device_id = OTHER;
    let busy = Arc::new(ExFatFsDriver::new(fs));
    let guard = busy.lock_inner();
    let list = |add: bool| if let Some(state) = vfs_lock().as_mut() {
        state.mounted_exfat.retain(|(path, _)| path != PLACE);
        if add { state.mounted_exfat.push((String::from(PLACE), Arc::clone(&busy))); }
    };
    list(true);
    FLUSHED.store(false, Ordering::Release);
    scheduler::spawn_worker(flusher, 100, "kunit/unplug");
    let done = until(3000, || FLUSHED.load(Ordering::Acquire));
    list(false);
    drop(guard);
    until(3000, || FLUSHED.load(Ordering::Acquire));
    if done { Ok(()) } else { Err(String::from("a flush waits for another disk")) }
}

pub(crate) fn test(ctx: &mut TestContext) {
    let result = on_test_volume(|| {
        pulled_out("copied")?;
        // Without memory for large writes it takes many small ones.
        crate::fs::blockcache::NO_ROOM.store(true, Ordering::Release);
        let small = pulled_out("scarce");
        crate::fs::blockcache::NO_ROOM.store(false, Ordering::Release);
        small?;
        beside_a_busy_disk()
    });
    if let Some(Err(e)) = &result { crate::serial_println!("    {}", e); }
    ctx.expect_true(matches!(result, Some(Ok(()))), "closed files are on the stick, and no disk waits for another");
}
