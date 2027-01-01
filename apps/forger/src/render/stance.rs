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
        Self { grade, height, turf: false }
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
