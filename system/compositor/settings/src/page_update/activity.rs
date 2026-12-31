//! The main action never depends on other, optional update offers.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Busy,
    Check,
    Restart,
}

pub fn action(busy: bool, restart: bool) -> Action {
    match (busy, restart) {
        (true, _) => Action::Busy,
        (false, true) => Action::Restart,
        (false, false) => Action::Check,
    }
}

// One clockwise turn in 1.6 seconds on the updater's 100 ms timer.
// Sample the original monochrome mask at every angle to avoid accumulating blur.
pub fn rotate(src: &[u32], dst: &mut [u32], side: usize, frame: usize, color: u32) {
    const COS: [i32; 16] = [1024, 946, 724, 392, 0, -392, -724, -946,
                            -1024, -946, -724, -392, 0, 392, 724, 946];
    let (c, s) = (COS[frame % 16], COS[(frame + 12) % 16]);
    let n = side as i32;
    for (i, out) in dst.iter_mut().enumerate() {
        let x = 2 * (i as i32 % n) + 1 - n;
        let y = 2 * (i as i32 / n) + 1 - n;
        let u = (n * 1024 + c * x + s * y) >> 11;
        let v = (n * 1024 - s * x + c * y) >> 11;
        *out = if (0..n).contains(&u) && (0..n).contains(&v) {
            (src[(v * n + u) as usize] & 0xff000000) | (color & 0xffffff)
        } else { 0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_waits_for_the_queue_and_replaces_check() {
        assert_eq!(action(true, false), Action::Busy);
        assert_eq!(action(true, true), Action::Busy);
        assert_eq!(action(false, true), Action::Restart);
        assert_eq!(action(false, false), Action::Check);
    }

    #[test]
    fn arrows_turn_clockwise_and_return_to_the_original_mask() {
        let mut src = [0; 36];
        src[2] = 0xff000000;
        let mut dst = [0; 36];
        rotate(&src, &mut dst, 6, 4, 0);
        assert_eq!(dst[2 * 6 + 5], 0xff000000);
        rotate(&src, &mut dst, 6, 16, 0);
        assert_eq!(dst, src);
    }
}
