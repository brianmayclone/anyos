//! Linux AF_UNIX SOCK_SEQPACKET and SOCK_STREAM ancillary data. Take references
//! before publishing a packet. Unread or truncated rights are released
//! outside the pipe lock. An FD number in the sender is never reused as a
//! receiver FD number.
use super::*;
use crate::{fs::fd_table::FdEntry, task::scheduler};
use alloc::boxed::Box;

const MAX_FDS: usize = 32;
const MAX_CTRL: usize = 32 + 16 + 4 * MAX_FDS;
const MSG_CMSG_CLOEXEC: u64 = 0x40000000;
const MSG_CTRUNC: u32 = 8;
const MSG_TRUNC: u32 = 32;

pub(crate) struct Rights(Vec<FdEntry>, Vec<u32>);

impl Drop for Rights {
    fn drop(&mut self) {
        for entry in self.0.drain(..) {
            procfd_decref_kind(entry.kind);
        }
    }
}

impl Rights {
    /// Pipes referenced by queued socket descriptors.
    pub(crate) fn dependencies(&self) -> &[u32] {
        &self.1
    }

    fn add(&mut self, fd: u32) -> Result<(), i32> {
        if self.0.len() >= MAX_FDS {
            return Err(EINVAL);
        }
        let entry = scheduler::current_fd_get(fd).ok_or(EBADF)?;
        match entry.kind {
            FdKind::File { global_id } => {
                if !crate::fs::vfs::try_incref(global_id) {
                    return Err(EBADF);
                }
            }
            FdKind::LinuxSocket { socket_id } => {
                let idx = socket_index(socket_id).ok_or(EBADF)?;
                let mut sockets = LINUX_SOCKETS.lock();
                let target = &mut sockets[idx];
                if !target.in_use {
                    return Err(EBADF);
                }
                match target.state {
                    LinuxSocketState::UnixPair { rx, tx: peer, .. } => {
                        self.1.extend_from_slice(&[rx, peer]);
                    }
                    LinuxSocketState::UnixDatagram(own) => {
                        self.1.extend([own.rx, own.tx].into_iter().filter(|&id| id != 0));
                    }
                    _ => return Err(EOPNOTSUPP),
                }
                target.refs = target.refs.checked_add(1).ok_or(ENOMEM)?;
            }
            // Native terminal slaves carry a PTY id across dup and fork.
            // Their master owns the lifetime. Tty, by contrast, would
            // redirect I/O to the receiver's own pipes.
            FdKind::PtySlave { pty_id } => {
                if crate::ipc::pty::get_termios(pty_id).is_none() {
                    return Err(EBADF);
                }
            }
            FdKind::UnixPty { end } => {
                if !end.incref() { return Err(EBADF); }
            }
            FdKind::PipeRead { pipe_id } => anon_pipe::incref_read(pipe_id),
            FdKind::PipeWrite { pipe_id } => anon_pipe::incref_write(pipe_id),
            FdKind::PipeReadWrite { pipe_id } => anon_pipe::incref_duplex(pipe_id),
            FdKind::LinuxEvent { id } => event_incref(id),
            // Buffers and fences of graphics cards, and the open card itself.
            #[cfg(target_arch = "x86_64")]
            FdKind::LinuxProc { file: MODULE_FD, pid: id, .. } => {
                if !crate::drivers::module::device::retain(id) { return Err(EBADF); }
            }
            FdKind::LinuxProc {
                // Only exact, read-only nodes. A broker can pass a renderer
                // its memory statistics without opening any proc directory.
                file: LINUX_DEV_URANDOM | LINUX_PROC_PID_STATM | LINUX_PROC_PID_STATUS,
                ..
            } => (),
            _ => return Err(EOPNOTSUPP),
        }
        // Never nest the sleeping VFS mutex under the process FD spinlock.
        // If a concurrent close won, drop our pin and fail this whole send.
        self.0.push(entry);
        if !scheduler::current_fd_get(fd).is_some_and(|e| e.kind == entry.kind) {
            return Err(EBADF);
        }
        Ok(())
    }
}

