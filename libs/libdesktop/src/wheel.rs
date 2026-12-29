//! Optional physical content position in the last word of EVT_MOUSE_SCROLL.
//! Zero is the original event without a position. Bit 31 is pointer lock.
const POSITION: u32 = 1 << 30;
const LIMIT: u32 = 1 << 15;

pub fn encode(x: i32, y: i32) -> u32 {
    if (x as u32) < LIMIT && (y as u32) < LIMIT {
        POSITION | x as u32 | ((y as u32) << 15)
    } else {
        0
    }
}

pub fn decode(word: u32) -> Option<(u32, u32)> {
    if word >> 30 != 1 {
        return None;
    }
    Some((word & (LIMIT - 1), (word >> 15) & (LIMIT - 1)))
}

#[test]
fn wheel_position_does_not_alias_legacy_or_locked_events() {
    assert_eq!(decode(0), None);
    assert_eq!(decode(1 << 31), None);
    assert_eq!(decode(u32::MAX), None);
    for (x, y) in [(0, 0), (458, 420), (32767, 32767)] {
        assert_eq!(decode(encode(x, y)), Some((x as u32, y as u32)));
    }
    for (x, y) in [(-1, 0), (0, -1), (32768, 0), (0, 32768)] {
        assert_eq!(encode(x, y), 0);
    }
}
