impl DrawRotation {
    /// Compose in document coordinates. A child rotates around its *own*
    /// untransformed origin before inheriting its parent's transform.
    fn around(parent: Option<Self>, ox: f32, oy: f32, angle: i32) -> Self {
        let (sin, cos) = rotation_components(angle);
        let tx = ox * (1.0 - cos) + oy * sin;
        let ty = oy * (1.0 - cos) - ox * sin;
        if let Some(p) = parent {
            let (tx, ty) = p.map(tx, ty);
            Self {
                cos: p.cos * cos - p.sin * sin,
                sin: p.sin * cos + p.cos * sin,
                tx,
                ty,
            }
        } else {
            Self { sin, cos, tx, ty }
        }
    }

    #[inline]
    pub(super) fn map(self, x: f32, y: f32) -> (f32, f32) {
        (
            self.tx + (x * self.cos - y * self.sin),
            self.ty + (x * self.sin + y * self.cos),
        )
    }

    /// The precomputed CPU sampling coefficients invert exactly the same
    /// matrix used for paint bounds and the GPU's four vertices.
    pub(super) fn inverse(self) -> Self {
        let inv = 1.0 / (self.cos * self.cos + self.sin * self.sin);
        let cos = self.cos * inv;
        let sin = -self.sin * inv;
        Self {
            cos,
            sin,
            tx: self.ty * sin - self.tx * cos,
            ty: -self.tx * sin - self.ty * cos,
        }
    }

    fn bounds(self, (x, y, w, h): (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
        if w <= 0 || h <= 0 {
            return (0, 0, 0, 0);
        }
        let (x0, y0) = (x as f32, y as f32);
        let (x1, y1) = (x0 + w as f32, y0 + h as f32);
        let (mut min_x, mut min_y) = self.map(x0, y0);
        let (mut max_x, mut max_y) = (min_x, min_y);
        for (px, py) in [self.map(x1, y0), self.map(x1, y1), self.map(x0, y1)] {
            min_x = min_x.min(px);
            max_x = max_x.max(px);
            min_y = min_y.min(py);
            max_y = max_y.max(py);
        }
        let left = raster::floor_f32(min_x);
        let top = raster::floor_f32(min_y);
        (
            left,
            top,
            raster::ceil_f32(max_x).saturating_sub(left),
            raster::ceil_f32(max_y).saturating_sub(top),
        )
    }
}

/// Reduce in integer hundredths of a degree first, so quarter turns are
/// exact even for large or negative angles. On [-pi/4, pi/4] these Taylor
/// series have less than 2e-9 truncation error and need no libm in the guest.
pub(crate) fn rotation_components(angle: i32) -> (f32, f32) {
    let a = angle.rem_euclid(36000);
    let quadrant = (a + 4500) / 9000;
    let x = f64::from(a - quadrant * 9000) * (core::f64::consts::PI / 18000.0);
    let z = x * x;
    let sin = (x
        * (1.0 + z * (-1.0 / 6.0 + z * (1.0 / 120.0 + z * (-1.0 / 5040.0 + z / 362880.0)))))
        as f32;
    let cos = (1.0
        + z * (-0.5 + z * (1.0 / 24.0 + z * (-1.0 / 720.0 + z * (1.0 / 40320.0 - z / 3628800.0)))))
        as f32;
    match quadrant % 4 {
        0 => (sin, cos),
        1 => (cos, -sin),
        2 => (-sin, -cos),
        _ => (-cos, sin),
    }
}
