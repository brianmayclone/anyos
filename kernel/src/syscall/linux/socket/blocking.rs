//! Waiting of blocking socket calls. They end only when they can proceed, for
//! a signal, or after SO_RCVTIMEO or SO_SNDTIMEO.
use super::*;
use crate::{arch::hal::timer_current_ticks, task::scheduler};

const ECONNRESET: i32 = 104;
const EPIPE: i32 = 32;
pub(super) const MSG_PEEK: u64 = 2;
const MSG_WAITALL: u64 = 0x100;
/// SO_RCVTIMEO_NEW and SO_SNDTIMEO_NEW, with 64-bit times on both ABIs.
const NEW_TIMEOUTS: u64 = 66;

/// A connection failed, and the program has been told why. It may try again.
pub(super) const TOLD: LinuxSocketState = LinuxSocketState::TcpConnectFailed { errno: 0 };

/// The index in `LinuxSocketEntry::timeouts`.
#[derive(Clone, Copy)]
pub(super) enum Side {
    Receive,
    Send,
}

pub(super) fn wait(
    id: u32, entry: &LinuxSocketEntry, side: Side, nonblock: bool, mut ready: impl FnMut() -> bool,
) -> Result<(), i32> {
    let start = io::wait_start();
    let limit = entry.timeouts[side as usize];
    let mut data = data_wait::DataWait::default();
    if matches!(side, Side::Receive) {
        data.add_connection(connection_of(entry));
    }
    loop {
        crate::net::poll();
        if ready() {
            return Ok(());
        }
        if nonblock {
            return Err(EAGAIN);
        }
        if !socket_entry(id).is_some_and(|now| now.stream_key == entry.stream_key) {
            return Err(EBADF);
        }
        if limit != 0 && io::waited_ticks(start) >= io::ms_to_ticks(limit as u64) {
            return Err(EAGAIN);
        }
        // As on Linux, a call with a time limit is never restarted.
        if scheduler::current_signal_interrupts_io() {
            return Err(if limit == 0 { ERESTARTSYS } else { EINTR });
        }
        data.sleep(None);
    }
}

/// The rest of connect() once the first packet is on its way.
pub(super) fn connect_started(
    id: u32, entry: &LinuxSocketEntry, nonblock: bool, tcp_id: u32, state: LinuxSocketState,
) -> u64 {
    if tcp_id == u32::MAX {
        return linux_err(ECONNREFUSED);
    }
    // As for every other address of this computer.
    if tcp_id == crate::net::tcp::own::NOT_OWN {
        return linux_err(ENETUNREACH);
    }
    if !socket_set_state(id, state) {
        crate::net::tcp::close(tcp_id);
        return linux_err(EBADF);
    }
    if nonblock {
        return linux_err(EINPROGRESS);
    }
    let result = connect_again(id, entry, false);
    if result == linux_err(EALREADY) { linux_err(EINPROGRESS) } else { result }
}

/// connect() on a socket that is already connecting. Programs without poll()
/// repeat the call until it reports the result.
pub(super) fn connect_again(id: u32, entry: &LinuxSocketEntry, nonblock: bool) -> u64 {
    let mut result = Ok(false);
    let waited = wait(id, entry, Side::Send, nonblock, || {
        result = refresh_tcp_connect(id);
        result != Ok(false)
    });
    match (result, waited) {
        (Ok(true), _) => 0,
        (Err(errno), _) => {
            // The program learns the error here. It may connect again.
            let _ = socket_set_state(id, TOLD);
            linux_err(errno)
        }
        (_, Err(EAGAIN)) => linux_err(EALREADY),
        (_, Err(errno)) => linux_err(errno),
        (_, Ok(())) => linux_err(EALREADY),
    }
}

/// Before data is moved: waits for a connection that is still being made, and
/// reports once why it failed. Without a connection nothing can be moved.
pub(super) fn connected(id: u32, side: Side, nonblock: bool) -> Result<(), i32> {
    let entry = socket_entry(id).ok_or(EBADF)?;
    if matches!(entry.state, LinuxSocketState::TcpConnecting { .. } | LinuxSocketState::TcpConnectingV6 { .. }) {
        wait(id, &entry, side, nonblock, || refresh_tcp_connect(id) != Ok(false))?;
    }
    match socket_entry(id).ok_or(EBADF)?.state {
        LinuxSocketState::TcpConnectFailed { errno: 0 } if matches!(side, Side::Send) => Err(EPIPE),
        LinuxSocketState::TcpConnectFailed { errno } if errno != 0 => {
            let _ = socket_set_state(id, TOLD);
            Err(errno)
        }
        LinuxSocketState::New if matches!(entry.kind, LinuxSocketKind::InetStream | LinuxSocketKind::Inet6Stream) => {
            Err(if matches!(side, Side::Send) { EPIPE } else { ENOTCONN })
        }
        _ => Ok(()),
    }
}

