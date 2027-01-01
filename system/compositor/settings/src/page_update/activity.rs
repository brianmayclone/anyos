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
// Four neighbours weigh in, so the edges stay smooth between the quarter turns.
pub fn rotate(src: &[u32], dst: &mut [u32], side: usize, frame: usize, color: u32) {
    const COS: [i32; 16] = [1024, 946, 724, 392, 0, -392, -724, -946,
                            -1024, -946, -724, -392, 0, 392, 724, 946];
    let (c, s) = (COS[frame % 16], COS[(frame + 12) % 16]);
    let n = side as i32;
    let alpha = |x: i32, y: i32| if (0..n).contains(&x) && (0..n).contains(&y) {
        src[(y * n + x) as usize] >> 24
    } else { 0 };
    for (i, out) in dst.iter_mut().enumerate() {
        let x = 2 * (i as i32 % n) + 1 - n;
        let y = 2 * (i as i32 / n) + 1 - n;
        // Distance from the centre of the first pixel, in 1/256 pixel.
        let u = ((n * 1024 + c * x + s * y) >> 3) - 128;
        let v = ((n * 1024 - s * x + c * y) >> 3) - 128;
        let (px, py, fx, fy) = (u >> 8, v >> 8, (u & 255) as u32, (v & 255) as u32);
        let top = alpha(px, py) * (256 - fx) + alpha(px + 1, py) * fx;
        let bottom = alpha(px, py + 1) * (256 - fx) + alpha(px + 1, py + 1) * fx;
        let a = (top * (256 - fy) + bottom * fy + (1 << 15)) >> 16;
        *out = if a == 0 { 0 } else { a << 24 | (color & 0xffffff) };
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

    #[test]
    fn edges_stay_smooth_between_the_quarter_turns() {
        // The left half is filled. Turned by 45 degrees its edge crosses pixels.
        let src: [u32; 256] = core::array::from_fn(|i| if i % 16 < 8 { 0xff000000 } else { 0 });
        let mut dst = [0; 256];
        rotate(&src, &mut dst, 16, 2, 0x0a84ff);
        let partial = |p: &&u32| !matches!(**p >> 24, 0 | 255);
        assert!(dst.iter().filter(partial).count() >= 16);
        assert!(dst.iter().all(|p| *p == 0 || *p & 0xffffff == 0x0a84ff));
        rotate(&src, &mut dst, 16, 4, 0);
        assert_eq!(dst.iter().filter(partial).count(), 0);
    }
}
