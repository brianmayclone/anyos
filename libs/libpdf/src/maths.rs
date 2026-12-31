//! What `core` lacks: programs of anyOS have no `f64::sqrt` or `powf`.

pub fn root(x: f64) -> f64 {
    if !(x > 0. && x.is_finite()) {
        return 0.;
    }
    // Half the exponent is close enough for a few steps of Newton.
    let mut y = f64::from_bits((x.to_bits() >> 1) + (1023 << 51));
    for _ in 0..5 {
        y = (y + x / y) / 2.;
    }
    y
}
/// Sine and cosine of an angle in degrees.
pub fn turn(degrees: f64) -> (f64, f64) {
    let quarter = (degrees / 90. + if degrees < 0. { -0.5 } else { 0.5 }) as i64;
    let x = (degrees - quarter as f64 * 90.) * core::f64::consts::PI / 180.;
    let (mut sine, mut cosine, mut part) = (0., 0., 1.);
    for n in 0..16 {
        match n % 4 {
            0 => cosine += part,
            1 => sine += part,
            2 => cosine -= part,
            _ => sine -= part,
        }
        part *= x / (n + 1) as f64;
    }
    match quarter.rem_euclid(4) {
        0 => (sine, cosine),
        1 => (cosine, -sine),
        2 => (-sine, -cosine),
        _ => (-cosine, sine),
    }
}
