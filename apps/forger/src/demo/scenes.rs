//! Scenes used across platforms. With the scenes feature enabled, the anyOS
//! test scenes in more.rs run at their original positions in the setup sequence.

use super as demo;
use crate::options::{has, number};
use crate::state::GameState;
use crate::{block, menu, save};

pub fn set(s: &mut GameState, opts: &str) {
    // Each selection can change the world. Keep the setup order even when
    // several options are combined. The last scene controls playback.
    #[cfg(feature = "scenes")]
    demo::more::outdoor(s, opts);
    let ride = opts.split_whitespace().find_map(|arg| match arg {
        "--express" => Some(demo::express::Part::Station),
        "--express=built" => Some(demo::express::Part::Built),
        "--express=curve" => Some(demo::express::Part::Curve),
        "--express=tunnel" => Some(demo::express::Part::Tunnel),
        _ => None,
    });
    if let Some(part) = ride {
        s.demo = Some(demo::express::express(s, part));
    }
    #[cfg(feature = "scenes")]
    demo::more::industry_and_exploration(s, opts);
    if has(opts, "--backpack") || has(opts, "--crafting") {
        s.backpack = true;
        s.page = has(opts, "--crafting") as u8;
    }
    if has(opts, "--fresh") {
        // As a new player finds a world made on the start page.
        if let Some(world) = save::create_world("Fresh", number(opts, "--seed=").unwrap_or(164), true) {
            menu::open_world(s, &world.id);
            let trains = &s.sim.rails.trains;
            anyos_std::println!("forger: new world, land {}, {} trains with {} cars", s.sim.world.land, trains.len(), trains.iter().map(|t| t.cars.len()).sum::<usize>());
        }
    }
    if has(opts, "--story") {
        s.demo = Some(demo::lastrail::first_chapter(s));
    }
    if let Some(arg) = opts.split_whitespace().find(|arg| matches!(*arg, "--story=2" | "--story=ride" | "--story=3" | "--story=water" | "--story=houses" | "--story=storm")) {
        s.demo = Some(match arg {
            "--story=3" | "--story=water" | "--story=houses" | "--story=storm" => demo::worth::third_chapter(s, arg),
            _ => demo::lastrail::second_chapter(s, arg == "--story=ride"),
        });
    }
    #[cfg(feature = "scenes")]
    demo::more::later_chapters(s, opts);
    if has(opts, "--story=express") {
        s.demo = Some(demo::express::story(s));
    }
    #[cfg(feature = "scenes")]
    demo::more::side_stories(s, opts);
    if has(opts, "--wagon") {
        s.demo = Some(demo::lastrail::wagon(s));
    }
    if has(opts, "--last-rail") {
        s.demo = Some(demo::lastrail::last_rail(s));
    }
    #[cfg(feature = "scenes")]
    demo::more::journeys(s, opts);
    if has(opts, "--figure-study") {
        s.demo = Some(demo::study::scene(s, has(opts, "--twenty"), has(opts, "--previous"), has(opts, "--figure-slope")));
    }
    s.renderer.bare = has(opts, "--bare");
    #[cfg(feature = "scenes")]
    demo::more::collisions(s, opts);
    if has(opts, "--train") {
        s.demo = Some(demo::rails::train(s));
    }
    #[cfg(feature = "scenes")]
    demo::more::finish(s, opts);
    // --by-hand: mouse and keys act.
    if let Some(demo) = &mut s.demo {
        demo.by_hand |= has(opts, "--by-hand");
        demo.skip(number(opts, "--stop=").unwrap_or(0));
        #[cfg(feature = "scenes")]
        if let Some(at) = number(opts, "--reload-at=") {
            demo.reload_at(at);
        }
    }
    if has(opts, "--torches") {
        for (x, z) in [(4, -3), (3, -9), (9, -13), (-9, -19), (12, -22), (-2, 4)] {
            let ground = (1..120).rev().find(|&y| s.sim.world.get_block(x, y - 1, z) != block::AIR);
            if let Some(y) = ground.filter(|&y| block::is_solid(s.sim.world.get_block(x, y - 1, z))) {
                s.sim.world.set_block(x, y, z, block::TORCH);
            }
        }
    }
}
