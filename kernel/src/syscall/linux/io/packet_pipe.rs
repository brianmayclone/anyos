//! Linux O_DIRECT means record-oriented delivery on anonymous pipes.
//! Vector elements belong to one logical write or one logical read.
use super::*;
use crate::{fs::fd_table::FdKind, ipc::anon_pipe, task::scheduler};

pub(super) const DIRECT: u64 = 0x4000;

pub(super) fn vectored(fd: u32, ptr: u64, count: u64, write: bool, compat: bool) -> Option<u64> {
    let entry = scheduler::current_fd_get(fd)?;
    let id = match entry.kind {
        FdKind::PipeRead { pipe_id } if !write => pipe_id,
        FdKind::PipeWrite { pipe_id } if write => pipe_id,
        _ => return None,
    };
    if !anon_pipe::packet_mode(id) {
        return None;
    }
    // The caller validated the iovec array and bounded its length to 1024.
    let mut parts = Vec::with_capacity(count as usize);
    for i in 0..count {
        let part = if compat {
            let pair = unsafe { read_u64(ptr, i * 8) };
            (pair as u32 as u64, pair >> 32)
        } else {
            unsafe { (read_u64(ptr, i * 16), read_u64(ptr, i * 16 + 8)) }
        };
        if part.1 != 0 {
            parts.push(part);
        }
    }
    Some(transfer(id, &parts, write, entry.flags.nonblock))
}

pub(super) fn transfer(id: u32, parts: &[(u64, u64)], write: bool, nonblock: bool) -> u64 {
    use handlers::helpers::{copy_to_user_bytes, copy_user_bytes, is_user_range_writable};
    let mut len = 0u64;
    for &(base, size) in parts {
        let Some(total) = len.checked_add(size) else {
            return linux_err(EINVAL);
        };
        if total > i32::MAX as u64 {
            return linux_err(EINVAL);
        }
        if !write && !is_user_range_writable(base, size) {
            return linux_err(EFAULT);
        }
        len = total;
    }
    if len == 0 {
        return 0;
    }
    let mut buf = alloc::vec![0u8; anon_pipe::PIPE_BUF_SIZE.min(len as usize)];
    if !write {
        let n = anon_pipe::read_with_mode(id, &mut buf, nonblock, true);
        if n == anon_pipe::INTERRUPTED {
            return linux_err(ERESTARTSYS);
        }
        if n == u32::MAX {
            return linux_err(EAGAIN);
        }
        let mut left = &buf[..n as usize];
        for &(base, size) in parts {
            if left.is_empty() {
                break;
            }
            let (out, rest) = left.split_at(left.len().min(size as usize));
            if !copy_to_user_bytes(base, out, out.len()) {
                return linux_err(EFAULT);
            }
            left = rest;
        }
        return n as u64;
    }

    // Blocking writers continue at each PIPE_BUF boundary. A nonblocking
    // writer returns the complete records already queued if the pipe fills.
    let mut written = 0;
    let mut used = 0;
    for &(base, size) in parts {
        let mut offset = 0;
        while offset < size as usize {
            let take = (size as usize - offset).min(buf.len() - used);
            // Revalidate each chunk after a potentially blocking write.
            let Some(bytes) = base
                .checked_add(offset as u64)
                .and_then(|src| copy_user_bytes(src, take, take))
            else {
                return if written > 0 {
                    written
                } else {
                    linux_err(EFAULT)
                };
            };
            buf[used..used + take].copy_from_slice(&bytes);
            offset += take;
            used += take;
            if used == buf.len() || written + used as u64 == len {
                let n = anon_pipe::write_with_mode(id, &buf[..used], nonblock, true);
                if n != used as u32 {
                    if written != 0 {
                        return written;
                    }
                    return match n {
                        anon_pipe::INTERRUPTED => linux_err(ERESTARTSYS),
                        u32::MAX => linux_err(32), // EPIPE
                        0 => linux_err(EAGAIN),
                        _ => n as u64,
                    };
                }
                written += n as u64;
                used = 0;
            }
        }
    }
    written
}