pub(super) fn vectors(msg: &Message, sending: bool, packet: bool, mut left: usize) -> Result<Vec<(u64, usize)>, i32> {
    let mut result = Vec::new();
    for index in 0..msg.count {
        let (start, len) = msg.vector(index)?;
        let len = len as usize;
        if len == 0 {
            continue;
        }
        if len > left && sending && packet {
            return Err(90);
        }
        let size = len.min(left);
        if !handlers::helpers::is_user_range_accessible(start, size as u64) {
            return Err(EFAULT);
        }
        result.push((start, size));
        left -= size;
        if left == 0 && !(sending && packet) {
            break;
        }
    }
    Ok(result)
}

fn read_control(msg: &Message, claim: &mut Option<[u32; 3]>) -> Result<Option<Box<Rights>>, i32> {
    let p = msg.control;
    let n = msg.capacity;
    let header = msg.header_len();
    if n == 0 {
        return Ok(None);
    }
    if n < header || n > MAX_CTRL {
        return Err(EINVAL);
    }
    let bytes = handlers::helpers::copy_user_bytes(p, n, MAX_CTRL).ok_or(EFAULT)?;
    let mut rights = Box::new(Rights(Vec::new(), Vec::new()));
    let mut pos = 0;
    while pos + header <= n {
        let ctl = &bytes[pos..];
        let (size, level, kind) = msg.read_cmsg(ctl)?;
        if size < header || size > ctl.len() || size % 4 != 0 {
            return Err(EINVAL);
        }
        if level != SOL_SOCKET as u32 {
            return Err(EOPNOTSUPP);
        }
        let payload = &ctl[header..size];
        match kind {
            1 => { // SCM_RIGHTS
                for word in payload.chunks_exact(4) {
                    rights.add(u32::from_ne_bytes(word.try_into().unwrap()))?;
                }
            }
            2 => { // SCM_CREDENTIALS: three 32-bit fields on both ABIs.
                if payload.len() != 12 || claim.is_some() {
                    return Err(EINVAL);
                }
                *claim = Some(core::array::from_fn(|i| {
                    u32::from_ne_bytes(payload[i * 4..i * 4 + 4].try_into().unwrap())
                }));
            }
            _ => return Err(EOPNOTSUPP),
        }
        pos += msg.aligned(size);
    }
    // A list without descriptors is allowed and means nothing. Android's
    // LocalSocket adds one to every write.
    if claim.is_none() && rights.0.is_empty() {
        return Ok(None);
    }
    // Keep an empty rights record for credentials-only stream sends. It
    // associates the sender with the first byte at the correct pipe offset.
    Ok(Some(rights))
}

pub(super) fn send(
    fd: u32,
    tx: u32,
    msg: &Message,
    flags: u64,
    packet: bool,
    from: Option<alloc::sync::Arc<[u8]>>,
) -> Result<u64, i32> {
    let mut data = Vec::new();
    let capacity = if packet {
        anon_pipe::UNIX_PACKET_MAX
    } else {
        anon_pipe::capacity(tx).map_or(anon_pipe::PIPE_BUF_SIZE, |n| n as usize)
    };
    for (p, n) in vectors(msg, true, packet, capacity)? {
        let bytes = handlers::helpers::copy_user_bytes(p, n, n).ok_or(EFAULT)?;
        data.extend_from_slice(&bytes);
    }
    let mut claim = None;
    let rights = read_control(msg, &mut claim)?;
    let (pid, uid, gid) = scheduler::linux_socket_credentials(claim).ok_or(EPERM)?;
    let info = anon_pipe::PacketInfo { pid, uid, gid, len: 0, rights, from };
    let nonblock = fd_nonblock(fd) || flags & 0x40 != 0;
    match anon_pipe::write_with_info(tx, &data, nonblock, true, info, packet || flags & MSG_NOSIGNAL != 0) {
        anon_pipe::RIGHTS_LIMIT => Err(109), // ETOOMANYREFS
        anon_pipe::INTERRUPTED => Err(ERESTARTSYS),
        u32::MAX => Err(32),
        0 if !data.is_empty() => Err(EAGAIN),
        anon_pipe::FULL => Err(EAGAIN),
        n => Ok(n as u64),
    }
}

