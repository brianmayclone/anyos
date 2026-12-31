//! The place at the still lake, for pictures.

use super::{Demo, Scene, Stop};
use crate::math::*;
use crate::net::server::HOST;
use crate::state::GameState;

pub fn cove(s: &mut GameState, only: &str) -> Demo {
    let Some(cove) = s.sim.world.lines.cove() else {
        anyos_std::println!("[forger/cove] none in this world");
        return Demo::of(Scene::Look);
    };
    let [x, y, z] = cove.pos;
    anyos_std::println!("[forger/cove] at {:?}", cove.pos);
    s.sim.world.ensure_chunks_around(x, z, 6);
    let at = |dx: f32, up: f32, dz: f32| [x as f32 + dx, y as f32 + 1.0 + up, z as f32 + dz];
    let look = |from: V3, to: V3| Demo::of(Scene::Tour(alloc::vec![Stop { from, to }]));
    match only {
        "sit" => {
            s.player.move_to(x as f32 - 0.5, y as f32 + 1.0, z as f32 + 2.2);
            Demo::of(Scene::always(move |_, s, beat| {
                if beat.second >= 1 && !s.sim.sits(HOST) && s.player.seat.is_none() {
                    crate::session::touch(s, [x - 1, y + 1, z + 1]);
                }
            }))
        }
        "book" => {
            let ([cx, cy, cz], [a, b, up]) = (cove.castle(), crate::land::castle::BOOK);
            s.player.move_to(cx as f32 + 0.5, cy as f32 + 1.0, cz as f32 + 2.5);
            let mut opened = false;
            Demo::of(Scene::always(move |_, s, beat| {
                if beat.second >= 1 && !opened {
                    opened = crate::session::touch(s, [cx + a, cy + up, cz - b]);
                }
            }))
        }
        "words" => look(at(0.25, 0.95, 1.5), at(0.0, 0.79, 0.2)),
        "side" => look(at(6.5, 1.7, 2.6), at(-2.0, 1.5, 0.3)),
        "water" => look(at(3.0, 1.6, 17.0), at(-1.5, 2.3, 0.0)),
        "high" => look(at(30.0, 26.0, -24.0), at(0.0, 0.0, 14.0)),
        _ => look(at(1.7, 1.75, -4.6), at(-0.6, 1.2, 4.0)),
    }
}
