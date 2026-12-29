//! Native desktop clipboard operations.
use super::lib;

/// The current desktop clipboard generation. None on timeout or older systems.
pub fn clipboard_sequence() -> Option<u32> {
    let value = lib().clipboard_sequence?();
    (value != 0).then_some(value)
}

/// Send a complete URI list. A true result means submitted, not acknowledged.
pub fn clipboard_set_uri_list(data: &[u8]) -> bool {
    let Some(set) = lib().clipboard_set_uri_list else { return false };
    !data.is_empty() && data.len() <= 65536 && set(data.as_ptr(), data.len() as u32) != 0
}

/// Read only format 1, using the full clipboard capacity to avoid partial paths.
pub fn clipboard_uri_list() -> Option<alloc::vec::Vec<u8>> {
    let get = lib().clipboard_get_uri_list?;
    let mut buf = alloc::vec![0; 65536];
    let len = get(buf.as_mut_ptr(), buf.len() as u32) as usize;
    if len == 0 || len > buf.len() { return None; }
    buf.truncate(len);
    Some(buf)
}

/// Copy text to the system clipboard.
pub fn clipboard_set(text: &str) {
    (lib().clipboard_set)(text.as_ptr(), text.len() as u32);
}

/// Copy a byte slice to the system clipboard.
pub fn clipboard_set_bytes(data: &[u8]) {
    (lib().clipboard_set)(data.as_ptr(), data.len() as u32);
}

/// Attach an HTML version to the text just copied with [`clipboard_set`].
/// Rich text editors paste it formatted; other apps keep seeing the text.
/// Images may be embedded as `data:` URIs (up to 16 MB).
pub fn clipboard_set_html(html: &str) {
    (lib().clipboard_set_html)(html.as_ptr(), html.len() as u32);
}

/// HTML version of the current clipboard text, if its source provided one.
pub fn clipboard_get_html() -> Option<alloc::string::String> {
    let need = (lib().clipboard_get_html)(core::ptr::null_mut(), 0) as usize;
    if need == 0 {
        return None;
    }
    let mut buf = alloc::vec![0u8; need];
    let got = (lib().clipboard_get_html)(buf.as_mut_ptr(), need as u32) as usize;
    buf.truncate(got.min(need));
    Some(alloc::string::String::from_utf8_lossy(&buf).into_owned())
}

/// Get text from the system clipboard into a buffer.
/// Returns the number of bytes written, or 0 if clipboard is empty.
pub fn clipboard_get(buf: &mut [u8]) -> u32 {
    (lib().clipboard_get)(buf.as_mut_ptr(), buf.len() as u32)
}

/// Copy a text that clipboard histories must leave out, such as a password.
pub fn clipboard_set_secret(text: &[u8]) {
    (lib().clipboard_set_secret)(text.as_ptr(), text.len() as u32);
}

/// Like [`clipboard_get`], and whether the text must not be kept.
pub fn clipboard_get_marked(buf: &mut [u8]) -> (u32, bool) {
    let mut secret = 0;
    let len = (lib().clipboard_get_marked)(buf.as_mut_ptr(), buf.len() as u32, &mut secret);
    (len, secret != 0)
}
