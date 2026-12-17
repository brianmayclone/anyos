// SPDX-License-Identifier: MIT
//! Read-only NETLINK_KOBJECT_UEVENT for the native anyOS USB registry.
//! Each socket starts at bind time. Duplicate fds share the same cursor.
use super::*;
use crate::drivers::hotplug;

pub(super) const PROTOCOL: u16 = 15;
const KERNEL: u32 = 1;
const UDEV: u32 = 2;
const ENOBUFS: i32 = 105;
const MSG_PEEK: u64 = 2;
const MSG_CTRUNC: u32 = 8;
const MSG_TRUNC: u32 = 32;

fn packet(change: hotplug::UsbChange, seq: u64, group: u32) -> Vec<u8> {
    let action = if change.added { "add" } else { "remove" };
    let path = alloc::format!(
        "/devices/{}/usb{}/{}",
        change.controller,
        change.port,
        change.address
    );
    let [class, subclass, protocol] = change.class;
    let properties = alloc::format!(
        "ACTION={action}\0DEVPATH={path}\0SUBSYSTEM=usb\0DEVTYPE=usb_device\0SEQNUM={seq}\0\
         DEVNUM={:03}\0ID_VENDOR_ID={:04x}\0ID_MODEL_ID={:04x}\0TYPE={class}/{subclass}/{protocol}\0",
        change.address, change.vendor, change.product
    );
    let mut bytes = if group == KERNEL {
        alloc::format!("{action}@{path}\0").into_bytes()
    } else {
        // libudev monitor ABI. Size and offsets are native endian. Magic and
        // MurmurHash2("usb", 0) / MurmurHash2("usb_device", 0) are big endian.
        let mut header = alloc::vec![0u8; 40];
        header[..8].copy_from_slice(b"libudev\0");
        header[8..12].copy_from_slice(&0xfeedcafeu32.to_be_bytes());
        header[12..16].copy_from_slice(&40u32.to_ne_bytes());
        header[16..20].copy_from_slice(&40u32.to_ne_bytes());
        header[20..24].copy_from_slice(&(properties.len() as u32).to_ne_bytes());
        header[24..28].copy_from_slice(&0x0577c5e5u32.to_be_bytes());
        header[28..32].copy_from_slice(&0x27f8f50cu32.to_be_bytes());
        header
    };
    bytes.extend_from_slice(properties.as_bytes());
    bytes
}

/// Only the registry can publish on these sockets. A received message has
/// kernel credentials (PID, UID and GID all zero) and no user-controlled data.
fn control(msg: u64, passcred: bool, truncated: bool) -> Result<(), i32> {
    if !handlers::helpers::is_user_range_writable(msg, 56) {
        return Err(EFAULT);
    }
    let mut flags = if truncated { MSG_TRUNC } else { 0 };
    let mut used = 0;
    if passcred {
        let control = unsafe { read_u64(msg, 32) };
        let cap = unsafe { read_u64(msg, 40) };
        if cap < 28 {
            flags |= MSG_CTRUNC;
        } else {
            used = cap.min(32);
            let mut cred = [0u8; 32];
            cred[..8].copy_from_slice(&28u64.to_ne_bytes());
            cred[8..12].copy_from_slice(&(SOL_SOCKET as u32).to_ne_bytes());
            cred[12..16].copy_from_slice(&2u32.to_ne_bytes()); // SCM_CREDENTIALS
            if !handlers::helpers::copy_to_user_bytes(control, &cred[..used as usize], 32) {
                return Err(EFAULT);
            }
        }
    }
    unsafe {
        write_u64(msg, 40, used);
        write_u32(msg, 48, flags);
    }
    Ok(())
}

pub(super) fn recv(
    id: u32,
    buf: u64,
    len: u64,
    flags: u64,
    src: u64,
    src_len: u64,
    msg: u64,
) -> u64 {
    let Some(index) = socket_index(id) else {
        return linux_err(EBADF);
    };
    let (change, seq, group, passcred) = {
        let mut sockets = LINUX_SOCKETS.lock();
        let entry = &mut sockets[index];
        let LinuxSocketState::Route(r) = &mut entry.state else {
            return linux_err(EBADF);
        };
        if entry.protocol != PROTOCOL || r.groups == 0 {
            return linux_err(EAGAIN);
        }
        let seq = r.cursor;
        let change = match hotplug::read(seq) {
            Ok(Some(change)) => change,
            Ok(None) => return linux_err(EAGAIN),
            Err(first) => {
                r.cursor = first;
                r.raw_read = false;
                return linux_err(ENOBUFS);
            }
        };
        let group = if r.groups & KERNEL != 0 && !r.raw_read {
            KERNEL
        } else {
            UDEV
        };
        if flags & MSG_PEEK == 0 {
            r.raw_read = group == KERNEL && r.groups & UDEV != 0;
            if !r.raw_read {
                r.cursor += 1;
            }
        }
        (change, seq, group, entry.passcred)
    };
    let payload = packet(change, seq, group);
    let n = payload.len().min(len as usize);
    if n > 0 && !handlers::helpers::copy_to_user_bytes(buf, &payload[..n], 1024) {
        return linux_err(EFAULT);
    }
    let rc = route::write_addr(src, src_len, 0, group);
    if rc != 0 {
        return rc;
    }
    if msg != 0 {
        if let Err(errno) = control(msg, passcred, n < payload.len()) {
            return linux_err(errno);
        }
    }
    if flags & MSG_TRUNC as u64 != 0 {
        payload.len() as u64
    } else {
        n as u64
    }
}
