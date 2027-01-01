// SPDX-License-Identifier: MIT
//! Requests of the system to an NDIS driver, which may answer them later
use super::*;

/// A Wi-Fi message as a request, its status and the length of the answer
pub(in crate::drivers::nt) unsafe fn message(id: u16, buffer: *mut u8, input: u32, room: u32) -> (u32, u32) {
    let Some(nic) = own() else { return (FAILURE, 0) };
    let s = nic.state();
    s.answer = None;
    // Urgent requests have an entrance of their own, if the driver names one.
    let direct = id == crate::drivers::nt::wdisae::ANSWER && s.driver[17] != 0;
    let entrance = s.driver[if direct { 17 } else { 8 }];
    let sent = crate::drivers::nt::wdinic::command(entrance, s.adapter, id, buffer, input, room);
    let (p, mut status) = match sent {
        Ok(sent) => sent,
        Err(status) => return (status, 0),
    };
    if status == PENDING {
        if !context::wait(Some(10_000), || nic.state().answer.is_some()) {
            crate::serial_println!("NT driver: Wi-Fi message {} got no answer", id);
            return (PENDING, 0);
        }
        status = nic.state().answer.take().unwrap_or(FAILURE);
    }
    let bytes = field::<u32>(p, 0x3c);
    memory::free(p);
    (status, bytes)
}

/// Hand a request to the driver and wait for its end.
pub(in crate::drivers::nt) unsafe fn submit(p: *mut u8) -> u32 {
    let Some(nic) = own() else { return FAILURE };
    let s = nic.state();
    let Some(run) = routine::<Call2>(s.driver[8]) else { return UNSUPPORTED };
    s.answer = None;
    let status = run(s.adapter, p as u64);
    if status != PENDING {
        return status;
    }
    if !context::wait(Some(10_000), || nic.state().answer.is_some()) {
        return PENDING;
    }
    nic.state().answer.take().unwrap_or(FAILURE)
}

/// Set or query one value of the adapter.
pub(super) unsafe fn request(nic: &'static Nic, id: u32, data: &mut [u8], write: bool) -> Result<(), u32> {
    let s = nic.state();
    let run: Call2 = routine(s.driver[8]).ok_or(UNSUPPORTED)?;
    let page = Run::new(4096).ok_or(NO_MEMORY)?;
    let (p, buffer) = (page.ptr, page.ptr.add(2048));
    let n = data.len().min(2048);
    buffer.copy_from_nonoverlapping(data.as_ptr(), n);
    set(p, 0x00, 0x00f0_0196u32);
    set(p, 0x04, u32::from(write));
    set(p, 0x20, id);
    set(p, 0x28, buffer as u64);
    set(p, 0x30, n as u32);
    s.answer = None;
    let mut status = run(s.adapter, p as u64);
    if status == PENDING {
        if !context::wait(Some(5000), || nic.state().answer.is_some()) {
            core::mem::forget(page); // the driver may still use it
            return Err(PENDING);
        }
        status = nic.state().answer.take().unwrap_or(FAILURE);
    }
    if status != 0 {
        return Err(status);
    }
    data[..n].copy_from_slice(core::slice::from_raw_parts(buffer, n));
    Ok(())
}
