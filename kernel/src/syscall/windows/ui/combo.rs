// SPDX-License-Identifier: MIT
//! CB_ messages of native combo boxes. Texts and pointers are transferred
//! here, the window host keeps the entries.
use super::*;

const ERROR: u64 = u64::MAX; // CB_ERR

/// `None` for messages that belong to another control class.
pub(super) fn message(
    surface: &Surface, target: u32, msg: u32, w: u64, l: u64, wide: bool,
) -> Option<u64> {
    if request(surface, target, CONTROL_KIND, &[], "")? != COMBO {
        return None;
    }
    let send = |args: &[u32], text: &str| {
        request(surface, target, SEND_W, args, text).map(|v| v as i32 as i64 as u64)
    };
    match msg {
        CB_ADDSTRING | CB_INSERTSTRING | CB_FINDSTRING | CB_FINDSTRINGEXACT | CB_SELECTSTRING => {
            send(&[msg, w as u32], &read_control_text(l, wide)?)
        }
        CB_GETITEMDATA => {
            if request(surface, target, COMBO_PARAM, &[w as u32], "")? == 0 {
                return Some(ERROR);
            }
            let [lo, hi, ..] = surface.command.args();
            Some(u64::from(lo) | u64::from(hi) << 32)
        }
        CB_GETLBTEXT | CB_GETLBTEXTLEN => {
            if send(&[CB_GETLBTEXT, w as u32], "")? == ERROR {
                return Some(ERROR);
            }
            // The message has no size argument. An entry is far below the cap.
            let dest = (msg == CB_GETLBTEXT).then_some((l, TEXT_CAP as u32));
            command_text(surface, wide, dest).or(Some(ERROR))
        }
        _ => send(&[msg, w as u32, l as u32, (l >> 32) as u32], ""),
    }
}
