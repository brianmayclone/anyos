//! The reading glass reuses the printed triangles, including the type atlas.

use super::*;
use crate::math::TAU;

type Vertex = [f32; FLAT];

/// Clip the enlarged print to the inside of the bezel. Retain interpolated
/// texture coordinates and colours where the rim cuts through a glyph.
fn magnify(p: &mut Plates, since: usize, end: usize, center: [f32; 2], radius: f32) {
    let [width, height] = p.size;
    let origin = [2.0 * center[0] / width - 1.0, 1.0 - 2.0 * center[1] / height];
    let mut normals = [[0.0; 2]; 40];
    let step = TAU / normals.len() as f32;
    for (i, n) in normals.iter_mut().enumerate() {
        let angle = step * i as f32;
        *n = [cos(angle), sin(angle)];
    }
    let mut polygon = Vec::<Vertex>::with_capacity(normals.len() + 3);
    let mut clipped = Vec::with_capacity(normals.len() + 3);
    for start in (since..end).step_by(3 * FLAT) {
        polygon.clear();
        for v in p.v[start..start + 3 * FLAT].chunks_exact(FLAT) {
            let mut point = [0.0; FLAT];
            point.copy_from_slice(v);
            // Local coordinates in pixels keep the lens round at every aspect ratio.
            point[0] = (point[0] - origin[0]) * width * 0.5 * 1.55;
            point[1] = (point[1] - origin[1]) * height * 0.5 * 1.55;
            polygon.push(point);
        }
        if [0, 1].iter().any(|&axis| {
            polygon.iter().all(|v| v[axis] < -radius) || polygon.iter().all(|v| v[axis] > radius)
        }) {
            continue;
        }
        // Most letters lie wholly inside or outside the glass.
        if polygon.iter().any(|v| v[0] * v[0] + v[1] * v[1] > radius * radius) {
            for [nx, ny] in normals {
                clipped.clear();
                let distance = |v: Vertex| radius - nx * v[0] - ny * v[1];
                let mut a = *polygon.last().unwrap();
                let mut da = distance(a);
                for &b in &polygon {
                    let db = distance(b);
                    if (da < 0.0) != (db < 0.0) {
                        let t = da / (da - db);
                        clipped.push(core::array::from_fn(|i| mix(a[i], b[i], t)));
                    }
                    if db >= 0.0 {
                        clipped.push(b);
                    }
                    (a, da) = (b, db);
                }
                core::mem::swap(&mut polygon, &mut clipped);
                if polygon.len() < 3 {
                    break;
                }
            }
        }
        for point in &mut polygon {
            point[0] = origin[0] + 2.0 * point[0] / width;
            point[1] = origin[1] + 2.0 * point[1] / height;
        }
        for i in 2..polygon.len() {
            for point in [polygon[0], polygon[i - 1], polygon[i]] {
                p.v.extend_from_slice(&point);
            }
        }
    }
}

pub(super) fn lens(u: &mut Draw<'_>, plate: Area, since: usize, center: [f32; 2], progress: f32) {
    if progress <= 0.0 {
        return;
    }
    let end = u.p.v.len();
    let k = u.k;
    let base = [plate.x - 22.0 * k, plate.y + plate.h * 0.636];
    let t = progress.clamp(0.0, 1.0);
    let swing = sin(t * crate::math::PI);
    let glass = [mix(base[0], center[0], t), mix(base[1], center[1], t) - swing * 45.0 * k];
    let scale = k * t;
    if let Some(r)=u.p.reader.as_mut() {
        r.glass = Some([(glass[0] - plate.x) / k - 300.0, 220.0 - (glass[1] - plate.y) / k, t]);
    }
    let at = |r: f32, angle: f32| [glass[0] + cos(angle) * r * scale, glass[1] + sin(angle) * r * scale];
    let arc = |p: &mut Plates, r: f32, width: f32, start: f32, finish: f32, color: Color| {
        let steps = ((finish - start) * 10.0) as usize + 1;
        let mut a = at(r, start);
        for i in 1..=steps {
            let b = at(r, mix(start, finish, i as f32 / steps as f32));
            p.line(a, b, width * scale, color);
            a = b;
        }
    };
    arc(u.p, 94.0, 12.0, 0.0, TAU, [0.0, 0.0, 0.0, 0.24]);
    u.p.dot(glass, 90.0 * scale, [0.80, 0.52, 0.34, 1.0]);
    magnify(u.p, since, end, glass, 85.0 * scale);
    arc(u.p, 83.0, 3.0, 0.0, TAU, [0.20, 0.10, 0.05, 0.35]);
    arc(u.p, 76.0, 6.0, 3.56, 4.14, [0.85, 0.99, 1.0, 0.31]);
    arc(u.p, 76.0, 3.0, 4.20, 4.45, [0.85, 0.99, 1.0, 0.56]);
    arc(u.p, 80.0, 2.0, 0.54, 1.36, [0.69, 0.97, 1.0, 0.52]);
}
