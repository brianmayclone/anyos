//! Line ends for a terminal view that is connected by a pipe.
use anyos_std::Vec;

/// Makes CR LF of every bare LF, as a terminal does. `last` is the byte before
/// `text` and then its last one, so CR LF may arrive in two parts.
pub fn complete_line_ends(text: &[u8], last: &mut u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 16);
    for &byte in text {
        if byte == b'\n' && *last != b'\r' {
            out.push(b'\r');
        }
        out.push(byte);
        *last = byte;
    }
    out
}