pub(super) fn receive(
    fd: u32,
    rx: u32,
    msg: &Message,
    flags: u64,
    passcred: bool,
    packet: bool,
) -> Result<u64, i32> {
    if flags & 2 != 0 {
        return Err(EOPNOTSUPP);
    } // MSG_PEEK must not consume
    let dest = vectors(msg, false, packet, anon_pipe::read_limit(rx))?;
    let limit = dest.iter().map(|(_, n)| n).sum();
    let header = msg.header_len();
    let control = msg.control;
    let cap = msg.capacity.min(MAX_CTRL);
    if cap != 0 && !handlers::helpers::is_user_range_writable(control, cap as u64) {
        return Err(EFAULT);
    }
    let mut meta = None;
    let nonblock = fd_nonblock(fd) || flags & 0x40 != 0;
    let mut data = alloc::vec![0u8; limit];
    let actual = match anon_pipe::read_with_info(rx, &mut data, nonblock, true, &mut meta) {
        anon_pipe::INTERRUPTED => return Err(ERESTARTSYS),
        u32::MAX => return Err(EAGAIN),
        n => n as usize,
    };
    let mut pos = 0;
    for (p, n) in dest {
        if pos == actual {
            break;
        }
        let end = actual.min(pos + n);
        if !handlers::helpers::copy_to_user_bytes(p, &data[pos..end], n) {
            return Err(EFAULT);
        }
        pos = end;
    }
    let mut out_flags = 0u32;
    let mut used = 0usize;
    let mut total = actual;
    let mut out = [0u8; MAX_CTRL];
    let mut installed = Vec::new();
    let mut from = None;
    if let Some(mut packet) = meta {
        total = packet.len as usize;
        from = packet.from.take();
        if actual < total {
            out_flags |= MSG_TRUNC;
        }
        if passcred && packet.pid != 0 {
            let size = header + 12;
            if cap < size {
                out_flags |= MSG_CTRUNC;
            } else {
                let identity = scheduler::current_linux_identity();
                let uid = identity.shown(true, packet.uid);
                let gid = identity.shown(false, packet.gid);
                msg.write_cmsg(&mut out, 2, size); // SCM_CREDENTIALS
                for (i, w) in [
                    scheduler::linux_pid_visible(packet.pid),
                    uid,
                    gid,
                ]
                .into_iter()
                .enumerate()
                {
                    out[header + 4 * i..header + 4 * i + 4].copy_from_slice(&w.to_ne_bytes());
                }
                used = cap.min(msg.aligned(size));
            }
        }
        if let Some(mut rights) = packet.rights.take() {
            let room = cap.saturating_sub(used + header) / 4;
            for entry in rights.0.iter_mut().take(room) {
                // Check the recipient, including when a queued message has
                // survived a fork. Keep the existing truncation and cleanup
                // path for an inaccessible descriptor and any following FDs.
                if let FdKind::LinuxProc {
                    file: LINUX_PROC_PID_STATM | LINUX_PROC_PID_STATUS,
                    pid,
                    ..
                } = entry.kind
                {
                    if pid != scheduler::linux_process_id() {
                        break;
                    }
                }
                entry.flags.cloexec = flags & MSG_CMSG_CLOEXEC != 0;
                let Some(fd) = scheduler::current_fd_install(*entry) else {
                    break;
                };
                let i = used + header + installed.len() * 4;
                out[i..i + 4].copy_from_slice(&fd.to_ne_bytes());
                installed.push(fd);
                entry.kind = FdKind::None;
            }
            if installed.len() < rights.0.len() {
                out_flags |= MSG_CTRUNC;
            }
            if !installed.is_empty() {
                let size = header + installed.len() * 4;
                msg.write_cmsg(&mut out[used..], 1, size); // SCM_RIGHTS
                used = cap.min(used + msg.aligned(size));
            }
        }
    }
    if (used > 0 && !handlers::helpers::copy_to_user_bytes(control, &out[..used], MAX_CTRL))
        || (match from {
            Some(name) if msg.name != 0 => copy_sockaddr(msg.name, msg.namelen_ptr(), &name).is_err(),
            _ => !handlers::helpers::copy_to_user_bytes(msg.namelen_ptr(), &[0u8; 4], 4),
        })
        || msg.finish(used, out_flags).is_err()
    {
        for fd in installed {
            linux_close(fd as u64);
        }
        return Err(EFAULT);
    }
    Ok(if flags & MSG_TRUNC as u64 != 0 {
        total
    } else {
        actual
    } as u64)
}


