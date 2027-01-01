//! Label state shared by the client and renderer. Existing horizontal-only
//! states keep their native vertical defaults.
const TOP: u32 = 4;
const MIDDLE: u32 = 8;

pub fn explicit(horizontal: u32, middle: bool) -> u32 {
    horizontal | if middle { MIDDLE } else { TOP }
}

pub fn decode(state: u32) -> (u32, bool) {
    match state & (TOP | MIDDLE) {
        TOP => (state & 3, false),
        MIDDLE => (state & 3, true),
        _ => (state, matches!(state, 1 | 2)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_defaults_and_explicit_axes() {
        for horizontal in 0..=2 {
            assert_eq!(decode(horizontal), (horizontal, horizontal != 0));
            for middle in [false, true] {
                assert_eq!(decode(explicit(horizontal, middle)), (horizontal, middle));
            }
        }
    }
}
