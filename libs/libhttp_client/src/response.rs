//! Collect synchronous libhttp responses in the caller's allocator. A DLL
//! and its client have separate heaps, so neither may free the other's Vec.
use alloc::vec::Vec;

pub(super) const LIMIT: usize = 4 * 1024 * 1024;

type WriteFn = unsafe extern "C" fn(*const u8, u32, u32, *mut u8) -> u32;
pub(super) type RequestStreamFn = unsafe extern "C" fn(
    *const u8,
    u32,
    *const u8,
    u32,
    *const u8,
    u32,
    *const u8,
    u32,
    *const u8,
    u32,
    WriteFn,
    *mut u8,
) -> u32;

unsafe extern "C" fn append(data: *const u8, n: u32, total: u32, userdata: *mut u8) -> u32 {
    // SAFETY: stream() lends the output to the callback for this call only.
    let out = &mut *userdata.cast::<Vec<u8>>();
    let n = n as usize;
    if total as usize > LIMIT || n > LIMIT - out.len() {
        return 0;
    }
    let reserve = if total != 0 && out.is_empty() {
        out.try_reserve_exact(total as usize)
    } else if out.len() + n > out.capacity() && out.capacity() > LIMIT / 2 {
        // Geometric growth near the limit can otherwise retain almost 8 MiB.
        out.try_reserve_exact(LIMIT - out.len())
    } else {
        out.try_reserve(n)
    };
    if reserve.is_err() {
        return 0;
    }
    out.extend_from_slice(core::slice::from_raw_parts(data, n));
    1
}

pub(super) fn stream(
    request: RequestStreamFn,
    url: &str,
    method: Option<&str>,
    body: &[u8],
    content_type: &str,
    headers: &str,
) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    let (ptr, len) = method.map_or((core::ptr::null(), 0), |m| (m.as_ptr(), m.len()));
    // SAFETY: the DLL consumes all arguments synchronously. In particular
    // it does not retain the pointer to our Vec or the callback.
    let n = unsafe {
        request(
            url.as_ptr(),
            url.len() as u32,
            ptr,
            len as u32,
            body.as_ptr(),
            body.len() as u32,
            content_type.as_ptr(),
            content_type.len() as u32,
            headers.as_ptr(),
            headers.len() as u32,
            append,
            core::ptr::from_mut(&mut output).cast(),
        )
    };
    // Discard all accumulated chunks on transport failure or rejection.
    (n != u32::MAX && output.len() == n as usize).then_some(output)
}

/// Destination of a response: a part of it and the length of all, 0 if unknown.
/// Returning false ends the transfer.
type Take<'a> = &'a mut dyn FnMut(&[u8], u32) -> bool;

unsafe extern "C" fn hand_over(data: *const u8, n: u32, total: u32, userdata: *mut u8) -> u32 {
    // SAFETY: stream_to() lends the closure for the time of the request.
    let take = &mut *userdata.cast::<Take>();
    take(core::slice::from_raw_parts(data, n as usize), total).into()
}
pub(super) fn stream_to(request: RequestStreamFn, url: &str, headers: &str, mut take: Take) -> bool {
    let method = "GET";
    // SAFETY: as in stream(), nothing is kept after the call.
    let n = unsafe {
        request(
            url.as_ptr(),
            url.len() as u32,
            method.as_ptr(),
            method.len() as u32,
            method.as_ptr(),
            0,
            method.as_ptr(),
            0,
            headers.as_ptr(),
            headers.len() as u32,
            hand_over,
            core::ptr::from_mut(&mut take).cast(),
        )
    };
    n != u32::MAX
}

/// Older libraries may report a truncated prefix and set error 8. Keep
/// their buffer local until both the count and the error have been checked.
pub(super) fn finish(mut buf: Vec<u8>, n: u32, error: u32) -> Option<Vec<u8>> {
    if n == u32::MAX || error == 8 || n as usize > buf.len() {
        return None;
    }
    buf.truncate(n as usize);
    buf.shrink_to_fit();
    Some(buf)
}
