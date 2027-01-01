//! Cracks in a block that somebody breaks. They grow from where the tool
//! meets it and lie on the picture of the block, however that is shaped.

use alloc::vec::Vec;

use crate::math::*;

/// Floats of a corner in a mesh.
const N: usize = 10;
/// Half the width of a crack where it begins.
const WIDE: f32 = 0.009;
/// Gap to the surface, so that both never share a depth.
const ABOVE: f32 = 0.003;
/// Cracks from the middle, and the pieces of each.
const ARMS: usize = 6;
const PIECES: usize = 9;

type Flat = [f32; 2];

/// The side of a block that somebody works on.
pub struct Surface {
    triangles: Vec<[V3; 3]>,
    /// Axis that the side looks along, and where it was met.
    axis: usize,
    met: V3,
    cell: [i32; 3],
}

/// A piece of a crack: both ends, half the width there, and when it opens.
struct Piece {
    ends: [Flat; 2],
    wide: Flat,
    from: f32,
}

fn across(axis: usize) -> [usize; 2] {
    [(axis + 1) % 3, (axis + 2) % 3]
}

fn facing(t: &[V3; 3]) -> V3 {
    normalize(cross(sub(t[1], t[0]), sub(t[2], t[0])))
}

/// The part of a shape that is left of a line.
fn cut(shape: &[Flat], a: Flat, b: Flat) -> Vec<Flat> {
    let side = |p: Flat| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let mut out = Vec::with_capacity(shape.len() + 1);
    for (i, &p) in shape.iter().enumerate() {
        let q = shape[(i + 1) % shape.len()];
        let (s, t) = (side(p), side(q));
        if s >= 0.0 {
            out.push(p);
        }
        if (s > 0.0 && t < 0.0) || (s < 0.0 && t > 0.0) {
            let k = s / (s - t);
            out.push([p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k]);
        }
    }
    out
}

impl Surface {
    /// What a look meets first of a block, in the mesh of its chunk.
    pub fn new(vertices: &[f32], cell: [i32; 3], eye: V3, look: V3) -> Option<Self> {
        let low = cell.map(|v| v as f32);
        let near: Vec<[V3; 3]> = vertices
            .chunks_exact(3 * N)
            .map(|t| core::array::from_fn(|i| [t[i * N], t[i * N + 1], t[i * N + 2]]))
            .filter(|t: &[V3; 3]| (0..3).all(|k| t.iter().any(|p| p[k] > low[k] - 0.3) && t.iter().any(|p| p[k] < low[k] + 1.3)))
            .collect();
        let (mut first, mut found) = (f32::MAX, None);
        for t in &near {
            let n = facing(t);
            let down = dot(n, look);
            if down > -1e-3 {
                continue;
            }
            let far = dot(sub(t[0], eye), n) / down;
            let p = add(eye, scale(look, far));
            let inside = (0..3).all(|i| dot(cross(sub(t[(i + 1) % 3], t[i]), sub(p, t[i])), n) >= -1e-4);
            if inside && far > 0.0 && far < first {
                (first, found) = (far, Some((n, p)));
            }
        }
        let (n, met) = found?;
        // A surface beside the block hides it here.
        if (0..3).any(|k| met[k] < low[k] - 0.3 || met[k] > low[k] + 1.3) {
            return None;
        }
        let axis = (0..3).fold(0, |best, k| if n[k].abs() > n[best].abs() { k } else { best });
        let [u, v] = across(axis);
        let triangles = near.into_iter().filter(|t| {
            let on = |k: usize| t.iter().any(|p| p[k] > low[k] + 0.01) && t.iter().any(|p| p[k] < low[k] + 0.99);
            facing(t)[axis] * n[axis] > 0.06 && on(u) && on(v)
        });
        Some(Self { triangles: triangles.collect(), axis, met, cell })
    }

    fn pieces(&self) -> Vec<Piece> {
        let [u, v] = across(self.axis);
        let [x, y, z] = self.cell;
        let mut random = Random((x.wrapping_mul(7919) ^ y.wrapping_mul(104_729) ^ z.wrapping_mul(1_299_709)) as u32 | 1);
        (0..8).for_each(|_| _ = random.unit());
        let mut out = Vec::new();
        let middle = [self.met[u], self.met[v]];
        for arm in 0..ARMS {
            let begin = (arm as f32 + random.unit() * 0.7) / ARMS as f32 * 2.0 * core::f32::consts::PI;
            let long = 0.45 + random.unit() * 0.75;
            out_arm(&mut out, &mut random, middle, begin, long, [0.0, 1.0], true);
        }
        out
    }

