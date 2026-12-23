//! How the end of a Linux program is reported to the shell.

/// Status of a program that the user stopped with Ctrl+C.
pub(crate) const INTERRUPTED: u32 = 128 + 2;

/// The kernel marks an end by a signal above the range of exit(). Shells
/// report 128 plus the number of the signal.
pub(crate) fn shell_status(code: u32) -> u32 {
    match code {
        0x5343_0001..=0x5343_0040 => 128 + (code & 0xff),
        _ => code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signals_become_shell_codes() {
        assert_eq!([0, 3, 130, 255].map(shell_status), [0, 3, 130, 255]);
        assert_eq!([0x5343_0002, 0x5343_000b].map(shell_status), [INTERRUPTED, 139]);
        assert_eq!(shell_status(0x5343_0041), 0x5343_0041);
    }
}