/// Unix sockets block inside their channel. Only a time limit is new to it.
pub(super) fn limit_pair(
    id: u32, entry: &LinuxSocketEntry, side: Side, nonblock: bool, channel: u32,
) -> Result<(), i32> {
    if nonblock || entry.timeouts[side as usize] == 0 {
        return Ok(());
    }
    wait(id, entry, side, false, || {
        let (ready, ended, _) = match side {
            Side::Receive => {
                let (ready, ended, _) = anon_pipe::read_status(channel);
                (ready, ended, 0)
            }
            Side::Send => anon_pipe::write_status(channel),
        };
        ready || ended
    })
}

pub(super) fn tcp_receive(
    id: u32, entry: &LinuxSocketEntry, tcp: u32, buf: &mut [u8], ptr: u64, len: u64, flags: u64, nonblock: bool,
) -> Result<u64, i32> {
    use crate::net::tcp;
    let mut total = 0;
    while total < len {
        let n = ((len - total) as usize).min(buf.len());
        let result = wait(id, entry, Side::Receive, nonblock, || tcp::recv_available(tcp) != 0);
        if let Err(error) = result {
            return if total > 0 { Ok(total) } else { Err(error) };
        }
        let got = if flags & MSG_PEEK != 0 {
            tcp::recv::peek(tcp, &mut buf[..n])
        } else {
            tcp::recv(tcp, &mut buf[..n], 0)
        };
        if got == u32::MAX {
            if tcp::recv_available(tcp) != u32::MAX {
                continue; // another thread was faster
            }
            if total > 0 {
                return Ok(total);
            }
            return Err(if stream::timed_out(tcp, entry.stream_key, true) { ETIMEDOUT } else { ECONNRESET });
        }
        if got == 0 {
            break;
        }
        if !handlers::helpers::copy_to_user_bytes(ptr + total, &buf[..got as usize], n) {
            return Err(EFAULT);
        }
        total += got as u64;
        if flags & MSG_WAITALL == 0 || flags & MSG_PEEK != 0 || nonblock {
            break;
        }
    }
    Ok(total)
}

pub(super) fn udp_receive(
    id: u32, entry: &LinuxSocketEntry, port: u16, flags: u64, nonblock: bool,
) -> Result<crate::net::udp::UdpDatagram, i32> {
    use crate::net::udp;
    loop {
        wait(id, entry, Side::Receive, nonblock, || udp::readiness(port).0)?;
        let datagram = if flags & MSG_PEEK != 0 { udp::peek(port) } else { udp::recv(port) };
        if let Some(datagram) = datagram {
            return Ok(datagram);
        }
    }
}

fn timeout_option(name: u64) -> Option<(usize, bool)> {
    match name {
        SO_RCVTIMEO | SO_SNDTIMEO => Some(((name - SO_RCVTIMEO) as usize, compat32())),
        _ if (NEW_TIMEOUTS..=NEW_TIMEOUTS + 1).contains(&name) => Some(((name - NEW_TIMEOUTS) as usize, false)),
        _ => None,
    }
}

pub(super) fn set_timeout(id: u32, name: u64, ptr: u64, len: u64) -> Option<u64> {
    let (side, short) = timeout_option(name)?;
    let size = if short { 8 } else { 16 };
    if len < size as u64 {
        return Some(linux_err(EINVAL));
    }
    let Some(bytes) = handlers::helpers::copy_user_bytes(ptr, size, 16) else { return Some(linux_err(EFAULT)) };
    let word = |i: usize| if short {
        i32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap()) as i64
    } else {
        i64::from_le_bytes(bytes[8 * i..8 * i + 8].try_into().unwrap())
    };
    let (seconds, micros) = (word(0), word(1));
    if !(0..1_000_000).contains(&micros) {
        return Some(linux_err(33)); // EDOM
    }
    // Zero means no limit. A negative time ends at once.
    let ms = match seconds {
        ..=-1 => 1,
        _ => (seconds as u64).saturating_mul(1000).saturating_add((micros as u64).div_ceil(1000)),
    };
    let Some(index) = socket_index(id) else { return Some(linux_err(EBADF)) };
    // Longer limits than the tick counter can express wait forever.
    LINUX_SOCKETS.lock()[index].timeouts[side] = if ms > i32::MAX as u64 / 4 { 0 } else { ms as u32 };
    Some(0)
}

pub(super) fn get_timeout(entry: &LinuxSocketEntry, name: u64, ptr: u64, len_ptr: u64, len: usize) -> Option<u64> {
    let (side, short) = timeout_option(name)?;
    let ms = entry.timeouts[side] as u64;
    let (seconds, micros) = (ms / 1000, ms % 1000 * 1000);
    let mut out = [0; 16];
    let size = if short { 8 } else { 16 };
    out[..size / 2].copy_from_slice(&seconds.to_le_bytes()[..size / 2]);
    out[size / 2..size].copy_from_slice(&micros.to_le_bytes()[..size / 2]);
    let n = len.min(size);
    let copied = (n == 0 || handlers::helpers::copy_to_user_bytes(ptr, &out[..n], 16))
        && handlers::helpers::copy_to_user_bytes(len_ptr, &(n as u32).to_le_bytes(), 4);
    Some(if copied { 0 } else { linux_err(EFAULT) })
}
