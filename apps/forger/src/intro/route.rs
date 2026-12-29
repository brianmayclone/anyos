//! A travelling shot for each sentence, anchored to this railway's actual stops.

use crate::math::{add, scale, sin_cos, sub, V3};
use crate::world::World;

#[derive(Clone, Copy)]
pub struct Shot {
    from: V3,
    to: V3,
    first: V3,
    last: V3,
}

impl Shot {
    pub fn view(&self, fraction: f32) -> (V3, V3) {
        let t = fraction.clamp(0.0, 1.0);
        let ease = t * t * (3.0 - 2.0 * t);
        let travel = |a, b| add(a, scale(sub(b, a), ease));
        (travel(self.from, self.to), travel(self.first, self.last))
    }
}

pub fn shots(world: &World, eye: V3, yaw: f32) -> Option<[Shot; 7]> {
    let home = world.lines.home()?;
    let center = |[x, y, z]: [i32; 3]| [x as f32 + 0.5, y as f32, z as f32 + 0.5];
    let station = center(home);
    let at = |p| add(station, p);
    let village = -(crate::land::line::PASS as f32);
    let near = |from, to, first, last| Shot {
        from: at(from),
        to: at(to),
        first: at(first),
        last: at(last),
    };
    // The broken viaduct can run along either axis. Fly beside the gap.
    let bridge = world.lines.wounds().map(|([x, y, z], _)| {
        let along_x = world
            .lines
            .bed(x + 1, z)
            .is_some_and(|b| world.lines.planned([x + 1, b.top() + 1, z]).is_some());
        let bridge = center([x, y, z]);
        let by = |a, b| add(bridge, if along_x { [a, 11., b] } else { [b, 11., a] });
        Shot {
            from: by(-16., 13.),
            to: by(-5., 18.),
            first: bridge,
            last: bridge,
        }
    });
    let (sin, cos) = sin_cos(yaw);
    Some([
        near(
            [32., 26., 1.],
            [17., 15., 8.],
            [-9., 3., -6.],
            [0., 2., -13.],
        ),
        near([39., 2.6, 0.], [26., 2.2, 0.], [27., 0., 0.], [12., 1., 0.]),
        bridge.unwrap_or_else(|| near([26., 14., -6.], [16., 11., -7.], [6., 1., 0.], [1., 2., 0.])),
        near(
            [-0.8, 3.4, village + 21.],
            [0.6, 2.2, village + 12.],
            [2., 2., village + 10.],
            [0., 2., village],
        ),
        near([15., 3., -3.], [10., 2.2, -3.], [6., 1., 0.], [7., 1.4, 0.]),
        near([-14., 2.6, -2.7], [-6., 2.6, -2.7], [0., 2., -2.], [6., 1.8, -2.]),
        // Settle into the passenger's own view without ever moving the player.
        Shot {
            from: add(eye, [0., 8., 0.]),
            to: eye,
            first: at([53., 8., 0.]),
            last: add(eye, [sin * 16., 0., -cos * 16.]),
        },
    ])
}
