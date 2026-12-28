//! A lighthouse at a lake: at night its beams go around, seen from its foot,
//! from the water and from far away. Then winter, and fish through the ice.

use super::errands::look;
use super::{fishing, Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;
use crate::world::SEA_LEVEL;

const TALL: i32 = 22;

pub fn cape(s: &mut GameState) -> Demo {
    let mut demo = super::errands::errands(s);
    let mut shore = None;
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        for n in [93, 48] {
            told[n / 8] |= 1 << (n % 8);
        }
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
    }
    match fishing::bank(s) {
        Some((pos, ahead)) => {
            tower(s, pos.map(floor), ahead);
            shore = Some((pos, ahead));
        }
        None => anyos_std::println!("forger: cape no lake"),
    }
    demo.scene = Scene::each(move |s, second, new| work(s, shore, second, new));
    demo
}

fn tower(s: &mut GameState, [x, _, z]: Cell, ahead: V3) {
    // A few steps back from the water.
    let (x, z) = (x - ahead[0] as i32 * 4, z - ahead[2] as i32 * 4);
    let y = s.sim.world.height(x, z);
    let mut set = |c: Cell, id| s.sim.world.set_block(x + c[0], y + c[1], z + c[2], id);
    for h in 1..=TALL {
        let wide: i32 = if h < 5 { 2 } else { 1 };
        for (a, b) in (-3i32..=3).flat_map(|a| (-3i32..=3).map(move |b| (a, b))) {
            let rim = a.abs().max(b.abs());
            if rim <= wide {
                // Red and white in bands, a cable up the middle.
                let id = if (a, b) == (0, 0) { CABLE } else if h / 4 % 2 == 0 { BRICK } else { SNOW };
                set([a, h, b], if h < 5 && rim == wide { STONE } else { id });
            } else {
                set([a, h, b], AIR);
            }
        }
    }
    for (a, b) in (-2i32..=2).flat_map(|a| (-2i32..=2).map(move |b| (a, b))) {
        let rim = a.abs().max(b.abs());
        set([a, TALL + 1, b], STONE);
        for h in 2..=3 {
            set([a, TALL + h, b], if (a, b) == (0, 0) { LAMP } else if rim == 1 { GLASS } else { AIR });
        }
        set([a, TALL + 4, b], if rim < 2 { BRICK } else { AIR });
    }
    set([0, TALL + 1, 0], CABLE);
    // A generator at its foot.
    set([0, 1, 0], CABLE);
    (1..=2).for_each(|b| set([0, 1, b], CABLE));
    set([0, 1, 3], fueled(TANK));
}

pub(super) fn work(s: &mut GameState, shore: Option<(V3, V3)>, second: u32, new: bool) {
    let Some((pos, ahead)) = shore.filter(|_| new) else { return };
    let top = add(sub(pos, scale(ahead, 4.0)), [0.0, TALL as f32 + 1.0, 0.0]);
    let side = [-ahead[2], 0.0, ahead[0]];
    let level = SEA_LEVEL as f32 + 1.0;
    let from = |a: f32, b: f32, up: f32| add(add(pos, add(scale(ahead, a), scale(side, b))), [0.0, up, 0.0]);
    match second {
        2 => look(s, from(3.0, 16.0, 2.0), add(top, [0.0, -8.0, 0.0])),
        16 => look(s, from(-14.0, 10.0, 6.0), add(top, [0.0, -5.0, 0.0])),
        24 => {
            let at = from(46.0, 14.0, 0.0);
            let ground = s.sim.world.height(at[0] as i32, at[2] as i32) as f32;
            look(s, [at[0], ground.max(level) + 5.0, at[2]], top);
        }
        34 => {
            s.sim.weather.set(3.5, crate::weather::Kind::Clear, 0.0, 0.4);
            crate::clock::set_day(s.day_seconds, 9.0);
            let at = from(7.0, 0.0, 0.0);
            look(s, [at[0], level + 0.2, at[2]], [at[0] + ahead[0] * 3.0, level - 1.0, at[2] + ahead[2] * 3.0]);
            s.player.set_flying(false);
            s.inventory.gain(ROD, 1);
            s.inventory.bind(ROD);
            let hole = from(11.0, 0.0, 0.0);
            s.sim.world.ice.follow(30.0, 1.0, 0.1);
            s.sim.world.ice.open([hole[0], hole[2]], 1.1);
            for i in 0..8 {
                let at = [hole[0], level - 1.2 - (i % 3) as f32 * 0.3, hole[2]];
                s.sim.angling.shoal.add(crate::angling::fish::Kind::Trout, 0.8, at);
            }
        }
        _ => {}
    }
    if second > 38 {
        // Cut the ice where the float has come to rest.
        let float = s.sim.angling.line(crate::session::own(s)).filter(|l| l.state != crate::angling::State::Flying).map(|l| l.float);
        if let Some(f) = float.filter(|f| s.sim.world.frozen(f[0], f[2]) > 0.0) {
            s.sim.world.ice.open([f[0], f[2]], 1.4);
            (0..6).for_each(|i| { s.sim.angling.shoal.add(crate::angling::fish::Kind::Trout, 0.8, [f[0], level - 1.3 - (i % 3) as f32 * 0.25, f[2]]); });
        }
        fishing::angle(s);
    }
    if second % 4 == 0 {
        if let Some(c) = &s.campaign {
            anyos_std::println!("forger: cape {}s beacons {:?} light {} fish {} ice {:.1}", second, s.beacons.all, c.coast.light, c.story.counted(crate::story::tasks::Need::IceFish(8)), s.sim.world.ice.grown);
        }
    }
}
