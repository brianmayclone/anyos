// SPDX-License-Identifier: MIT
//! Guards the start of acceleration. The disk notes an attempt before the GPU
//! gets its first job and forgets it once the system has run for a while. A
//! computer that froze meanwhile finds the note at its next start.

/// Attempts in a row that may end without success.
const ATTEMPTS: u8 = 2;

/// The number of the attempt to note now, or None to stay with the CPU.
pub(super) fn next(note: Option<&[u8]>) -> Option<u8> {
    let failed = match note {
        None | Some([]) => 0,
        Some([digit @ b'0'..=b'9', ..]) => digit - b'0',
        Some(_) => ATTEMPTS,
    };
    (failed < ATTEMPTS).then_some(failed + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_starts_without_success_end_the_attempts() {
        assert_eq!(next(None), Some(1));
        assert_eq!(next(Some(b"")), Some(1));
        assert_eq!(next(Some(b"1\n")), Some(2));
        assert_eq!(next(Some(b"2\n")), None);
        assert_eq!(next(Some(b"9")), None);
        assert_eq!(next(Some(b"\0\0")), None);
    }
}
