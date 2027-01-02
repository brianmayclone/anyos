//! The surface of the water around the eye in small pieces, lifted by the
//! field of waves. The coarse surface below is covered first, see `cover`.

use alloc::vec::Vec;

use super::waves::{Waves, BLOCKS, FINE};
use crate::math::*;

/// Floats of a corner in a mesh.
const N: usize = 10;
/// Water that moves less than this is drawn as it always is.
const STILL: f32 = 0.0025;

/// Corners with their waves, and as many that lie where the eye sees the calm
/// surface, a little nearer. Those keep the coarse water from showing.
#[derive(Default)]
pub struct Sheet {
    pub vertices: Vec<f32>,
    /// Corners in each of the halves.
    pub count: usize,
    /// Pieces along a block.
    fine: i32,
    moves: Vec<bool>,
}

impl Sheet {
    pub fn new(fine: i32) -> Self {
        Self { fine, ..Default::default() }
    }

    /// `water` are the meshes of the water in the chunks around.
    pub fn build<'a>(&mut self, waves: &Waves, water: impl Iterator<Item = &'a [f32]>, eye: V3) {
        self.vertices.clear();
        self.count = 0;
        if !waves.awake() {
            return;
        }
        self.stir(waves);
        for quad in water.flat_map(|w| w.chunks_exact(6 * N)) {
            self.quad(waves, quad);
        }
        self.count = self.vertices.len() / N;
        self.vertices.extend_from_within(..);
        let half = self.count * N;
        for i in 0..self.count {
            let p: V3 = core::array::from_fn(|k| self.vertices[i * N + k]);
            let calm = p[1] - waves.at(p[0], p[2])[0];
            let covered = cover(p, eye, calm);
            self.vertices[half + i * N..half + i * N + 3].copy_from_slice(&covered);
        }
    }

    /// Which blocks move, with those beside them.
    fn stir(&mut self, waves: &Waves) {
        self.moves.clear();
        self.moves.resize((BLOCKS * BLOCKS) as usize, false);
        for (x, z) in (0..BLOCKS).flat_map(|z| (0..BLOCKS).map(move |x| (x, z))) {
            let at = |i: i32| [waves.from[0] as f32 + x as f32 + (i % FINE) as f32 / FINE as f32 + 0.125, waves.from[1] as f32 + z as f32 + (i / FINE) as f32 / FINE as f32 + 0.125];
            let moves = (0..FINE * FINE).any(|i| {
                let [h, a, b] = waves.at(at(i)[0], at(i)[1]);
                h.abs() > STILL || a.abs() + b.abs() > STILL * 4.0
            });
            if moves {
                for (a, b) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let (x, z) = (x + a, z + b);
                    if (0..BLOCKS).contains(&x) && (0..BLOCKS).contains(&z) {
                        self.moves[(z * BLOCKS + x) as usize] = true;
                    }
                }
            }
        }
    }

    fn quad(&mut self, waves: &Waves, quad: &[f32]) {
        let corner = |i: usize| &quad[i * N..(i + 1) * N];
        // The corners x + 2 z, as `emit_quad` puts them in a row.
        let (a, d, b, c) = (corner(0), corner(1), corner(2), corner(4));
        let level = |v: &[f32]| (v[1] - waves.level).abs() < 0.3 && v[7] > 0.9;
        let square = corner(3) == a && corner(5) == d && (a[2] - b[2]).abs() < 0.5 && (a[0] - c[0]).abs() < 0.5;
        if !square || ![a, b, c, d].into_iter().all(level) {
            return;
        }
        let fine = self.fine.clamp(1, FINE);
        let pieces = |from: f32, to: f32| ((floor(sqrt((to - from) * (to - from)) * fine as f32 + 0.5)).max(1)) as usize;
        let (across, along) = (pieces(a[0], b[0]), pieces(a[2], c[2]));
        let point = |s: f32, t: f32| -> [f32; N] {
            core::array::from_fn(|k| (a[k] + (b[k] - a[k]) * s) * (1.0 - t) + (c[k] + (d[k] - c[k]) * s) * t)
        };
        for (i, j) in (0..along).flat_map(|j| (0..across).map(move |i| (i, j))) {
            let share = |i: usize, of: usize| i as f32 / of as f32;
            let middle = point((i as f32 + 0.5) / across as f32, (j as f32 + 0.5) / along as f32);
            let [x, z] = [floor(middle[0]) - waves.from[0], floor(middle[2]) - waves.from[1]];
            if !(0..BLOCKS).contains(&x) || !(0..BLOCKS).contains(&z) || !self.moves[(z * BLOCKS + x) as usize] {
                continue;
            }
            for (u, w) in [(0, 0), (1, 1), (1, 0), (0, 0), (0, 1), (1, 1)] {
                let mut v = point(share(i + u, across), share(j + w, along));
                let [high, dx, dz] = waves.at(v[0], v[2]);
                v[1] += high;
                // A crest has more of the colour of the water, a hollow less. So
                // waves are seen from above as well, where little is mirrored.
                if v[5] > 0.0 {
                    v[5] = (v[5] + high * 1.1 + (dx * 0.5 - dz * 0.3) * 0.16).clamp(0.01, 1.0);
                }
                // The shader of the water adds this to how its surface lies.
                // Keep the bank fade interpolated in the middle component.
                (v[6], v[8]) = (-dx, -dz);
                self.vertices.extend_from_slice(&v);
            }
        }
    }
}

