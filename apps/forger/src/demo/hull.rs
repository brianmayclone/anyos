//! Somebody walks against a coach, then rides along on its roof.

use super::{Demo, Scene};
use crate::block::COACH;
use crate::math::*;
use crate::state::GameState;

pub fn hull(s: &mut GameState) -> Demo {
    let _ = super::rails::train(s);
    Demo::of(Scene::steps(act))
}

pub fn act(s: &mut GameState, second: u32) {
    let Some(coach) = s.sim.rails.seen.iter().find(|c| c.kind == COACH).cloned() else { return };
    let (x, y, z) = s.player.position();
    let [right, up, back] = coach.turn.0.map(|axis| (dot(sub([x, y, z], coach.pos), axis) * 100.0) as i32);
    anyos_std::println!("[forger/hull] second {} cm from the coach: right {} up {} back {}, floor {:?}", second, right, up, back, s.player.floor.is_some());
    match second {
        2 => {
            let from = coach.point([3.0, 0.0, 0.3]);
            s.player.move_to(from[0], from[1] + 0.1, from[2]);
            let way = scale(coach.turn.0[0], -1.0);
            (s.player.yaw, s.player.pitch) = (atan2(way[0], -way[2]), 0.1);
        }
        4 => s.player.forward = true,
        9 => {
            s.player.forward = false;
            let top = coach.point([0.0, 2.3, 0.6]);
            s.player.move_to(top[0], top[1], top[2]);
            (s.player.yaw, s.player.pitch) = (coach.yaw(), 0.2);
        }
        _ => {}
    }
    if second >= 11 {
        s.sim.rails.trains.iter_mut().for_each(|t| t.speed = 5.0);
    }
}
