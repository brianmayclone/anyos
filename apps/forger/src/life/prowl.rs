//! How night walkers come close, each by the tactic it has chosen.

use super::learn::tactics::Tactic;
use super::mind::{go, Others};
use super::{Creature, Person, Species, Wish};
use crate::math::*;
use crate::world::World;

/// Closer than this everybody attacks.
const CLOSE: f32 = 6.0;
/// Seconds a pack waits for others.
const WAITS: f32 = 45.0;

/// The way to `who`, or a moment of standing still. None to attack straight.
pub(super) fn approach(c: &mut Creature, world: &World, who: &Person, others: Others, dt: f32) -> Option<Wish> {
    let to = sub(who.pos, c.pos);
    let far = length(to);
    let looks = dot(normalize([who.ahead[0], 0.0, who.ahead[2]]), normalize([-to[0], 0.0, -to[2]]));
    match c.mind.tactic {
        Tactic::Charge => None,
        Tactic::Flank => {
            // Wide around the eyes, until it stands behind them.
            if c.mind.close || looks < -0.4 && far < 11.0 || far < 3.0 {
                c.mind.close = true;
                return None;
            }
            let back = normalize([-who.ahead[0], 0.0, -who.ahead[2]]);
            let side = [-back[2], 0.0, back[0]];
            let hand = if dot(side, to) < 0.0 { 1.0 } else { -1.0 };
            let goal = if looks > 0.0 { add(scale(side, hand * 10.0), scale(back, -1.0)) } else { scale(back, 6.0) };
            let at = add(who.pos, goal);
            let (x, z) = (floor(at[0]), floor(at[2]));
            let y = super::ground(world, x, z)?;
            Some(go(c, world, [x, y, z], 1, 1.1, dt))
        }
        Tactic::Stalk => {
            // Nothing moves as long as it is seen. Pain ends that.
            let seen = looks > 0.6 && far > 2.4 && c.hurt > 4.0;
            seen.then(|| {
                c.mind.way.clear();
                Wish { look: Some(to), ..Wish::default() }
            })
        }
        Tactic::Pack => {
            let friend = |o: &&(u32, Species, V3)| o.0 != c.id && o.1 == Species::Husk;
            let near = others.iter().filter(friend).filter(|o| length(sub(o.2, c.pos)) < 8.0).count();
            if c.mind.close || near >= 2 || far < CLOSE || c.hurt < 4.0 || c.mind.age > WAITS {
                c.mind.close = true;
                return None;
            }
            let next = others.iter().filter(friend).min_by(|a, b| length(sub(a.2, c.pos)).total_cmp(&length(sub(b.2, c.pos))))?.2;
            if length(sub(next, c.pos)) < 2.5 {
                c.mind.way.clear();
                return Some(Wish { look: Some(to), ..Wish::default() });
            }
            Some(go(c, world, cell(add(next, [0.0, 0.2, 0.0])), 2, 0.9, dt))
        }
    }
}
