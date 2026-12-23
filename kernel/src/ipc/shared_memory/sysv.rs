//! Linux System V segments share the native zeroed pages and fork bookkeeping.
//! Keys and permissions are private to the Linux user. Never expose a native
//! compositor region through shmat, or a Linux segment via native SHM IDs.
use super::*;

pub(super) struct Segment {
    pub(super) removed: bool,
    ns: u32,
    uid: u32,
    mode: u32,
    key: u32,
    bytes: usize,
    creator: u32,
    last: u32,
    attached: u64,
    detached: u64,
    changed: u64,
}

/// What IPC_STAT reports. Times are seconds since 1970, 0 for never.
pub(crate) struct Status {
    pub key: u32,
    pub uid: u32,
    pub mode: u32,
    pub bytes: usize,
    pub times: [u64; 3],
    pub creator: u32,
    pub last: u32,
    pub mappings: usize,
}

fn now() -> u64 {
    crate::time::wall_clock_unix_secs()
}

impl Segment {
    pub(super) fn can_map(&self, ns: u32, uid: u32, read_only: bool) -> bool {
        self.ns == ns && self.uid == uid && self.mode & 0o400 != 0 && (read_only || self.mode & 0o200 != 0)
    }
}

pub(crate) fn get(ns: u32, uid: u32, key: u32, bytes: usize, flags: u32) -> Result<u32, i32> {
    const LIMIT: usize = 64 * 1024 * 1024;
    let lookup = |regions: &[SharedRegion]| -> Result<Option<u32>, i32> {
        let mut total = 0;
        let mut count = 0;
        for r in regions {
            let Some(s) = &r.sysv else { continue };
            if s.ns == ns && key != 0 && !s.removed && s.key == key && s.uid == uid {
                if flags & 0o3000 == 0o3000 {
                    return Err(17);
                } // EEXIST
                if bytes > s.bytes {
                    return Err(22);
                }
                if flags & 0o600 & !s.mode != 0 {
                    return Err(13);
                }
                return Ok(Some(r.id));
            }
            total += r.size;
            count += 1;
        }
        if key != 0 && flags & 0o1000 == 0 {
            return Err(2);
        }
        if bytes == 0 || bytes > LIMIT {
            return Err(22);
        }
        if count >= 256 || bytes > LIMIT.saturating_sub(total) {
            return Err(28);
        }
        Ok(None)
    };
    if let Some(id) = lookup(&SHARED_REGIONS.lock())? {
        return Ok(id);
    }
    let pages = bytes.div_ceil(FRAME_SIZE);
    let backing = Arc::new(RegionPages(allocate_zeroed(pages).ok_or(12)?));
    let (creator, changed) = (crate::task::scheduler::linux_process_id(), now());
    let mut regions = SHARED_REGIONS.lock();
    // Two processes may have concurrently requested IPC_CREAT.
    if let Some(id) = lookup(&regions)? {
        return Ok(id);
    }
    let mut next = NEXT_REGION_ID.lock();
    let id = *next;
    *next += 1;
    regions.push(SharedRegion {
        id,
        physical_frames: backing,
        size: pages * FRAME_SIZE,
        owner_pd: None,
        owner_tid: 0,
        close_offset: None,
        sysv: Some(Segment {
            ns,
            uid,
            key,
            mode: flags & 0o777,
            bytes,
            removed: false,
            creator,
            last: 0,
            attached: 0,
            detached: 0,
            changed,
        }),
        mappings: Vec::new(),
    });
    Ok(id)
}

pub(crate) fn attach(ns: u32, uid: u32, id: u32, read_only: bool) -> Result<u64, i32> {
    {
        let regions = SHARED_REGIONS.lock();
        let seg = regions
            .iter()
            .find(|r| r.id == id)
            .and_then(|r| r.sysv.as_ref())
            .ok_or(22)?;
        if seg.ns != ns { return Err(22); }
        if !seg.can_map(ns, uid, read_only) {
            return Err(13);
        }
    }
    let addr = map_region(id, None, Some((ns, uid, read_only)));
    if addr == 0 {
        Err(12)
    } else {
        touch(id, |seg| seg.attached = now());
        Ok(addr)
    }
}

pub(crate) fn detach(addr: u64) -> bool {
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
        return false;
    };
    let id = SHARED_REGIONS
        .lock()
        .iter()
        .find(|r| r.sysv.is_some() && r.mappings.iter().any(|m| m.pd == pd && m.vaddr == addr))
        .map(|r| r.id);
    id.is_some_and(|id| {
        touch(id, |seg| seg.detached = now());
        unmap(id, Some((addr, u64::MAX)))
    })
}

/// Note the caller as the last one to attach or detach a segment.
fn touch(id: u32, change: impl FnOnce(&mut Segment)) {
    let pid = crate::task::scheduler::linux_process_id();
    let mut regions = SHARED_REGIONS.lock();
    if let Some(seg) = regions.iter_mut().find(|r| r.id == id).and_then(|r| r.sysv.as_mut()) {
        seg.last = pid;
        change(seg);
    }
}

pub(crate) fn status(ns: u32, uid: u32, id: u32) -> Result<Status, i32> {
    let regions = SHARED_REGIONS.lock();
    let region = regions.iter().find(|r| r.id == id).ok_or(22)?;
    let seg = region.sysv.as_ref().filter(|seg| seg.ns == ns).ok_or(22)?;
    if !seg.can_map(ns, uid, true) {
        return Err(13);
    }
    Ok(Status {
        key: seg.key,
        uid: seg.uid,
        mode: seg.mode | if seg.removed { 0o1000 } else { 0 }, // SHM_DEST
        bytes: seg.bytes,
        times: [seg.attached, seg.detached, seg.changed],
        creator: seg.creator,
        last: seg.last,
        mappings: region.mappings.len(),
    })
}

pub(crate) fn remove(ns: u32, uid: u32, id: u32) -> Result<(), i32> {
    let mut regions = SHARED_REGIONS.lock();
    let idx = regions.iter().position(|r| r.id == id).ok_or(22)?;
    let seg = regions[idx].sysv.as_mut().ok_or(22)?;
    if seg.ns != ns { return Err(22); }
    if seg.uid != uid {
        return Err(1);
    }
    seg.removed = true;
    let dead = take_unused(&mut regions, idx);
    drop(regions);
    drop(dead);
    Ok(())
}

/// Namespace destruction is equivalent to IPC_RMID. Existing mappings
/// survive until their last detach, including mappings inherited by fork.
pub(crate) fn release_namespace(ns: u32) {
    let mut retired = Vec::new();
    let mut regions = SHARED_REGIONS.lock();
    for index in (0..regions.len()).rev() {
        if let Some(seg) = regions[index].sysv.as_mut() {
            if seg.ns == ns {
                seg.removed = true;
                if let Some(region) = take_unused(&mut regions, index) {
                    retired.push(region);
                }
            }
        }
    }
    drop(regions);
    drop(retired);
}
