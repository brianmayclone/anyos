//! Pictures of shapes, taken by the processor: icons and what the plates are
//! dressed with.

use alloc::vec;
use alloc::vec::Vec;

use super::shape::{Shape, FLOATS};
use crate::math::*;

/// Look at a shape along -z after turning it by `m`, so large that it fills
/// `full` of the picture. Every pixel is the middle of `fine` times `fine`.
pub fn take(s: &Shape, m: &M4, size: [usize; 2], fine: usize, full: f32) -> Vec<[f32; 4]> {
    let [w, h] = size.map(|v| v * fine);
    let corners: Vec<V3> = s.v.chunks_exact(FLOATS).map(|v| point(m, [v[0], v[1], v[2]])).collect();
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in &corners {
        for k in 0..2 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
    }
    let k = full * (w as f32 / (hi[0] - lo[0]).max(1e-3)).min(h as f32 / (hi[1] - lo[1]).max(1e-3));
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let mut depth = vec![f32::MIN; w * h];
    let mut raw = vec![[0f32; 4]; w * h];
    let sun = normalize([-0.5, 0.75, 0.65]);
    let clear = |v: &[f32]| v[9] >= 3.0;
    let all = || corners.chunks_exact(3).zip(s.v.chunks_exact(3 * FLOATS));
    for (t, v) in all().filter(|t| !clear(t.1)).chain(all().filter(|t| clear(t.1))) {
        let p = [t[0], t[1], t[2]].map(|p| [(p[0] - mid[0]) * k + w as f32 / 2.0, h as f32 / 2.0 - (p[1] - mid[1]) * k, p[2]]);
        let edge = |a: V3, b: V3, x: f32, y: f32| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
        let area = edge(p[0], p[1], p[2][0], p[2][1]);
        if area.abs() < 1e-3 {
            continue;
        }
        let span = |i: usize, most: usize| {
            let limit = |v: f32| (v.max(0.0) as usize).min(most - 1);
            (limit(p[0][i].min(p[1][i]).min(p[2][i])), limit(p[0][i].max(p[1][i]).max(p[2][i])))
        };
        let ((x0, x1), (y0, y1)) = (span(0, w), span(1, h));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let part = [edge(p[1], p[2], fx, fy) / area, edge(p[2], p[0], fx, fy) / area, edge(p[0], p[1], fx, fy) / area];
                if part.iter().any(|w| *w < 0.0) {
                    continue;
                }
                let z = p[0][2] * part[0] + p[1][2] * part[1] + p[2][2] * part[2];
                let i = y * w + x;
                if z <= depth[i] {
                    continue;
                }
                let normal: V3 = core::array::from_fn(|i| (0..3).map(|c| v[c * FLOATS + 3 + i] * part[c]).sum());
                let normal = normalize(direction(m, normal));
                let light = 0.45 + 0.85 * dot(normal, sun).max(0.0);
                let metal = v[9].clamp(0.0, 1.0) * if v[9] <= 1.0 { 1.0 } else { 0.0 };
                let d = dot(normal, normalize(add(sun, [0.0, 0.0, 1.0]))).max(0.0);
                let d = d * d * d * d;
                let shine = d * d * d * metal * 0.7;
                let light = if v[9] > 1.0 { 1.15 } else { light };
                if clear(v) {
                    let cover = v[9] - 3.0;
                    let old = raw[i];
                    raw[i] = core::array::from_fn(|c| if c < 3 { old[c] * (1.0 - cover) + v[6 + c] * cover * (0.6 + light * 0.4) } else { old[3].max(cover) });
                    continue;
                }
                depth[i] = z;
                // Coal must not vanish on a dark plate.
                raw[i] = [v[6] * light + shine + 0.05, v[7] * light + shine + 0.05, v[8] * light + shine + 0.05, 1.0];
            }
        }
    }
    let count = (fine * fine) as f32;
    let pixel = |i: usize| {
        let mut c = [0f32; 4];
        for f in 0..fine * fine {
            let q = raw[(i / size[0] * fine + f / fine) * w + i % size[0] * fine + f % fine];
            (0..4).for_each(|k| c[k] += q[k] / count);
        }
        let a = c[3].max(0.01);
        [c[0] / a, c[1] / a, c[2] / a, c[3]]
    };
    (0..size[0] * size[1]).map(pixel).collect()
}
