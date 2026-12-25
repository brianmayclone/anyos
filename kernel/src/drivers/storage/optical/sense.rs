// SPDX-License-Identifier: MIT
//! What an optical drive says about a command that it has refused.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sense {
    /// It only wanted to report something.
    Again,
    /// The disc may be a different one now.
    Changed,
    /// It is reading in a disc.
    Wait,
    /// No disc, or the tray is open.
    Empty,
    Fail,
}

/// Judge the answer to REQUEST SENSE.
pub(crate) fn judge(sense: &[u8; 18]) -> Sense {
    if !matches!(sense[0] & 0x7f, 0x70 | 0x71) {
        return Sense::Fail;
    }
    match (sense[2] & 15, sense[12], sense[13]) {
        (6, 0x28, _) => Sense::Changed,
        (0 | 6, ..) => Sense::Again,
        (2, 4, 1) => Sense::Wait,
        (2, 0x3A, _) => Sense::Empty,
        _ => Sense::Fail,
    }
}
