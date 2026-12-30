//! Grown land runs together: no steps between columns nobody has touched.

use std::collections::BTreeMap;

use forger_check::relief::{Column, Slope};
use forger_check::land;
use forger_check::world::World;

mod common;

#[test]
fn land_has_no_steps() {
    let (mut pairs, mut all) = (0, BTreeMap::<String, (usize, (u32, u8, [i32; 3]))>::new());
    // All lands where players start, and far around in the newest.
    let newest = forger_check::land::NEWEST;
    let far = if std::env::var_os("OWN").is_some() { [815310592; 1].to_vec() } else { [7, 4711, 815310592].to_vec() }.into_iter().flat_map(|seed| (0..24).map(move |i| (seed, newest, [(i % 6 - 3) * 700 + 90, (i / 6 - 2) * 700 - 60])));
    for (seed, land, [mx, mz]) in common::lands().filter(|_| std::env::var_os("FAR").is_none()).map(|(seed, land)| (seed, land, [0, 0])).chain(far) {
        let mut world = World::with_land(seed, land);
        world.ensure_chunks_around(mx, mz, 9);
        let top = |x: i32, z: i32| {
            let y = Column::of(&world, x, z).cell().unwrap_or_else(|| world.height(x, z));
            let slope = Slope::of(&world, x, z);
            (y, Column::of(&world, x, z), slope.map_or([y as f32 + 1.0; 4], |s| s.corners))
        };
        for (x, z) in (-110..110).flat_map(|x| (-110..110).map(move |z| (mx + x, mz + z))) {
            let own = top(x, z);
            for (dx, dz, mine, theirs) in [(1, 0, [1, 3], [0, 2]), (0, 1, [2, 3], [0, 1])] {
                let other = top(x + dx, z + dz);
                pairs += 1;
                let gap = (0..2).map(|i| (own.2[mine[i]] - other.2[theirs[i]]).abs()).fold(0.0, f32::max);
                if gap < 0.3 {
                    continue;
                }
                let name = |c: Column, x: i32, z: i32, y: i32| match c {
                    Column::Cut => format!("cut {} under {}", world.get_block(x, y, z), world.get_block(x, y + 1, z)),
                    c => format!("{c:?}").split('(').next().unwrap().to_string(),
                };
                let mut key = [name(own.1, x, z, own.0), name(other.1, x + dx, z + dz, other.0)];
                key.sort();
                let e = all.entry(key.join(" | ")).or_insert((0, (seed, land, [x, own.0, z])));
                e.0 += 1;
                if std::env::var_os("FAR").is_some() && e.0 % std::env::var("EACH").map_or(400, |n| n.parse().unwrap()) == 1 {
                    println!("AT {} {gap:.1} {seed} {:?} {:?} {:?}", key.join(" | "), [x, own.0, z], own.2, other.2);
                }
            }
        }
    }
    // Ways into caves are open holes, what people built has edges as well. The
    // rest of the land has none.
    let wild: usize = all.iter().filter(|(what, _)| matches!(what.as_str(), "Open | cut 0 under 0" | "Open | Open" | "Rooted | cut 0 under 0")).map(|(_, e)| e.0).sum();
    let mut list: Vec<_> = all.into_iter().collect();
    list.sort_by_key(|l| std::cmp::Reverse(l.1.0));
    for (what, (n, at)) in list.iter().take(45) {
        println!("STEP {n} {what} {at:?}");
    }
    println!("{pairs} pairs, {wild} steps in wild land");
    assert!(wild * 2500 < pairs, "{wild} steps on {pairs} edges");
}

/// Narrow holes of caves are closed, wide ones stay a way in.
#[test]
fn caves_open_wide_or_not_at_all() {
    for seed in [7u32, 4711, 815310592] {
        let mut world = World::with_land(seed, land::NEWEST);
        world.ensure_chunks_around(0, 0, 24);
        let mut cut = std::collections::BTreeSet::new();
        for (x, z) in (-380..380).flat_map(|x| (-380..380).map(move |z| (x, z))) {
            let top = world.lines.height(x, z);
            if top > 66 && (top - 2..=top).all(|y| !world.is_solid(x, y, z)) && Column::of(&world, x, z) == Column::Cut {
                cut.insert((x, z));
            }
        }
        let (mut wide, mut narrow) = (0, 0);
        while let Some(at) = cut.pop_first() {
            let (mut size, mut todo) = (1, vec![at]);
            while let Some((x, z)) = todo.pop() {
                let next: Vec<_> = (0..9).map(|i| (x + i % 3 - 1, z + i / 3 - 1)).filter(|c| cut.remove(c)).collect();
                size += next.len();
                todo.extend(next);
            }
            *if size > 5 { &mut wide } else { &mut narrow } += 1;
        }
        println!("seed {seed}: {wide} ways in, {narrow} narrow holes");
        assert!(wide >= 3 && narrow <= 10, "seed {seed}: {wide} {narrow}");
    }
}
