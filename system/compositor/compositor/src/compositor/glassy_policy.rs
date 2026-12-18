//! Glassy status bits published in the uisys display header. Availability
//! means the active physical driver rendered the full shader probe correctly.
pub const ACTIVE: u32 = 3;

pub fn state(mode: u32, verified: bool) -> u32 {
    match (verified, mode) {
        (false, _) => 0,
        (true, 0 | 2) => ACTIVE,
        (true, _) => 1,
    }
}

pub fn accepted(mode: u32, verified: bool) -> Option<u32> {
    (mode <= 1 || (mode == 2 && verified)).then_some(mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unavailable_blocks_saved_and_requested_on() {
        for mode in [0, 1, 2, 3, u32::MAX] {
            assert_eq!(state(mode, false), 0);
        }
        assert_eq!(accepted(2, false), None);
        assert_eq!(accepted(0, false), Some(0));
        assert_eq!(accepted(1, false), Some(1));
    }

    #[test]
    fn automatic_tracks_verified_hardware_and_respects_off() {
        for verified in [false, true, false, true] {
            assert_eq!(state(0, verified), if verified { ACTIVE } else { 0 });
            assert_eq!(state(1, verified), u32::from(verified));
            assert_eq!(state(2, verified), state(0, verified));
            assert_eq!(accepted(2, verified), verified.then_some(2));
            assert_eq!(accepted(u32::MAX, verified), None);
        }
    }
}
