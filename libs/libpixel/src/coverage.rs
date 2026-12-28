//! Quarter circle in a pixel-aligned bounding box, shared by decorated
//! windows, transparent dock surfaces and the software renderer.

/// Return coverage in 64ths of a pixel. Both axes count inwards from
/// the outside corner. Only pixels straddling the arc require sampling.
#[inline]
pub fn samples(x: i32, y: i32, radius: i32) -> u32 {
    if x >= radius || y >= radius {
        return 64;
    }
    disc_samples(x, y, radius * 2)
}

/// Coordinates count inwards from the bounding square. Mirroring each
/// pixel to its nearest edge retains half-pixel centres for odd diameters.
#[inline]
pub fn disc_samples(x: i32, y: i32, diameter: i32) -> u32 {
    let x = x.min(diameter - 1 - x);
    let y = y.min(diameter - 1 - y);
    let dx = (diameter - x * 2) as i64;
    let dy = (diameter - y * 2) as i64;
    let sq = |n: i64| n * n;
    let r2 = sq(diameter as i64);
    if sq(dx) + sq(dy) <= r2 {
        return 64;
    }
    if sq((dx - 2).max(0)) + sq((dy - 2).max(0)) >= r2 {
        return 0;
    }
    // Pixel centres of an 8x8 grid, in sixteenths of a display pixel.
    let mut count = 0;
    for i in 0..8 {
        let limit = 64 * r2 - sq(8 * dx - 1 - 2 * i);
        for j in 0..8 {
            count += u32::from(sq(8 * dy - 1 - 2 * j) <= limit);
        }
    }
    count
}

/// X positions of the first potentially covered and first completely
/// covered pixel. The two intersections are with the near and far edge
/// of the scanline, so even large radii need only O(radius) samples.
#[inline]
pub fn span(y: i32, radius: i32) -> (i32, i32) {
    let r = radius as i64;
    let far = r - y as i64;
    let near = far - 1;
    let start = r - ((r * r - near * near - 1).isqrt() + 1);
    let solid = r - (r * r - far * far).isqrt();
    (start as i32, solid as i32)
}
