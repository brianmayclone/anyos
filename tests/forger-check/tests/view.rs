//! Nobody sees through the rock beside a hole they have dug.
mod common;

use common::lands;
use forger_check::block;
use forger_check::gait::EYE_HEIGHT;
use forger_check::math::V3;
use forger_check::relief::{self, Tread};
use forger_check::world::World;

/// Half the width of a player, and their height, see apps/forger/src/player.rs.
const BODY: [f32; 2] = [0.3, 1.8];
/// Nothing closer than this is drawn, see `NEAR` in apps/forger/src/render/post.rs.
const NEAR: f32 = 0.1;

/// Whether some direction of view cuts into the land before it is drawn.
fn cuts(world: &World, eye: V3) -> bool {
    // Running widens the view.
    let up = ((70.0f32 * 1.09).to_radians() * 0.5).tan();
    // The widest windows show the most beside the middle.
    let side = up * 21.0 / 9.0;
    (0..16).flat_map(|i| [-1.2f32, -0.6, 0.0, 0.6, 1.2].map(|pitch| (i as f32 * core::f32::consts::TAU / 16.0, pitch))).any(|(yaw, pitch)| {
        let ((sy, cy), (sp, cp)) = (yaw.sin_cos(), pitch.sin_cos());
        let (ahead, right, over) = ([sy * cp, -sp, -cy * cp], [cy, 0.0, sy], [sy * sp, cp, -cy * sp]);
        [(-side, -up), (side, -up), (-side, up), (side, up)].into_iter().any(|(a, b)| relief::buried(world, [0, 1, 2].map(|k| eye[k] + NEAR * (ahead[k] + right[k] * a + over[k] * b))).is_some())
    })
}

#[test]
fn rock_beside_a_hole_stays_closed() {
    let (mut stood, mut open) = (0, Vec::new());
    for (seed, land) in lands() {
        let mut world = World::with_land(seed, land);
        for i in 0..24 {
            let (x, z) = (i * 37 % 200 - 100, i * 53 % 200 - 100);
            world.ensure_chunks_around(x, z, 2);
            let y = world.natural(x, z);
            if y < 5 || world.get_block(x, y + 1, z) != block::AIR {
                continue;
            }
            for y in y - 1..=y {
                world.set_block(x, y, z, block::AIR);
            }
            let from = [x as f32 + 0.5, y as f32 - 1.0, z as f32 + 0.5];
            for k in 0..19 * 19 * 3 {
                let to = [x as f32 + 0.05 + (k % 19) as f32 * 0.05, from[1] + (k / 361) as f32 * 0.5, z as f32 + 0.05 + (k / 19 % 19) as f32 * 0.05];
                let eye = [to[0], to[1] + EYE_HEIGHT, to[2]];
                if !relief::room(&world, to, BODY) || relief::tread(&world, from, to) == Tread::Wall || relief::buried(&world, eye).is_some() {
                    continue;
                }
                stood += 1;
                if cuts(&world, relief::aside(&world, eye)) {
                    open.push((seed, land, to));
                }
            }
        }
    }
    assert!(stood > 5000, "only {stood} places");
    assert!(open.is_empty(), "{} of {stood} places look through the rock, such as {:?}", open.len(), &open[..open.len().min(5)]);
}
