//! The scenes by the name that calls them, for pictures and tests.

use super as demo;
use crate::state::GameState;
use crate::{block, menu, save};

pub fn set(s: &mut GameState, opts: &str) {
    let number = |name: &str| {
        opts.split_whitespace().find_map(|arg| arg.strip_prefix(name)?.parse::<u32>().ok())
    };
    if opts.split_whitespace().any(|arg| arg == "--ruin") {
        s.demo = Some(demo::Demo::build(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--year") {
        s.demo = Some(demo::Demo::year());
    }
    if opts.split_whitespace().any(|arg| arg == "--tour") {
        s.demo = Some(demo::Demo::tour(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--village") {
        s.demo = Some(demo::village(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--talk") {
        s.demo = Some(demo::talk(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--craft") {
        s.demo = Some(demo::ride::raft(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--ship") {
        s.demo = Some(demo::ride::ship(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--ice") {
        s.demo = Some(demo::ice::ice(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--anchor") {
        s.demo = Some(demo::ride::anchor(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--cart") {
        s.demo = Some(demo::ride::cart(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--grid") {
        s.demo = Some(demo::grid(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--night") {
        s.demo = Some(demo::night::night(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--shadows") {
        s.demo = Some(demo::shadows::shadows(s, opts.contains("--shadow-map=")));
    }
    if opts.split_whitespace().any(|arg| arg == "--siege") {
        s.demo = Some(demo::siege::siege(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--bedside") {
        demo::bedside::bedside(s);
    }
    if opts.split_whitespace().any(|arg| arg == "--home") {
        s.demo = Some(demo::home::home(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--farm") {
        s.demo = Some(demo::farm::farm(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--gate") {
        s.demo = Some(demo::farm::gate(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--blaze" || arg == "--camp") {
        s.demo = Some(demo::blaze::blaze(s, opts.split_whitespace().any(|arg| arg == "--camp")));
    }
    if let Some(arg) = opts.split_whitespace().find(|arg| matches!(*arg, "--hunt" | "--tracks")) {
        s.demo = Some(demo::hunt::hunt(s, arg == "--tracks"));
    }
    if opts.split_whitespace().any(|arg| arg == "--garden") {
        s.demo = Some(demo::garden::garden(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--lab") {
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
    if opts.split_whitespace().any(|arg| arg == "--coal") {
        s.demo = Some(demo::coal::coal(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--plant") {
        s.demo = Some(demo::plant::plant(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--way") {
        s.demo = Some(demo::way::way(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--ring") {
        s.demo = Some(demo::ring::ring(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--rolling") {
        s.demo = Some(demo::rolling::rolling(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--works") {
        s.demo = Some(demo::works::works(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--crypt") {
        s.demo = Some(demo::crypt::crypt(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--cast") {
        s.demo = Some(demo::portraits::cast(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--portraits") {
        s.demo = Some(demo::portraits::portraits(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--apprentice") {
        s.demo = Some(demo::apprentice::apprentice(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--sandbox") {
        s.demo = Some(demo::sandbox::sandbox(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--burrow") {
        s.demo = Some(demo::burrow::burrow(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--peaks") {
        s.demo = Some(demo::peaks::peaks(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--front") {
        s.demo = Some(demo::storm::front(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--storm") {
        s.demo = Some(demo::storm::storm(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--chapel") {
        s.demo = Some(demo::chapel::chapel(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--cave") {
        s.demo = Some(demo::cave::cave(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--casting") {
        s.demo = Some(demo::casting::casting(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--dive") {
        s.demo = Some(demo::diving::dive(s));
    } else if opts.split_whitespace().any(|arg| arg == "--fishing") {
        s.demo = Some(demo::fishing::fishing(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--backpack" || arg == "--crafting") {
        s.backpack = true;
        s.page = opts.split_whitespace().any(|arg| arg == "--crafting") as u8;
    }
    if opts.split_whitespace().any(|arg| arg == "--fresh") {
        // As a new player finds a world made on the start page.
        if let Some(world) = save::create_world("Fresh", number("--seed=").unwrap_or(164), true) {
            menu::open_world(s, &world.id);
            let trains = &s.sim.rails.trains;
            anyos_std::println!("forger: new world, land {}, {} trains with {} cars", s.sim.world.land, trains.len(), trains.iter().map(|t| t.cars.len()).sum::<usize>());
        }
    }
    if opts.split_whitespace().any(|arg| arg == "--story") {
        s.demo = Some(demo::lastrail::first_chapter(s));
    }
    if let Some(arg) = opts.split_whitespace().find(|arg| matches!(*arg, "--story=2" | "--story=ride" | "--story=3" | "--story=water" | "--story=houses" | "--story=storm")) {
        s.demo = Some(match arg {
            "--story=3" | "--story=water" | "--story=houses" | "--story=storm" => demo::worth::third_chapter(s, arg),
            _ => demo::lastrail::second_chapter(s, arg == "--story=ride"),
        });
    }
    if opts.split_whitespace().any(|arg| arg == "--story=light") {
        s.demo = Some(demo::light::fourth_chapter(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--story=north") {
        s.demo = Some(demo::northway::fifth_chapter(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--story=plant") {
        s.demo = Some(demo::fog::plant(s));
    }
    for (held, arg) in ["--story=flood", "--story=dam"].into_iter().enumerate() {
        if opts.split_whitespace().any(|o| o == arg) {
            s.demo = Some(demo::flood::seventh_chapter(s, held as u8));
        }
    }
    for (way, arg) in ["--story=sun", "--story=meters", "--story=tower"].into_iter().enumerate() {
        if opts.split_whitespace().any(|o| o == arg) {
            s.demo = Some(demo::sun::last_chapter(s, way as u8));
        }
    }
    for (way, arg) in ["--story=wolfhunt", "--story=flock", "--story=meat"].into_iter().enumerate() {
        if opts.split_whitespace().any(|o| o == arg) {
            s.demo = Some(demo::wolves::wolves(s, way as u8));
        }
    }
    if opts.split_whitespace().any(|arg| arg == "--story=glass") {
        s.demo = Some(demo::glasshouse::glasshouse(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--story=express") {
        s.demo = Some(demo::express::story(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--story=shed") {
        s.demo = Some(demo::second::second(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--story=debts") {
        s.demo = Some(demo::debts::debts(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--story=mine") {
        s.demo = Some(demo::mine::mine(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--story=fire") {
        s.demo = Some(demo::wildfire::wildfire(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--story=cape") {
        s.demo = Some(demo::cape::cape(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--story=errands") {
        s.demo = Some(demo::errands::errands(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--story=stone") {
        s.demo = Some(demo::stone::sixth_chapter(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--wagon") {
        s.demo = Some(demo::lastrail::wagon(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--last-rail") {
        s.demo = Some(demo::lastrail::last_rail(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--line") {
        s.demo = Some(demo::line::line(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--portal") {
        s.demo = Some(demo::line::portal(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--journey") {
        s.demo = Some(demo::line::journey(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--prints") {
        s.demo = Some(demo::prints::prints(s));
    }
    s.renderer.bare = opts.split_whitespace().any(|arg| arg == "--bare");
    if opts.split_whitespace().any(|arg| arg == "--litter") {
        s.demo = Some(demo::litter::litter(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--hull") {
        s.demo = Some(demo::hull::hull(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--train") {
        s.demo = Some(demo::rails::train(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--pond") {
        s.demo = Some(demo::pond(s));
    }
    if opts.split_whitespace().any(|arg| arg == "--reload") {
        s.demo = Some(demo::Demo::reload());
    }
    // --open=A,B: check these saved worlds.
    if let Some(ids) = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--open=")) {
        demo::Demo::check_saves(s, ids);
    }
    // --by-hand: mouse and keys act. --reload-at=20: save and load then.
    if let Some(demo) = &mut s.demo {
        demo.by_hand |= opts.split_whitespace().any(|arg| arg == "--by-hand");
        demo.skip(number("--stop=").unwrap_or(0));
        demo.reload_at = number("--reload-at=").or(demo.reload_at);
    }
    if opts.split_whitespace().any(|arg| arg == "--torches") {
        for (x, z) in [(4, -3), (3, -9), (9, -13), (-9, -19), (12, -22), (-2, 4)] {
            let ground = (1..120).rev().find(|&y| s.sim.world.get_block(x, y - 1, z) != block::AIR);
            if let Some(y) = ground.filter(|&y| block::is_solid(s.sim.world.get_block(x, y - 1, z))) {
                s.sim.world.set_block(x, y, z, block::TORCH);
            }
        }
    }
}
