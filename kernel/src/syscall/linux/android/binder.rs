//! AXE Binder protocol v8. One context manager per effective uid, one
//! outstanding synchronous call and one mapped parcel per endpoint.
//! There is no global service registry shared with the Linux personality.
use super::*;
use crate::{
    fs::fd_table::{FdFlags, FdKind},
    sync::spinlock::Spinlock,
    task::scheduler,
};
use core::sync::atomic::{AtomicU32, Ordering};
use handlers::helpers::{copy_to_user_bytes, copy_user_bytes, is_user_range_writable};

pub(in crate::syscall::linux) const FD: u16 = 0x450;
const LIMIT: usize = 4096;
const BC_TRANSACTION: u32 = 0x40406300;
const BC_REPLY: u32 = 0x40406301;
const BR_TRANSACTION: u32 = 0x80407202;
const BR_REPLY: u32 = 0x80407203;
const BR_COMPLETE: u32 = 0x7206;
const BR_DEAD_REPLY: u32 = 0x7205;
const BR_DEAD_BINDER: u32 = 0x8008720f;
const BR_CLEAR_DONE: u32 = 0x80087210;
const BINDER_TYPE_FD: u32 = 0x66642a85;
type Result<T> = core::result::Result<T, i32>;

#[derive(Default)]
struct Endpoint {
    id: u32,
    refs: u32,
    pid: u32,
    uid: u32,
    manager: bool,
    nonblock: bool,
    mapping: u64,
    length: u64,
    occupied: bool,
    looper: bool,
    incoming: Option<Parcel>,
    reply_to: Option<(u32, bool)>,
    waiting: Option<u32>,
    complete: bool,
    dead_reply: bool,
    watch: Option<(u32, u64)>,
    death: Option<u64>,
    delivered_death: Option<u64>,
    cleared: Option<u64>,
}
struct Parcel {
    source: u32,
    header: [u8; 64],
    data: Vec<u8>,
    file: Option<(usize, u32)>,
    reply: bool,
}
impl Drop for Parcel {
    fn drop(&mut self) {
        if let Some((_, id)) = self.file {
            crate::fs::vfs::decref(id);
        }
    }
}
static TABLE: Spinlock<Vec<Endpoint>> = Spinlock::new(Vec::new());
static NEXT: AtomicU32 = AtomicU32::new(1);

fn endpoint(table: &mut [Endpoint], id: u32) -> Result<&mut Endpoint> {
    table.iter_mut().find(|p| p.id == id).ok_or(EBADF)
}
pub(in crate::syscall::linux) fn retain(id: u32) -> bool {
    let mut table = TABLE.lock();
    let Ok(ep) = endpoint(&mut table, id) else {
        return false;
    };
    let Some(refs) = ep.refs.checked_add(1) else {
        return false;
    };
    ep.refs = refs;
    true
}
pub(in crate::syscall::linux) fn release(id: u32) {
    let mut table = TABLE.lock();
    let Some(i) = table.iter().position(|p| p.id == id) else {
        return;
    };
    table[i].refs -= 1;
    if table[i].refs != 0 {
        return;
    }
    let closed = table.swap_remove(i);
    for p in table.iter_mut() {
        if p.waiting == Some(id) {
            p.waiting = None;
            p.dead_reply = true;
        }
        if let Some((target, cookie)) = p.watch {
            if target == id {
                p.watch = None;
                p.death = Some(cookie);
            }
        }
    }
    drop(table);
    // Drop queued file references outside the Binder lock.
    drop(closed);
}