/// Create a fixed-size anonymous object shared with an LXE peer. There is
/// no caller-supplied descriptor or pathname. The queued SCM_RIGHTS owns
/// the original reference. The sender gets either its own FD or a mapping
/// that pins the same sealed pages independently of both FD tables.
#[cfg(target_arch = "x86_64")]
pub(super) fn share_buffer(tx: u32, len: u64, output: Option<u64>) -> Result<u64, i32> {
    use crate::fs::{fd_table::FdFlags, vfs};
    // A sealed vtest mapping may hold a full 4096² RGBA8 surface.
    // No single transfer or persistent buffer limit changes with it.
    if !(1..=64 * 1024 * 1024).contains(&len) {
        return Err(EINVAL);
    }
    let (pid, uid, gid) = scheduler::linux_socket_credentials(None).ok_or(EPERM)?;
    let global_id = vfs::shm::create("lxe-buffer", true).map_err(|_| ENOMEM)?;
    let entry = FdEntry {
        kind: FdKind::File { global_id },
        flags: FdFlags { cloexec: true, nonblock: false },
    };
    let rights = Box::new(Rights(alloc::vec![entry], Vec::new()));
    vfs::ftruncate_to(global_id, len).map_err(|_| ENOMEM)?;
    let (object, _) = vfs::shm::get(global_id).ok_or(EBADF)?;
    // F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW. Writable MAP_SHARED
    // remains available, but a peer cannot change the extent or add seals.
    object.seals(Some(7)).map_err(|_| EINVAL)?;
    object.data.lock().object.occupy(len).map_err(|_| ENOMEM)?;
    let mut mapped = None;
    let fd = if let Some(ptr) = output {
        let base = map_shm_object(
            &object.data.lock().object, 0, len, 0,
            LINUX_PROT_READ | LINUX_PROT_WRITE, 0, true, None,
        );
        if linux_is_err(base) {
            return Ok(base);
        }
        // Publish the address only to this caller. A failed copy must
        // never leave a byte or a descriptor queued for the other end.
        if !handlers::helpers::copy_to_user_bytes(ptr, &base.to_ne_bytes(), 8) {
            handlers::sys_munmap64(base, len);
            return Err(EFAULT);
        }
        mapped = Some(base);
        0
    } else {
        if !vfs::try_incref(global_id) {
            return Err(EBADF);
        }
        let Some(fd) = scheduler::current_fd_alloc_flags(entry.kind, entry.flags) else {
            vfs::decref(global_id);
            return Err(24);
        };
        fd
    };
    let info = anon_pipe::PacketInfo { pid, uid, gid, len: 0, rights: Some(rights), from: None };
    let sent = anon_pipe::write_with_info(tx, &[0], true, true, info, false);
    if sent == 1 {
        return Ok(fd as u64);
    }
    if let Some(base) = mapped {
        handlers::sys_munmap64(base, len);
    } else {
        handlers::sys_close(fd);
    }
    Err(match sent {
        anon_pipe::RIGHTS_LIMIT => 109,
        anon_pipe::INTERRUPTED => EINTR,
        0 => EAGAIN,
        _ => 32,
    })
}

/// How native services pass bytes together with descriptors.
#[cfg(target_arch = "x86_64")]
#[repr(C)]
#[derive(Clone, Copy)]
struct NativeMessage {
    data: u64,
    len: u64,
    count: u64,
    fds: [u32; NATIVE_FDS],
}
#[cfg(target_arch = "x86_64")]
crate::syscall::record::record!(NativeMessage, 88;
    data, len, count, fds);
