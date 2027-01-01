//! Support under a figure. The body spans several triangles, while each
//! heel and hoof rests on a much smaller part of the visible ground.
use super::skin::Stand;
use crate::math::*;

pub(super) struct Ground<'a> {
    /// Rise per metre to the right and back in the unpitched frame.
    pub grade: [f32; 2],
    /// Soft turf under the feet, never a hard floor.
    pub turf: bool,
    height: &'a dyn Fn(f32, f32) -> f32,
}

impl<'a> Ground<'a> {
    pub fn sample(on: &Stand, height: &'a dyn Fn(f32, f32) -> f32) -> Self {
        let w = 0.14 * on.size;
        let l = 0.36 * on.size;
        let at = |x, z| {
            let p = add(on.pos, on.turn.apply([x, 0.0, z]));
            height(p[0], p[2])
        };
        let [a, b, c, d] = [at(-w, -l), at(w, -l), at(-w, l), at(w, l)];
        let grade = [
            ((b - a) + (d - c)) / (4.0 * w),
            ((c - a) + (d - b)) / (4.0 * l),
        ];
        Self {
            grade,
            height,
            turf: false,
        }
    }

    pub fn body(&self, on: &Stand) -> Stand {
        let [x, z] = self.grade;
        let up = normalize([-x, 1.0, -z]);
        let back = normalize([0.0, z, 1.0]);
        let turn = Turn([cross(up, back), up, back].map(|v| on.turn.apply(v)));
        Stand { turn, ..*on }
    }

    /// The same lean around a point `high` above the ground, so that hips and
    /// shoulders stay above the feet and legs stand upright on any slope.
    pub fn back(&self, on: &Stand, high: f32) -> Stand {
        let leant = self.body(on);
        let h = high * on.size;
        let pos = sub(add(on.pos, [0.0, h, 0.0]), leant.turn.apply([0.0, h, 0.0]));
        Stand { pos, ..leant }
    }

    pub fn foot(&self, on: &Stand, offset: V3) -> Stand {
        let [x, _, z] = add(on.pos, on.turn.apply(scale(offset, on.size)));
        let h = self.height;
        let r = 0.06 * on.size;
        let up = normalize([
            h(x - r, z) - h(x + r, z),
            2.0 * r,
            h(x, z - r) - h(x, z + r),
        ]);
        let right = normalize(cross(up, on.turn.0[2]));
        let turn = Turn([right, up, cross(right, up)]);
        Stand {
            pos: [x, h(x, z), z],
            turn,
            ..*on
        }
    }
}

/// Fit the ordinary ten-float moving mesh in world space. Keep the existing
/// gait (including the height of a swinging foot) and all worn layers together.
/// The central differences average the two sides of a triangle boundary.
pub(crate) fn fit(mesh: &mut [f32], origin: V3, hip: Option<f32>, height: &dyn Fn(f32, f32) -> f32) {
    let [x, y, z] = origin;
    let r = 0.30;
    let dx = (height(x + r, z) - height(x - r, z)) / (2. * r);
    let dz = (height(x, z + r) - height(x, z - r)) / (2. * r);
    let up = normalize([-dx, 1., -dz]);
    // Shortest rotation between world up and surface normal. There is no
    // preferred axis, even as the gradient crosses zero.
    let rotate = |p: V3| {
        let q = p[1] - (p[0] * up[0] + p[2] * up[2]) / (1. + up[1]);
        [
            p[0] + q * up[0],
            p[1] * up[1] - p[0] * up[0] - p[2] * up[2],
            p[2] + q * up[2],
        ]
    };
    // Tilt about the pelvis, not the soles. At forty degrees a shoulder
    // would otherwise move over half a metre away from its supporting leg.
    let centre = [0., hip.unwrap_or(0.), 0.];
    let shift = sub(centre, rotate(centre));
    for v in mesh.chunks_exact_mut(crate::mesh::FLOATS_PER_VERTEX) {
        let p = sub([v[0], v[1], v[2]], origin);
        let n = [v[6], v[7], v[8]];
        let (mut body, normal, blend) = if let Some(h) = hip {
            let blend = ((p[1] / h - 0.12) / 0.77).clamp(0., 1.);
            (add(rotate(p), shift), rotate(n), blend)
        } else {
            // Keep the hips over the stance and lean uphill from the waist.
            let lean = (p[1] - 0.9).max(0.) * 0.13;
            let body = [p[0] + dx * lean, p[1], p[2] + dz * lean];
            let normal = if lean > 0. {
                normalize([n[0], n[1] - 0.13 * (dx * n[0] + dz * n[2]), n[2]])
            } else {
                n
            };
            (body, normal, (p[1] / 0.55).clamp(0., 1.))
        };
        let mut normal = normal;
        if blend < 1. {
            let w = blend * blend * (3. - 2. * blend);
            let foot = [p[0], p[1] + height(v[0], v[2]) - y, p[2]];
            body = add(scale(foot, 1. - w), scale(body, w));
            let sole = [n[0] - dx * n[1], n[1], n[2] - dz * n[1]];
            normal = normalize(add(scale(sole, 1. - w), scale(normal, w)));
        }
        v[..3].copy_from_slice(&add(origin, body));
        v[6..9].copy_from_slice(&normal);
    }
}

/// Keep a held bow, lantern or load in its original frame.
pub(super) fn legs(mesh: &mut [f32], origin: V3, height: &dyn Fn(f32, f32) -> f32) {
    for v in mesh.chunks_exact_mut(crate::mesh::FLOATS_PER_VERTEX) {
        let t = ((v[1] - origin[1]) / 0.48).clamp(0., 1.);
        if t < 1. {
            v[1] += (height(v[0], v[2]) - origin[1]) * (1. - t * t * (3. - 2. * t));
        }
    }
}
