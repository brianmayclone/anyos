//! The bed of a railway bridge can be walked from end to end, and the land
//! goes on below it.

use forger_check::relief::{self, Tread};
use forger_check::world::World;
use forger_check::{land, math::floor};

/// How a player goes on: over slopes and small sills, never by a jump.
fn walk(world: &World, mut at: [f32; 3], step: [f32; 2], steps: usize) -> Result<[f32; 3], [f32; 3]> {
    for _ in 0..steps {
        let mut next = [at[0] + step[0], at[1], at[2] + step[1]];
        if let Some(sill) = relief::sill(world, next, 0.3) {
            next[1] = sill;
        }
        match relief::tread(world, at, next) {
            Tread::Wall => return Err(at),
            Tread::Ground(g) if (next[1] - g).abs() < 0.62 => next[1] = g.max(next[1].min(g + 0.3)),
            _ => {}
        }
        if !relief::room(world, next, [0.3, 1.7]) {
            return Err(at);
        }
        at = next;
    }
    Ok(at)
}

#[test]
fn bridges_can_be_walked_and_stand_on_land() {
    let (mut walked, mut below) = (0, 0);
    for seed in [7, 4711, 90210, 815310592] {
        let mut world = World::with_land(seed, land::NEWEST);
        // The bank of the line that passes nearest, a few hundred blocks of it.
        let found = (-1600..1600).step_by(4).flat_map(|z| (-1500..1500).step_by(12).map(move |x| (x, z))).filter(|&(x, z)| world.lines.arch(x, z).is_some()).take(4000).collect::<Vec<_>>();
        for &(x, z) in found.iter().step_by(12) {
            world.ensure_chunks_around(x, z, 3);
            for (x, z) in (-30..30).flat_map(|dx| (-30..30).map(move |dz| (x + dx, z + dz))) {
                let Some(arch) = world.lines.arch(x, z) else { continue };
                if arch.along.abs() == 1 && world.natural(x, z) > 0 {
                    assert!(world.natural(x, z) < arch.y - 1, "the deck counts as land at {x} {z}, seed {seed}");
                    below += 1;
                }
                if arch.along != 0 || arch.beside.abs() > 1 {
                    continue;
                }
                let Some(deck) = world.deck([x, 250, z]) else { continue };
                let up = relief::height(&world, [x as f32 + 0.5, deck as f32 + 1.0, z as f32 + 0.5]).unwrap_or(deck as f32 + 1.0);
                let from = [x as f32 + 0.5, up, z as f32 + 0.5];
                for way in [1.0, -1.0] {
                    let step = if arch.ahead % 2 == 1 { [0.1 * way, 0.0] } else { [0.0, 0.1 * way] };
                    // Over the next pillar.
                    match walk(&world, from, step, 90) {
                        Ok(end) => assert!(world.deck([floor(end[0]), floor(end[1]), floor(end[2])]).is_none_or(|d| (end[1] - d as f32 - 1.0).abs() < 1.3), "fell off at {end:?}, seed {seed}"),
                        Err(at) => panic!("stuck at {at:?} on the way {step:?}, seed {seed}"),
                    }
                    walked += 1;
                }
            }
        }
    }
    println!("{walked} ways, {below} columns below");
    assert!(walked > 60 && below > 100);
}