#[cfg(target_arch = "x86_64")]
const NATIVE_FDS: usize = 16;
#[cfg(target_arch = "x86_64")]
const NATIVE_BYTES: usize = 64 * 1024;

#[cfg(target_arch = "x86_64")]
fn native_message(ptr: u64) -> Result<NativeMessage, i32> {
    const SIZE: usize = core::mem::size_of::<NativeMessage>();
    let bytes = handlers::helpers::copy_user_bytes(ptr, SIZE, SIZE).ok_or(EFAULT)?;
    // SAFETY: plain integers, and the copy has exactly this size.
    Ok(unsafe { core::ptr::read_unaligned(bytes.as_ptr().cast()) })
}

/// Returns the bytes read. The descriptors came with the first of them.
#[cfg(target_arch = "x86_64")]
pub(super) fn receive_native(rx: u32, ptr: u64) -> Result<u64, i32> {
    let mut msg = native_message(ptr)?;
    let (ready, closed, _) = anon_pipe::read_status(rx);
    if !ready {
        return if closed { Ok(0) } else { Err(EAGAIN) };
    }
    let size = (msg.len as usize).min(NATIVE_BYTES).min(anon_pipe::bytes_available(rx) as usize);
    if size == 0 {
        return Err(EAGAIN);
    }
    if !handlers::helpers::is_user_range_writable(ptr, core::mem::size_of::<NativeMessage>() as u64)
        || !handlers::helpers::is_user_range_writable(msg.data, size as u64)
    {
        return Err(EFAULT);
    }
    let mut data = alloc::vec![0u8; size];
    let mut info = None;
    let n = match anon_pipe::read_with_info(rx, &mut data, true, true, &mut info) {
        anon_pipe::INTERRUPTED => return Err(EINTR),
        u32::MAX => return Err(EAGAIN),
        n => n as usize,
    };
    msg.count = 0;
    if let Some(mut rights) = info.and_then(|i| i.rights) {
        // What does not fit is closed with the rest of the packet.
        for entry in rights.0.iter_mut().take(NATIVE_FDS) {
            entry.flags.cloexec = true;
            let Some(fd) = scheduler::current_fd_install(*entry) else { break };
            entry.kind = FdKind::None;
            msg.fds[msg.count as usize] = fd;
            msg.count += 1;
        }
    }
    let head = unsafe {
        core::slice::from_raw_parts((&msg as *const NativeMessage).cast::<u8>(), core::mem::size_of::<NativeMessage>())
    };
    if !handlers::helpers::copy_to_user_bytes(msg.data, &data[..n], n)
        || !handlers::helpers::copy_to_user_bytes(ptr, head, head.len())
    {
        for &fd in &msg.fds[..msg.count as usize] {
            linux_close(fd as u64);
        }
        return Err(EFAULT);
    }
    Ok(n as u64)
}

/// The caller keeps its own descriptors.
#[cfg(target_arch = "x86_64")]
pub(super) fn send_native(tx: u32, ptr: u64) -> Result<u64, i32> {
    let msg = native_message(ptr)?;
    if msg.len == 0 || msg.len > NATIVE_BYTES as u64 || msg.count > NATIVE_FDS as u64 {
        return Err(EINVAL);
    }
    let data = handlers::helpers::copy_user_bytes(msg.data, msg.len as usize, NATIVE_BYTES).ok_or(EFAULT)?;
    let mut rights = Box::new(Rights(Vec::new(), Vec::new()));
    for &fd in &msg.fds[..msg.count as usize] {
        rights.add(fd)?;
    }
    let (pid, uid, gid) = scheduler::linux_socket_credentials(None).ok_or(EPERM)?;
    let info = anon_pipe::PacketInfo { pid, uid, gid, len: 0, rights: Some(rights), from: None };
    match anon_pipe::write_with_info(tx, &data, true, true, info, true) {
        anon_pipe::RIGHTS_LIMIT => Err(109), // ETOOMANYREFS
        anon_pipe::INTERRUPTED => Err(EINTR),
        u32::MAX => Err(32),
        0 => Err(EAGAIN),
        n => Ok(n as u64),
    }
}
