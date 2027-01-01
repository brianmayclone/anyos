//! Angles in thousandths clockwise from noon. Coordinates in 1/64 pixels.
pub struct Ring {
    centre: i32,
    radius: i32,
    half: i32,
    start: (i32, i32),
    end: (i32, i32),
    sweep: u32,
}

// Bhaskara's approximation, evaluated only twice per endpoint.
fn sine(t: u32, radius: i32) -> i32 {
    let a = (t % 500) as i64;
    let product = a * (500 - a);
    let value = (16 * product * radius as i64 / (1250000 - 4 * product)) as i32;
    if t % 1000 >= 500 {
        -value
    } else {
        value
    }
}

impl Ring {
    pub fn new(size: u32, start: u32, sweep: u32) -> Self {
        let centre = size as i32 * 32;
        let half = (centre / 10).max(46);
        let radius = centre - half - 32;
        let point = |t| (sine(t, radius), -sine(t + 250, radius));
        Self {
            centre,
            radius,
            half,
            start: point(start),
            end: point(start + sweep),
            sweep,
        }
    }

    pub fn alpha(&self, x: u32, y: u32) -> u32 {
        let p = (
            x as i32 * 64 + 32 - self.centre,
            y as i32 * 64 + 32 - self.centre,
        );
        let norm = |(x, y): (i32, i32)| x as i64 * x as i64 + y as i64 * y as i64;
        let r2 = norm(p);
        let inner = (self.radius - self.half - 32).max(0) as i64;
        if r2 < inner * inner || r2 > norm((self.centre, 0)) {
            return 0;
        }
        let track = (self.half + 32 - (r2.isqrt() as i32 - self.radius).abs()).clamp(0, 64);
        if track == 0 {
            return 0;
        }
        let cross =
            |a: (i32, i32), b: (i32, i32)| a.0 as i64 * b.1 as i64 - a.1 as i64 * b.0 as i64;
        let a = cross(self.start, p) >= 0;
        let b = cross(p, self.end) >= 0;
        let ink = if self.sweep == 0 {
            0
        } else if self.sweep == 1000 || (a && b) || (self.sweep > 500 && (a || b)) {
            track
        } else {
            let dist = |q: (i32, i32)| norm((p.0 - q.0, p.1 - q.1));
            (self.half + 32 - dist(self.start).min(dist(self.end)).isqrt() as i32).clamp(0, track)
        };
        ((track * 46 + ink * 209) / 64) as u32
    }
}

/// A ring over a faint track. Angles in thousandths clockwise from noon.
pub fn draw(surface: &crate::draw::Surface, x: i32, y: i32, size: u32, color: u32, start: u32, sweep: u32) {
    let ring = Ring::new(size, start, sweep);
    for j in 0..size {
        for i in 0..size {
            let alpha = ring.alpha(i, j);
            if alpha != 0 {
                crate::draw::blend_at(
                    surface,
                    x + i as i32,
                    y + j as i32,
                    (color & 0xFFFFFF) | ((alpha * (color >> 24) / 255) << 24),
                );
            }
        }
    }
}