    /// Triangles of the cracks after a part of the work, each with the way it
    /// looks.
    pub fn open(&self, part: f32, mut draw: impl FnMut([V3; 3], V3)) {
        let (k, [u, v]) = (self.axis, across(self.axis));
        let low = [self.cell[u] as f32, self.cell[v] as f32];
        let pieces = self.pieces();
        for t in &self.triangles {
            let n = facing(t);
            let flat = t.map(|p| [p[u], p[v]]);
            // Seen along the axis some go around the other way.
            let [a, b, c] = if n[k] > 0.0 { flat } else { [flat[0], flat[2], flat[1]] };
            for piece in &pieces {
                let grown = ((part - piece.from) * PIECES as f32).clamp(0.0, 1.0);
                if grown <= 0.0 {
                    continue;
                }
                let [p, q] = piece.ends;
                let q = [p[0] + (q[0] - p[0]) * grown, p[1] + (q[1] - p[1]) * grown];
                let way = [q[0] - p[0], q[1] - p[1]];
                let long = sqrt(way[0] * way[0] + way[1] * way[1]).max(1e-5);
                let side = [-way[1] / long, way[0] / long];
                // Older cracks gape wider.
                let gape = 0.45 + 0.55 * ((part - piece.from) * 1.6).clamp(0.0, 1.0);
                let [w, e] = piece.wide.map(|w| w * gape);
                let strip = [[p[0] - side[0] * w, p[1] - side[1] * w], [q[0] - side[0] * e, q[1] - side[1] * e], [q[0] + side[0] * e, q[1] + side[1] * e], [p[0] + side[0] * w, p[1] + side[1] * w]];
                let mut shape = strip.to_vec();
                let edge = [low, [low[0] + 1.0, low[1]], [low[0] + 1.0, low[1] + 1.0], [low[0], low[1] + 1.0]];
                for (a, b) in [(a, b), (b, c), (c, a)].into_iter().chain((0..4).map(|i| (edge[i], edge[(i + 1) % 4]))) {
                    shape = cut(&shape, a, b);
                }
                let lift = |f: &Flat| {
                    let mut at = [0.0; 3];
                    (at[u], at[v]) = (f[0], f[1]);
                    at[k] = t[0][k] - ((f[0] - t[0][u]) * n[u] + (f[1] - t[0][v]) * n[v]) / n[k];
                    add(at, scale(n, ABOVE))
                };
                for i in 2..shape.len() {
                    let (p, q, r) = (lift(&shape[0]), lift(&shape[i - 1]), lift(&shape[i]));
                    // Steep things beside the block lead away from it.
                    if [p, q, r].iter().any(|at| (at[k] - self.cell[k] as f32 - 0.5).abs() > 0.8) {
                        continue;
                    }
                    draw(if n[k] > 0.0 { [p, q, r] } else { [p, r, q] }, n);
                }
            }
        }
    }
}

/// A jagged crack from a place on. It forks, its forks do not.
fn out_arm(out: &mut Vec<Piece>, random: &mut Random, mut at: Flat, mut way: f32, long: f32, [from, to]: Flat, forks: bool) {
    let first = if forks { WIDE } else { WIDE * 0.6 };
    for i in 0..PIECES {
        let (k, next) = (i as f32 / PIECES as f32, (i + 1) as f32 / PIECES as f32);
        let bend = way + (random.unit() - 0.5) * 1.5;
        let (s, c) = sin_cos(bend);
        let step = long / PIECES as f32 * (0.7 + 0.6 * random.unit());
        let end = [at[0] + c * step, at[1] + s * step];
        let begins = from + (to - from) * k;
        out.push(Piece { ends: [at, end], wide: [first * (1.0 - k * 0.85), first * (1.0 - next * 0.85)], from: begins });
        if forks && i > 0 && random.unit() < 0.4 {
            let side = if random.unit() < 0.5 { -0.9 } else { 0.9 };
            out_arm(out, random, end, way + side, long * 0.45, [begins + 1.0 / PIECES as f32, 1.0], false);
        }
        way += (random.unit() - 0.5) * 0.35;
        at = end;
    }
}

#[cfg(test)]
fn quad(corners: [V3; 4]) -> Vec<f32> {
    [0, 1, 2, 0, 2, 3].iter().flat_map(|&i| { let p: V3 = corners[i]; [p[0], p[1], p[2], 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0] }).collect()
}

#[test]
fn cracks_grow_and_stay_on_their_block() {
    // A merged wall of three blocks that looks at us, and the same bent.
    let level = quad([[0.0, 0.0, 1.0], [3.0, 0.0, 1.0], [3.0, 1.0, 1.0], [0.0, 1.0, 1.0]]);
    let bent = quad([[1.1, 0.1, 0.8], [2.0, 0.0, 1.1], [1.9, 0.9, 0.9], [1.0, 1.0, 1.0]]);
    for mesh in [level, bent] {
        let on = Surface::new(&mesh, [1, 0, 0], [1.4, 0.6, 3.0], [0.0, 0.0, -1.0]).unwrap();
        let size = |part: f32| {
            let mut sum = 0.0;
            on.open(part, |t, n| {
                let all = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                // They look where the surface looks and never leave the block.
                assert!(dot(all, n) > -1e-7 && n[2] > 0.5);
                assert!(t.iter().all(|p| (0.99..2.01).contains(&p[0]) && (-0.01..1.01).contains(&p[1])));
                let off = on.triangles.iter().map(|s| (dot(sub(t[0], s[0]), facing(s)) - ABOVE).abs()).fold(f32::MAX, f32::min);
                assert!(off < 1e-3, "{off}");
                sum += length(all) * 0.5;
            });
            sum
        };
        let sizes = [0.0, 0.2, 0.5, 0.99].map(size);
        assert!(sizes[0] == 0.0 && sizes.windows(2).all(|s| s[1] > s[0]) && sizes[3] < 0.12, "{sizes:?}");
    }
}

#[test]
fn cracks_need_something_to_be_in() {
    let wall = quad([[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]]);
    let see = |cell, look| Surface::new(&wall, cell, [0.5, 0.5, 3.0], look).is_some();
    assert!(see([0, 0, 0], [0.0, 0.0, -1.0]) && !see([0, 0, 0], [0.0, 0.0, 1.0]) && !see([5, 0, 0], [0.0, 0.0, -1.0]));
}
