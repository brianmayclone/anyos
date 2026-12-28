//! The scenes by the name that calls them, for pictures and tests.

use super as demo;
use crate::options::{has, number, value};
use crate::state::GameState;
use crate::{block, menu, save};

pub fn set(s: &mut GameState, opts: &str) {
    if has(opts, "--ruin") {
        s.demo = Some(demo::Demo::build(s));
    }
    if has(opts, "--year") {
        s.demo = Some(demo::Demo::year());
    }
    if has(opts, "--tour") {
        s.demo = Some(demo::Demo::tour(s));
    }
    if has(opts, "--village") {
        s.demo = Some(demo::village(s));
    }
    if has(opts, "--talk") {
        s.demo = Some(demo::talk(s));
    }
    if has(opts, "--craft") {
        s.demo = Some(demo::ride::raft(s));
    }
    if has(opts, "--ship") {
        s.demo = Some(demo::ride::ship(s));
    }
    if has(opts, "--ice") {
        s.demo = Some(demo::ice::ice(s));
    }
    if has(opts, "--anchor") {
        s.demo = Some(demo::ride::anchor(s));
    }
    if has(opts, "--cart") {
        s.demo = Some(demo::ride::cart(s));
    }
    if has(opts, "--grid") {
        s.demo = Some(demo::grid(s));
    }
    if has(opts, "--night") {
        s.demo = Some(demo::night::night(s));
    }
    if has(opts, "--shadows") {
        s.demo = Some(demo::shadows::shadows(s, opts.contains("--shadow-map=")));
    }
    if has(opts, "--siege") {
        s.demo = Some(demo::siege::siege(s));
    }
    if has(opts, "--bedside") {
        demo::bedside::bedside(s);
    }
    if has(opts, "--home") {
        s.demo = Some(demo::home::home(s));
    }
    if has(opts, "--farm") {
        s.demo = Some(demo::farm::farm(s));
    }
    if has(opts, "--gate") {
        s.demo = Some(demo::farm::gate(s));
    }
    if has(opts, "--blaze") || has(opts, "--camp") {
        s.demo = Some(demo::blaze::blaze(s, has(opts, "--camp")));
    }
    if let Some(arg) = opts.split_whitespace().find(|arg| matches!(*arg, "--hunt" | "--tracks")) {
        s.demo = Some(demo::hunt::hunt(s, arg == "--tracks"));
    }
    if let Some(arg) = opts.split_whitespace().find(|arg| matches!(*arg, "--spiders" | "--spiders=night")) {
        s.demo = Some(demo::spiders::spiders(s, arg.ends_with("night")));
    }
    if let Some(large) = value(opts, "--lure=") {
        s.demo = Some(demo::spiders::rod(s, large == "large"));
    }
    if has(opts, "--garden") {
        s.demo = Some(demo::garden::garden(s));
    }
    if has(opts, "--lab") {
        s.demo = Some(demo::chemistry::lab(s));
    }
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
    if has(opts, "--coal") {
        s.demo = Some(demo::coal::coal(s));
    }
    if has(opts, "--plant") {
        s.demo = Some(demo::plant::plant(s));
    }
    if has(opts, "--way") {
        s.demo = Some(demo::way::way(s));
    }
    if has(opts, "--ring") {
        s.demo = Some(demo::ring::ring(s));
    }
    if has(opts, "--rolling") {
        s.demo = Some(demo::rolling::rolling(s));
    }
    if has(opts, "--works") {
        s.demo = Some(demo::works::works(s));
    }
    if has(opts, "--crypt") {
        s.demo = Some(demo::crypt::crypt(s));
    }
    if has(opts, "--cast") {
        s.demo = Some(demo::portraits::cast(s));
    }
    if has(opts, "--portraits") {
        s.demo = Some(demo::portraits::portraits(s));
    }
    if has(opts, "--apprentice") {
        s.demo = Some(demo::apprentice::apprentice(s));
    }
    if has(opts, "--sandbox") {
        s.demo = Some(demo::sandbox::sandbox(s));
    }
    if has(opts, "--burrow") {
        s.demo = Some(demo::burrow::burrow(s));
    }
    if has(opts, "--peaks") {
        s.demo = Some(demo::peaks::peaks(s));
    }
    if has(opts, "--front") {
        s.demo = Some(demo::storm::front(s));
    }
    if has(opts, "--storm") {
        s.demo = Some(demo::storm::storm(s));
    }
    if has(opts, "--chapel") {
        s.demo = Some(demo::chapel::chapel(s));
    }
    if has(opts, "--cave") {
        s.demo = Some(demo::cave::cave(s));
    }
    if has(opts, "--casting") {
        s.demo = Some(demo::casting::casting(s));
    }
    if has(opts, "--dive") {
        s.demo = Some(demo::diving::dive(s));
    } else if has(opts, "--fishing") {
        s.demo = Some(demo::fishing::fishing(s));
    }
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
    if has(opts, "--story=light") {
        s.demo = Some(demo::light::fourth_chapter(s));
    }
    if has(opts, "--story=north") {
        s.demo = Some(demo::northway::fifth_chapter(s));
    }
    if has(opts, "--story=plant") {
        s.demo = Some(demo::fog::plant(s));
    }
    for (held, arg) in ["--story=flood", "--story=dam"].into_iter().enumerate() {
        if has(opts, arg) {
            s.demo = Some(demo::flood::seventh_chapter(s, held as u8));
        }
    }
    for (way, arg) in ["--story=sun", "--story=meters", "--story=tower"].into_iter().enumerate() {
        if has(opts, arg) {
            s.demo = Some(demo::sun::last_chapter(s, way as u8));
        }
    }
    for (way, arg) in ["--story=wolfhunt", "--story=flock", "--story=meat"].into_iter().enumerate() {
        if has(opts, arg) {
            s.demo = Some(demo::wolves::wolves(s, way as u8));
        }
    }
    if has(opts, "--story=glass") {
        s.demo = Some(demo::glasshouse::glasshouse(s));
    }
    if has(opts, "--story=express") {
        s.demo = Some(demo::express::story(s));
    }
    if has(opts, "--story=shed") {
        s.demo = Some(demo::second::second(s));
    }
    if has(opts, "--story=debts") {
        s.demo = Some(demo::debts::debts(s));
    }
    if has(opts, "--story=mine") {
        s.demo = Some(demo::mine::mine(s));
    }
    if has(opts, "--story=fire") {
        s.demo = Some(demo::wildfire::wildfire(s));
    }
    if has(opts, "--story=cape") {
        s.demo = Some(demo::cape::cape(s));
    }
    if has(opts, "--story=errands") {
        s.demo = Some(demo::errands::errands(s));
    }
    if has(opts, "--story=stone") {
        s.demo = Some(demo::stone::sixth_chapter(s));
    }
    if has(opts, "--wagon") {
        s.demo = Some(demo::lastrail::wagon(s));
    }
    if has(opts, "--last-rail") {
        s.demo = Some(demo::lastrail::last_rail(s));
    }
    if has(opts, "--line") {
        s.demo = Some(demo::line::line(s));
    }
    if has(opts, "--portal") {
        s.demo = Some(demo::line::portal(s));
    }
    if has(opts, "--journey") {
        s.demo = Some(demo::line::journey(s));
    }
    if has(opts, "--prints") {
        s.demo = Some(demo::prints::prints(s));
    }
    s.renderer.bare = has(opts, "--bare");
    if has(opts, "--litter") {
        s.demo = Some(demo::litter::litter(s));
    }
    if has(opts, "--hull") {
        s.demo = Some(demo::hull::hull(s));
    }
    if has(opts, "--train") {
        s.demo = Some(demo::rails::train(s));
    }
    if has(opts, "--pond") {
        s.demo = Some(demo::pond(s));
    }
    if has(opts, "--reload") {
        s.demo = Some(demo::Demo::reload());
    }
    // --open=A,B: check these saved worlds.
    if let Some(ids) = value(opts, "--open=") {
        demo::Demo::check_saves(s, ids);
    }
    // --by-hand: mouse and keys act. --reload-at=20: save and load then.
    if let Some(demo) = &mut s.demo {
        demo.by_hand |= has(opts, "--by-hand");
        demo.skip(number(opts, "--stop=").unwrap_or(0));
        demo.reload_at = number(opts, "--reload-at=").or(demo.reload_at);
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
