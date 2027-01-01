// SPDX-License-Identifier: MIT
//! A printer at USB takes a document as fast as it can print it. Without
//! paper it takes nothing at all, for as long as nobody comes.

/// The longest rest of a printer
pub const PATIENCE_MS: u32 = 15 * 60 * 1000;
const PART: usize = 4096;

/// Hand `data` to `send`, which returns how much the printer took: less than
/// everything, also zero, if it takes a rest. The next part begins exactly
/// there, so nothing is missing and nothing is printed twice. False if the
/// printer is gone, did not go on in time, or `stop` wants no more.
pub fn feed(
    data: &[u8],
    mut send: impl FnMut(&[u8]) -> Option<usize>,
    mut now: impl FnMut() -> u32,
    mut stop: impl FnMut() -> bool,
    mut rest: impl FnMut(),
) -> bool {
    let (mut at, mut last) = (0, now());
    while at < data.len() {
        if stop() {
            return false;
        }
        let part = &data[at..data.len().min(at + PART)];
        match send(part) {
            Some(0) => {
                if now().wrapping_sub(last) >= PATIENCE_MS {
                    return false;
                }
                rest();
            }
            Some(n) if n <= part.len() => {
                at += n;
                last = now();
            }
            _ => return false,
        }
    }
    !data.is_empty()
}
