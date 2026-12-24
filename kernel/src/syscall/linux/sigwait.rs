//! Synchronous waits consume the same signal queue as signalfd.
//! No handler or temporary signal mask is installed by this syscall.
use super::*;
use crate::{arch::hal::timer_current_ticks, task::scheduler};

/// Tick counts wrap, so one sleep is at most this long.
const FAR: u32 = u32::MAX / 2;

pub(super) fn timedwait(set: u64, info: u64, timeout: u64, len: u64, time32: bool) -> u64 {
    if len != 8 {
        return linux_err(EINVAL);
    }
    let Some(bytes) = handlers::helpers::copy_user_bytes(set, 8, 8) else {
        return linux_err(EFAULT);
    };
    let mask = linux_signal_mask(u64::from_ne_bytes(bytes[..].try_into().unwrap()));
    let limit = if timeout == 0 {
        None
    } else {
        let [sec, ns] = match read_timespec(timeout, time32) {
            Ok(ts) => ts,
            Err(e) => return linux_err(e),
        };
        let ms = (sec as u64)
            .saturating_mul(1000)
            .saturating_add((ns as u64).div_ceil(1_000_000));
        Some(ms_to_ticks(ms))
    };
    let start = io::wait_start();
    loop {
        if let Some((sig, meta)) = scheduler::current_signalfd_dequeue(mask) {
            if info != 0 {
                // Both Linux ABIs use a 128-byte siginfo_t. Its union is
                // aligned to 8 bytes on x86-64 and 4 bytes on i386.
                let mut record = [0u8; 128];
                let base = if compat32() { 12 } else { 16 };
                record[..4].copy_from_slice(&sig.to_ne_bytes());
                record[8..12].copy_from_slice(&meta.code.to_ne_bytes());
                record[base..base + 4].copy_from_slice(&meta.pid.to_ne_bytes());
                record[base + 4..base + 8].copy_from_slice(&meta.uid.to_ne_bytes());
                if meta.has_value() {
                    let len = if compat32() { 4 } else { 8 };
                    record[base + 8..base + 8 + len].copy_from_slice(&meta.value.to_ne_bytes()[..len]);
                }
                if sig == crate::ipc::signal::SIGCHLD && meta.code > 0 {
                    record[base + 8..base + 12].copy_from_slice(&(meta.status & 255).to_ne_bytes());
                }
                if !handlers::helpers::copy_to_user_bytes(info, &record, 128) {
                    return linux_err(EFAULT);
                }
            }
            return sig as u64;
        }
        if limit.is_some_and(|ticks| io::waited_ticks(start) >= ticks) {
            return linux_err(EAGAIN);
        }
        if scheduler::current_signal_interrupts_io() {
            return linux_err(EINTR);
        }
        let left = limit.map_or(FAR, |ticks| ticks.saturating_sub(io::waited_ticks(start)).clamp(1, FAR));
        scheduler::sleep_until_signal_of(mask, timer_current_ticks().wrapping_add(left));
    }
}