pub(super) fn open(flags: u64) -> Result<u64> {
    let cloexec = flags & 0o2000000 != 0;
    let nonblock = flags & 0o4000 != 0;
    if flags & !(0o2000000 | 0o4000 | 0o400000 | 0o100000) != 2 {
        return Err(EACCES);
    }
    let id = NEXT
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |x| x.checked_add(1))
        .map_err(|_| EMFILE)?;
    let pid = scheduler::linux_process_id();
    let uid = current_linux_id(true);
    {
        let mut table = TABLE.lock();
        if table.len() >= 64 {
            return Err(EMFILE);
        }
        table.try_reserve(1).map_err(|_| ENOMEM)?;
        table.push(Endpoint {
            id,
            refs: 1,
            pid,
            uid,
            nonblock,
            ..Endpoint::default()
        });
    }
    let kind = FdKind::LinuxProc {
        file: FD,
        pid: id,
        position: 0,
        mount: 0,
    };
    if let Some(fd) = scheduler::current_fd_alloc_flags(kind, FdFlags { cloexec, nonblock }) {
        return Ok(fd as u64);
    }
    release(id);
    Err(EMFILE)
}

fn descriptor(fd: u64) -> Option<u32> {
    if fd > u32::MAX as u64 {
        return None;
    }
    match scheduler::current_fd_get(fd as u32)?.kind {
        FdKind::LinuxProc { file: FD, pid, .. } => Some(pid),
        _ => None,
    }
}
pub(super) fn dispatch(r: &SyscallRegs) -> Option<Result<u64>> {
    match r.rax {
        LINUX_SYS_IOCTL => Some(ioctl(descriptor(r.rdi)?, r.rsi, r.rdx)),
        LINUX_SYS_FCNTL if r.rsi == 3 => {
            let _ = descriptor(r.rdi)?;
            Some(Ok(
                if scheduler::current_fd_get(r.rdi as u32)?.flags.nonblock {
                    0o4002
                } else {
                    2
                },
            ))
        }
        LINUX_SYS_MMAP if r.r10 & LINUX_MAP_ANONYMOUS == 0 && r.r10 & LINUX_MAP_FIXED == 0 => {
            Some(map(descriptor(r.r8)?, r))
        }
        LINUX_SYS_MREMAP | LINUX_SYS_MPROTECT | LINUX_SYS_MUNMAP | LINUX_SYS_MADVISE | LINUX_SYS_MMAP
            if r.rax != LINUX_SYS_MMAP || r.r10 & LINUX_MAP_FIXED != 0 =>
        {
            let pid = scheduler::linux_process_id();
            let mut table = TABLE.lock();
            for p in table.iter_mut().filter(|p| p.pid == pid && p.mapping != 0) {
                let overlaps = |start: u64, len: u64| {
                    start < p.mapping + p.length && start.saturating_add(len) > p.mapping
                };
                if overlaps(r.rdi, r.rsi) || (r.rax == LINUX_SYS_MREMAP && r.r10 & 2 != 0 && overlaps(r.r8, r.rdx)) {
                    if r.rax == LINUX_SYS_MUNMAP && r.rdi == p.mapping && r.rsi == p.length {
                        p.mapping = 0;
                        p.length = 0;
                        p.occupied = false;
                    } else {
                        return Some(Err(EACCES));
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn map(id: u32, r: &SyscallRegs) -> Result<u64> {
    // Binder uses a private, read-only user mapping. The kernel fills a
    // slot only in the receiving process, never by trusting a remote pointer.
    if r.rdi != 0
        || !(4096..=4 * 1024 * 1024).contains(&r.rsi)
        || r.rsi % 4096 != 0
        || r.rdx != LINUX_PROT_READ
        || r.r10 & !0x4000 != LINUX_MAP_PRIVATE
        || r.r9 != 0
    {
        return Err(EINVAL);
    }
    if endpoint(&mut TABLE.lock(), id)?.mapping != 0 {
        return Err(EBUSY);
    }
    let addr = linux_mmap(
        0,
        r.rsi,
        LINUX_PROT_READ,
        LINUX_MAP_PRIVATE | LINUX_MAP_ANONYMOUS,
        u32::MAX,
        0,
    );
    if linux_is_err(addr) {
        return Ok(addr);
    }
    {
        let mut table = TABLE.lock();
        if let Ok(ep) = endpoint(&mut table, id) {
            if ep.mapping == 0 {
                ep.mapping = addr;
                ep.length = r.rsi;
                return Ok(addr);
            }
        }
    }
    linux_munmap(addr, r.rsi);
    Err(EBUSY)
}
fn get32(d: &[u8], p: usize) -> u32 {
    u32::from_le_bytes(d[p..p + 4].try_into().unwrap())
}
fn get64(d: &[u8], p: usize) -> u64 {
    u64::from_le_bytes(d[p..p + 8].try_into().unwrap())
}
fn put64(d: &mut [u8], p: usize, x: u64) {
    d[p..p + 8].copy_from_slice(&x.to_le_bytes());
}
fn put32(d: &mut [u8], p: usize, x: u32) {
    d[p..p + 4].copy_from_slice(&x.to_le_bytes());
}
fn output(ptr: u64, data: &[u8]) -> Result<()> {
    if copy_to_user_bytes(ptr, data, LIMIT) {
        Ok(())
    } else {
        Err(EFAULT)
    }
}

fn ioctl(id: u32, request: u64, ptr: u64) -> Result<u64> {
    match request {
        0xc0046209 => output(ptr, &8u32.to_le_bytes())?,
        0x40046207 => {
            let uid = current_linux_id(true);
            let mut table = TABLE.lock();
            if table.iter().any(|p| p.manager && p.uid == uid) {
                return Err(EBUSY);
            }
            endpoint(&mut table, id)?.manager = true;
        }
        0xc0306201 => exchange(id, ptr)?,
        _ => return Err(ENOTTY),
    }
    Ok(0)
}

fn exchange(id: u32, ptr: u64) -> Result<()> {
    let mut wr = copy_user_bytes(ptr, 48, 48).ok_or(EFAULT)?;
    if !is_user_range_writable(ptr, 48) {
        return Err(EFAULT);
    }
    let (size, mut used, src) = (get64(&wr, 0), get64(&wr, 8), get64(&wr, 16));
    let (capacity, read, dst) = (get64(&wr, 24), get64(&wr, 32), get64(&wr, 40));
    if size > LIMIT as u64 || used > size || read != 0 || capacity > 65536 {
        return Err(EINVAL);
    }
    if size != 0 {
        let data = copy_user_bytes(src, size as usize, LIMIT).ok_or(EFAULT)?;
        while used < size {
            let d = &data[used as usize..];
            if d.len() < 4 {
                return Err(EINVAL);
            }
            let cmd = get32(d, 0);
            let n = 4 + ((cmd >> 16) & 0x3fff) as usize;
            if d.len() < n {
                return Err(EINVAL);
            }
            command(id, cmd, &d[4..n])?;
            used += n as u64;
            put64(&mut wr, 8, used);
            output(ptr, &wr)?;
        }
    }
    if capacity != 0 {
        let count = receive(id, dst, capacity as usize)?;
        put64(&mut wr, 32, count as u64);
        output(ptr, &wr)?;
    }
    Ok(())
}

fn command(id: u32, cmd: u32, data: &[u8]) -> Result<()> {
    if matches!(cmd, BC_TRANSACTION | BC_REPLY) {
        return send(id, cmd == BC_REPLY, data);
    }
    let mut table = TABLE.lock();
    let p = endpoint(&mut table, id)?;
    match cmd {
        0x630c if !p.looper => p.looper = true,
        0x630d if p.looper => p.looper = false,
        0x40086303 if p.occupied && get64(data, 0) == p.mapping => p.occupied = false,
        0x400c630e
            if get32(data, 0) == 0
                && p.watch.is_none()
                && p.death.is_none()
                && p.delivered_death.is_none() =>
        {
            let uid = p.uid;
            let target = table
                .iter()
                .find(|e| e.uid == uid && e.manager && e.id != id)
                .ok_or(ESRCH)?
                .id;
            endpoint(&mut table, id)?.watch = Some((target, get64(data, 4)));
        }
        0x400c630f
            if get32(data, 0) == 0
                && p.watch.is_some_and(|(_, cookie)| cookie == get64(data, 4)) =>
        {
            p.watch = None;
            p.cleared = Some(get64(data, 4));
        }
        0x40086310 if p.delivered_death == Some(get64(data, 0)) => p.delivered_death = None,
        _ => return Err(EINVAL),
    }
    Ok(())
}

fn send(id: u32, reply: bool, header: &[u8]) -> Result<()> {
    let size = get64(header, 32) as usize;
    let offsets = get64(header, 40);
    let flags = get32(header, 20);
    if get64(header, 0) != 0 || size > LIMIT - 8 || flags & !0x19 != 0 || reply && flags & 1 != 0 {
        return Err(EINVAL);
    }
    let data = if size == 0 {
        Vec::new()
    } else {
        copy_user_bytes(get64(header, 48), size, LIMIT).ok_or(EFAULT)?
    };
    let mut parcel = Parcel {
        source: id,
        header: header.try_into().unwrap(),
        data,
        file: None,
        reply,
    };
    if offsets != 0 {
        if offsets != 8 {
            return Err(EOPNOTSUPP);
        }
        let ptr = copy_user_bytes(get64(header, 56), 8, 8).ok_or(EFAULT)?;
        let offset = get64(&ptr, 0) as usize;
        if offset % 8 != 0
            || offset.saturating_add(24) > size
            || get32(&parcel.data, offset) != BINDER_TYPE_FD
        {
            return Err(EINVAL);
        }
        let fd = get32(&parcel.data, offset + 8);
        if !runtime_fd(fd as u64) {
            return Err(EACCES);
        }
        let kind = scheduler::current_fd_get(fd).ok_or(EBADF)?.kind;
        let FdKind::File { global_id } = kind else {
            return Err(EBADF);
        };
        if !scheduler::try_retain_fd_kind(kind) {
            return Err(EBADF);
        }
        parcel.file = Some((offset, global_id));
        if crate::fs::vfs::tmpfs::get(global_id).is_some()
            || scheduler::current_fd_get(fd).is_none_or(|f| f.kind != kind)
        {
            return Err(EBADF);
        }
    }
    let pid = scheduler::linux_pid_visible(scheduler::linux_process_id());
    let uid = current_linux_id(true);
    put32(
        &mut parcel.header,
        24,
        if reply || flags & 1 != 0 { 0 } else { pid },
    );
    put32(&mut parcel.header, 28, uid);
    put64(&mut parcel.header, 8, 0);
    let mut table = TABLE.lock();
    let from = endpoint(&mut table, id)?;
    if from.complete || (!reply && from.waiting.is_some()) {
        return Err(EBUSY);
    }
    let target = if reply {
        let (target, accept) = from.reply_to.ok_or(EINVAL)?;
        if !accept && offsets != 0 {
            return Err(EACCES);
        }
        target
    } else {
        let Some(manager) = table
            .iter()
            .find(|e| e.manager && e.uid == uid && e.id != id)
        else {
            endpoint(&mut table, id)?.dead_reply = true;
            return Ok(());
        };
        manager.id
    };
    let Some(to) = table.iter_mut().find(|p| p.id == target) else {
        let from = endpoint(&mut table, id)?;
        from.dead_reply = true;
        from.reply_to = None;
        return Ok(());
    };
    if to.incoming.is_some() || !reply && to.reply_to.is_some() {
        return Err(EAGAIN);
    }
    if reply {
        if to.waiting != Some(id) {
            return Err(EINVAL);
        }
        to.waiting = None;
    }
    to.incoming = Some(parcel);
    let from = endpoint(&mut table, id)?;
    from.complete = true;
    if reply {
        from.reply_to = None
    } else if flags & 1 == 0 {
        from.waiting = Some(target)
    }
    Ok(())
}

fn receive(id: u32, dst: u64, capacity: usize) -> Result<usize> {
    if capacity < 4 {
        return Err(EINVAL);
    }
    if !is_user_range_writable(dst, capacity.min(68) as u64) {
        return Err(EFAULT);
    }
    let (mut parcel, base) = loop {
        let mut table = TABLE.lock();
        let ep = endpoint(&mut table, id)?;
        let mut record = [0; 12];
        let event = if ep.complete {
            ep.complete = false;
            Some((BR_COMPLETE, None))
        } else if ep.dead_reply {
            ep.dead_reply = false;
            Some((BR_DEAD_REPLY, None))
        } else if let Some(cookie) = ep.death {
            if capacity < 12 {
                return Err(EINVAL);
            }
            ep.death = None;
            ep.delivered_death = Some(cookie);
            Some((BR_DEAD_BINDER, Some(cookie)))
        } else if let Some(cookie) = ep.cleared {
            if capacity < 12 {
                return Err(EINVAL);
            }
            ep.cleared = None;
            Some((BR_CLEAR_DONE, Some(cookie)))
        } else {
            None
        };
        if let Some((cmd, cookie)) = event {
            drop(table);
            put32(&mut record, 0, cmd);
            let n = if let Some(value) = cookie {
                put64(&mut record, 4, value);
                12
            } else {
                4
            };
            output(dst, &record[..n])?;
            return Ok(n);
        }
        if ep.incoming.is_some() {
            if capacity < 68 || ep.mapping == 0 {
                return Err(EINVAL);
            }
            if ep.occupied {
                return Err(EBUSY);
            }
            let parcel = ep.incoming.take().unwrap();
            ep.occupied = true;
            if !parcel.reply && get32(&parcel.header, 20) & 1 == 0 {
                ep.reply_to = Some((parcel.source, get32(&parcel.header, 20) & 0x10 != 0));
            }
            break (parcel, ep.mapping);
        }
        if ep.nonblock {
            return Err(EAGAIN);
        }
        drop(table);
        if scheduler::current_has_pending_signal() {
            return Err(EINTR);
        }
        handlers::sys_sleep(1);
    };
    let mut installed = None;
    let result = (|| {
        let end = (parcel.data.len() + 7) & !7;
        parcel.data.resize(end, 0);
        put64(&mut parcel.header, 48, base);
        put64(&mut parcel.header, 56, base + end as u64);
        if let Some((offset, global_id)) = parcel.file {
            let kind = FdKind::File { global_id };
            let fd = scheduler::current_fd_alloc_flags(
                kind,
                FdFlags {
                    cloexec: true,
                    nonblock: false,
                },
            )
            .ok_or(EMFILE)?;
            installed = Some((fd, kind));
            parcel.file = None;
            put64(&mut parcel.data, offset + 8, fd as u64);
            parcel
                .data
                .extend_from_slice(&(offset as u64).to_le_bytes());
        }
        if !parcel.data.is_empty() {
            if linux_mprotect(base, 4096, 3) != 0 {
                return Err(EFAULT);
            }
            let copied = output(base, &parcel.data);
            if linux_mprotect(base, 4096, 1) != 0 {
                return Err(EFAULT);
            }
            copied?;
        }
        let mut record = [0; 68];
        put32(
            &mut record,
            0,
            if parcel.reply {
                BR_REPLY
            } else {
                BR_TRANSACTION
            },
        );
        record[4..].copy_from_slice(&parcel.header);
        output(dst, &record)?;
        Ok(68)
    })();
    if result.is_err() {
        if let Some((fd, kind)) = installed {
            if scheduler::current_fd_close_if(fd, kind) {
                procfd_decref_kind(kind);
            }
        }
        let mut table = TABLE.lock();
        let ep = endpoint(&mut table, id)?;
        ep.occupied = false;
        ep.reply_to = None;
        if let Ok(from) = endpoint(&mut table, parcel.source) {
            if from.waiting == Some(id) {
                from.waiting = None;
                from.dead_reply = true;
            }
        }
    }
    result
}
