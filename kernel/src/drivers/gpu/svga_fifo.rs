//! SVGA FIFO positions are aligned byte offsets into the mapped BAR.
//! Leave one word unused to distinguish a full FIFO from an empty one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Error {
    Invalid,
    Busy,
}

pub(super) fn plan(
    mapped: u32,
    min: u32,
    max: u32,
    next: u32,
    stop: u32,
    words: usize,
) -> Result<u32, Error> {
    if min == 0
        || max > mapped
        || (min | max | next | stop) & 3 != 0
        || !(min..max).contains(&next)
        || !(min..max).contains(&stop)
        || words == 0
        || words >= ((max - min) / 4) as usize
    {
        return Err(Error::Invalid);
    }
    let bytes = words as u32 * 4;
    let tail = max - next;
    let free = if next < stop {
        stop - next
    } else {
        tail + (stop - min)
    };
    if bytes >= free {
        return Err(Error::Busy);
    }
    Ok(if bytes < tail {
        next + bytes
    } else {
        min + (bytes - tail)
    })
}

/// SVGA3D packets have a command ID and payload length in bytes.
/// Validate every packet before publishing any part of the batch.
pub(super) fn valid_3d(mut words: &[u32], min_id: u32, max_id: u32) -> bool {
    if words.is_empty() {
        return false;
    }
    while !words.is_empty() {
        let [id, len, rest @ ..] = words else {
            return false;
        };
        if !(min_id..=max_id).contains(id) {
            return false;
        }
        let Some(next) = rest.get((*len as usize).div_ceil(4)..) else {
            return false;
        };
        words = next;
    }
    true
}
