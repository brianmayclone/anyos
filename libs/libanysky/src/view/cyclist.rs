//! The newspaper round. Wheels and pedals follow distance on the delivery
//! route, so the rider also stops when the game is paused.

use super::models::Looker;
use super::motion::{pedal, Deed, Pose};
use super::shape::*;
use super::sprites::Sprites;
use super::{actors, links, scene, traffic};
use crate::math::*;
use crate::rules::World;

pub(super) fn draw(world: &World, by: &Looker, s: &mut Shape, below: &mut Sprites, signs: bool) {
    for trip in world.deliveries() {
        // No cycling for a handover on the same square.
        if trip.route.len() < 2 {
            continue;
        }
        let out = world.now < trip.until;
        let (start, end) = if out { (trip.since, trip.until) } else { (trip.until, trip.back) };
        let progress = (world.now.saturating_sub(start) as f32 / end.saturating_sub(start).max(1) as f32).min(1.0);
        let (k, dir) = if out { (progress, 1.0) } else { (1.0 - progress, -1.0) };
        let (at, turn) = traffic::along(world, &trip.route, k, dir, 0.33);
        let Some(dot) = by.dot(at, 0.7).filter(|_| !links::buried(world, at)) else { continue };
        s.dot = dot;
        links::platform(s, world, at, turn);
        let distance = (trip.route.len() - 1) as f32 * progress;
        s.within(scene::upon(world, at, turn, AXLE), |s| ride(s, distance, out));
        if !signs {
            below.below(at, turn, [0.63, 0.24], 0.66);
        }
    }
}

const AXLE: f32 = 0.145;
const RADIUS: f32 = 0.092;
const CRANK: V3 = [0.038, 0.096, 0.0];

fn ride(s: &mut Shape, distance: f32, loaded: bool) {
    let roll = -distance / RADIUS;
    for x in [-AXLE, AXLE] {
        s.within(mul(&moved([x, RADIUS, 0.0]), &turned(2, roll)), |s| {
            s.paint(RUBBER).wheel(RADIUS, 0.015, 8);
        });
    }
    s.paint(BRASS).part([7, loaded as u32, 0, 0, 0], false, |s| frame(s, loaded));
    let angle = roll * 0.5;
    for side in [-1.0, 1.0] {
        let foot = pedal(angle, side);
        s.paint(BRASS).tube(CRANK, foot, 0.006, 0.005, 5);
        s.paint(IRON).block(add(foot, [0.0, -0.004, 0.0]), [0.026, 0.008, 0.020]);
    }
    // One uniform and one size: the boots must reach the pedals exactly.
    const RIDER: u32 = 6;
    let pose = Pose { deed: Deed::Cycle(angle), ..Pose::STILL };
    s.within(sized([1.0 / actors::height(RIDER, pose.age); 3]), |s| actors::act(s, 2, RIDER, &pose));
}

fn frame(s: &mut Shape, loaded: bool) {
    let front = [AXLE, RADIUS, 0.0];
    let rear = [-AXLE, RADIUS, 0.0];
    let saddle = [-0.018, 0.228, 0.0];
    let fork = [0.120, 0.222, 0.0];
    for (a, b) in [(front, fork), (fork, saddle), (fork, CRANK), (saddle, CRANK), (rear, CRANK), (rear, saddle)] {
        s.tube(a, b, 0.008, 0.008, 6);
    }
    s.tube(fork, [0.145, 0.290, 0.0], 0.009, 0.007, 6)
        .tube([0.145, 0.290, -0.082], [0.145, 0.290, 0.082], 0.007, 0.007, 6);
    s.paint(LAMP).ball([0.153, 0.255, 0.0], [0.014; 3], 6);
    s.paint(LEATHER).block(saddle, [0.07, 0.017, 0.058]);
    // An ink-red wooden rack, with a strapped bundle on the outward ride.
    s.paint(IRON).tube(rear, [-AXLE, 0.205, 0.0], 0.007, 0.007, 5);
    s.paint([0.55, 0.09, 0.065, 0.1]).block([-AXLE, 0.208, 0.0], [0.135, 0.024, 0.17]);
    if loaded {
        s.paint([0.92, 0.86, 0.70, 0.0]).block([-AXLE, 0.253, 0.0], [0.126, 0.066, 0.16]);
        s.paint(LEATHER).block([-AXLE, 0.253, 0.0], [0.016, 0.070, 0.164]);
        s.paint(COAL).block([-0.102, 0.287, 0.0], [0.016, 0.003, 0.13]);
    }
}
