//! How far a control transfer is.
//!
//! The controller stops a queue at an answer that is shorter than asked for
//! (UHCI 1.1, 3.2.2) and at an error. The last descriptor then stays active
//! forever, so waiting for it alone is not enough.

use super::{TD_ACTIVE, TD_ERR_MASK, TD_NAK};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Busy,
    Failed,
    /// All bytes that will come. The confirmation still has to be sent.
    Short(usize),
    Whole(usize),
}

/// `data` has the status word and the size asked for of each data descriptor.
/// A refusal that came before the answer is no error.
pub(super) fn stage(setup: u32, data: impl Iterator<Item = (u32, u16)>) -> Stage {
    let mut total = 0;
    for (status, asked, counts) in core::iter::once((setup, 8, false)).chain(data.map(|(s, n)| (s, n, true))) {
        if status & TD_ACTIVE != 0 {
            return Stage::Busy;
        }
        if status & TD_ERR_MASK & !TD_NAK != 0 {
            return Stage::Failed;
        }
        let bytes = (status.wrapping_add(1) & 0x7ff) as u16;
        if counts {
            total += usize::from(bytes);
            if bytes < asked {
                return Stage::Short(total);
            }
        }
    }
    Stage::Whole(total)
}