/// Where the eye sees the calm surface on its way to a point, a bit nearer.
fn cover(p: V3, eye: V3, calm: f32) -> V3 {
    let down = eye[1] - p[1];
    let part = if down > 0.01 { ((eye[1] - calm) / down).clamp(0.05, 1.0) } else { 1.0 };
    let way = scale(sub(p, eye), part);
    // The swell bends the large faces otherwise than the small ones.
    add(eye, scale(way, (0.985 - 0.1 / length(way).max(0.1)).max(0.5)))
}

#[cfg(test)]
fn surface(x0: f32, z0: f32, x1: f32, z1: f32) -> Vec<f32> {
    let at = |x: f32, z: f32| [x, 5.0, z, x - x0, 0.5, z - z0, 0.0, 1.0 + (x - x0) * 0.02, 0.0, 0.0];
    let all = [at(x0, z0), at(x1, z0), at(x0, z1), at(x1, z1)];
    [0, 3, 1, 0, 2, 3].iter().flat_map(|&i| all[i]).collect()
}

#[test]
fn the_fine_water_has_the_area_of_the_coarse_one() {
    let mut w = Waves::new();
    w.follow([0.5, 7.0, 0.5], 5.0, false, |_, _| true);
    // Calm water stays as it is.
    let coarse = surface(-16.0, -16.0, 16.0, 16.0);
    let mut sheet = Sheet::new(FINE);
    sheet.build(&w, core::iter::once(&coarse[..]), [0.5, 7.0, 0.5]);
    assert_eq!(sheet.count, 0);
    w.drop(0.0, 0.0, 0.5, 3.0);
    (0..30).for_each(|_| w.step(1.0 / 60.0));
    sheet.build(&w, core::iter::once(&coarse[..]), [0.5, 7.0, 0.5]);
    assert!(sheet.count > 1000 && sheet.vertices.len() == sheet.count * 2 * N);
    let (mut area, mut lifted) = (0.0, 0.0f32);
    for t in sheet.vertices[..sheet.count * N].chunks_exact(3 * N) {
        let p: [V3; 3] = core::array::from_fn(|i| [t[i * N], t[i * N + 1], t[i * N + 2]]);
        let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        assert!(n[1] > 0.0);
        area += n[1] * 0.5;
        lifted = p.iter().fold(lifted, |m, p| m.max((p[1] - 5.0).abs()));
        // The bank fade must survive subdivision too.
        assert!((0..3).all(|i| (t[i * N + 7] - (1.0 + (p[i][0] + 16.0) * 0.02)).abs() < 1e-4));
        // What a corner tells goes on evenly.
        assert!((0..3).all(|i| (t[i * N + 3] - p[i][0] - 16.0).abs() < 1e-3 && (t[i * N + 4] - 0.5).abs() < 1e-3));
    }
    assert!((area - sheet.moves.iter().filter(|m| **m).count() as f32).abs() < 0.01 && lifted > 0.01, "{area} {lifted}");
}

#[test]
fn the_cover_lies_before_the_calm_water_on_the_same_ray() {
    let eye = [0.0, 7.0, 0.0];
    for p in [[3.0, 4.8, 1.0], [3.0, 5.2, 1.0], [-8.0, 4.7, 6.0]] {
        let c = cover(p, eye, 5.0);
        let (a, b) = (sub(p, eye), sub(c, eye));
        assert!(length(cross(a, b)) < 1e-3 * length(a) * length(b));
        // Nearer than the point and than the calm surface on that ray.
        let calm = scale(a, (7.0 - 5.0) / (7.0 - p[1]));
        assert!(length(b) < length(a) && length(b) < length(calm));
    }
}
