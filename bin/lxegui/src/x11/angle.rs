// SPDX-License-Identifier: MIT
// Reduce to the nearest quadrant before evaluating sin/cos. The argument
// of both series is at most pi/4, also for negative and multi-turn angles.
pub(super) fn sin_cos(degrees: f64) -> (f64, f64) {
    let d = degrees % 360.;
    let q = ((d + 45.0f64.copysign(d)) / 90.) as i32;
    let x = (d - q as f64 * 90.) * (core::f64::consts::PI / 180.);
    let (mut s, mut c) = (x, 1.);
    let (mut ds, mut dc) = (s, c);
    for k in 1..=8 {
        let n = 2. * k as f64;
        ds *= -x * x / (n * (n + 1.));
        dc *= -x * x / (n * (n - 1.));
        s += ds;
        c += dc;
    }
    match q & 3 {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}
