// SPDX-License-Identifier: MIT
//! Keep only frames accepted by the current management scan.
use super::{wifi, Frame, Vec, SCAN_LIMIT};

pub(super) fn remember(id: u64, heard: &mut Vec<Frame>, f: Frame, channel: u8) {
    if !wifi::report_on_channel(id, &f.mpdu, f.dbm, channel) {
        return;
    }
    match heard.iter().position(|h| h.mpdu[16..22] == f.mpdu[16..22]) {
        Some(i) => heard[i] = f,
        None if heard.len() < SCAN_LIMIT => heard.push(f),
        None => {}
    }
}

// The vendor join path looks up the exact center frequency. Do not round
// an off-grid receive report down to an apparently usable channel.
pub(super) fn channel(mhz: u16) -> Option<u8> {
    match mhz {
        2484 => Some(14),
        2412..=2472 if (mhz - 2407) % 5 == 0 => Some(((mhz - 2407) / 5) as u8),
        5180..=5885 if mhz % 5 == 0 => Some(((mhz - 5000) / 5) as u8),
        _ => None,
    }
}
