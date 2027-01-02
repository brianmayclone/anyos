//! Scenes and helpers only for pictures and tests of anyOS itself, by the
//! name that calls them. `--features scenes` builds them in.

use super as demo;
use super::places::Place;
use crate::options::{has, value};
use crate::state::GameState;

/// What begins before the window. True if that was all.
pub fn beside(opts: &str) -> bool {
    // --outage: a server that falls over; --outage-watch runs beside the game.
    if has(opts, "--outage-watch") {
        demo::guests::outage();
        return true;
    }
    if has(opts, "--outage") {
        anyos_std::process::spawn_here(demo::FORGER, "Forger --outage-watch");
        anyos_std::process::sleep(2500);
    }
    // --crowd=12 --join=127.0.0.1 --password=...: a server full of guests.
    if let Some(count) = value(opts, "--crowd-watch=") {
        demo::crowd::run(count.parse().unwrap_or(12));
        return true;
    }
    if has(opts, "--night-guest") {
        demo::night::guest();
        return true;
    }
    if has(opts, "--together-again") {
        demo::together::again();
        return true;
    }
    if let Some(count) = value(opts, "--crowd=") {
        demo::crowd::begin(count);
    }
    // --visitors: three guests who keep trying to come in.
    if has(opts, "--visitors") {
        anyos_std::process::spawn_here(demo::FORGER, "Forger --crowd-watch=3");
    }
    if has(opts, "--together") {
        demo::together::begin();
    }
    // --company: a server and a second guest come along, for pictures. With
    // --join=127.0.0.1 this window is the guest.
    if has(opts, "--company") {
        demo::guests::company(opts.contains("--join="));
    }
    false
}

pub(super) fn outdoor(s: &mut GameState, opts: &str) {
    // Fast and Balanced share the CPU framebuffer size. Select the actual preset.
    if value(opts, "--quality=") == Some("fast") {
        s.settings.graphics_quality = crate::settings::GraphicsQuality::Fast;
    }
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
        s.demo = Some(demo::village::village(s));
    }
    if has(opts, "--talk") {
        s.demo = Some(demo::village::talk(s));
    }
    if has(opts, "--craft") {
        s.demo = Some(demo::ride::raft(s));
    }
    if has(opts, "--ship") {
        s.demo = Some(demo::ride::ship(s));
    }
    if has(opts, "--spill") {
        s.demo = Some(demo::volcano::spill(s));
    }
    if has(opts, "--volcano") {
        s.demo = Some(demo::volcano::volcano(s));
    }
    if has(opts, "--chimes") {
        s.demo = Some(demo::karst::chimes(s));
    }
    if has(opts, "--veil") {
        s.demo = Some(demo::veil::veil(s));
    }
    if has(opts, "--tread") {
        s.demo = Some(demo::tread::tread(s));
    }
    if has(opts, "--wade") {
        s.demo = Some(demo::wade::wade(s));
    }
    // --samples=0 to 11: materials from in front, along, from above and the
    // ground, for three walls one after another.
    if let Some(view) = value(opts, "--samples=") {
        s.demo = Some(demo::samples::samples(s, view.parse().unwrap_or(0)));
    }
    if has(opts, "--hands") {
        s.demo = Some(demo::hands::hands(s));
    }
    if has(opts, "--treesnow") {
        s.demo = Some(demo::treesnow::treesnow(s, has(opts, "--broad")));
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
        s.demo = Some(demo::village::grid(s));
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
    if let Some(arg) = opts.split_whitespace().find(|arg| matches!(*arg, "--meadow" | "--meadow=night" | "--meadow=bare")) {
        s.demo = Some(demo::meadow::meadow(s, arg.ends_with("night"), arg.ends_with("bare")));
    }
    if has(opts, "--lab") {
        s.demo = Some(demo::chemistry::lab(s));
    }
}

pub(super) fn industry_and_exploration(s: &mut GameState, opts: &str) {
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
    if has(opts, "--hillside") {
        s.demo = Some(demo::burrow::hillside(s));
    }
    if let Some(light) = s.renderer.splendour.as_mut().filter(|_| value(opts, "--bare=").is_some()) {
        light.held = true;
    }
    for (word, kind) in [("--glade", Place::Glade), ("--dunes", Place::Dunes), ("--open-land", Place::Wide)] {
        if has(opts, word) {
            s.demo = Some(demo::places::place(s, kind));
        }
    }
    for (word, needles) in [("--one-oak=", false), ("--one-spruce=", true)] {
        if let Some(away) = value(opts, word).and_then(|v| v.trim().parse().ok()) {
            s.demo = Some(demo::places::tree(s, needles, away));
        }
    }
    if has(opts, "--peaks") {
        s.demo = Some(demo::peaks::peaks(s));
    }
    if let Some(age) = value(opts, "--town=").and_then(|v| v.trim().parse().ok()) {
        s.demo = Some(demo::skyline::town(s, age));
    }
    if let Some(age) = value(opts, "--skyline=").and_then(|v| v.trim().parse().ok()) {
        s.demo = Some(demo::skyline::skyline(s, age));
    }
    if has(opts, "--cliff") {
        s.demo = Some(demo::peaks::cliff(s));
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
    // --karst, or --karst=lake, siphon, crystals, hearth, grave, den, gas.
    if let Some(only) = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--karst")) {
        s.demo = Some(demo::karst::karst(s, only.trim_start_matches('=')));
    }
    if has(opts, "--casting") {
        s.demo = Some(demo::casting::casting(s));
    }
    // --cove, or --cove=sit, book, words, side, water, high.
    if let Some(only) = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--cove")) {
        s.demo = Some(demo::cove::cove(s, only.trim_start_matches('=')));
    }
    if has(opts, "--dive") {
        s.demo = Some(demo::diving::dive(s));
    } else if has(opts, "--fishing") {
        s.demo = Some(demo::fishing::fishing(s));
    }
}

pub(super) fn later_chapters(s: &mut GameState, opts: &str) {
    if has(opts, "--story=coal") || has(opts, "--story=complete") {
        s.demo = Some(demo::lastrail::map_check(s, has(opts, "--story=complete")));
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
}

pub(super) fn side_stories(s: &mut GameState, opts: &str) {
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
}

pub(super) fn journeys(s: &mut GameState, opts: &str) {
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
}

pub(super) fn collisions(s: &mut GameState, opts: &str) {
    if has(opts, "--litter") {
        s.demo = Some(demo::litter::litter(s));
    }
    if has(opts, "--hull") {
        s.demo = Some(demo::hull::hull(s));
    }
}

pub(super) fn finish(s: &mut GameState, opts: &str) {
    if has(opts, "--trench") {
        s.demo = Some(demo::yards::trench(s));
    }
    if has(opts, "--pit") {
        s.demo = Some(demo::yards::pit(s));
    }
    if has(opts, "--pond") {
        s.demo = Some(demo::yards::pond(s));
    }
    if has(opts, "--reload") {
        s.demo = Some(demo::Demo::reload());
    }
    // --open=A,B: check these saved worlds.
    if let Some(ids) = value(opts, "--open=") {
        demo::Demo::check_saves(s, ids);
    }
}

/// What stands beside the player in the scene.
pub fn add(s: &mut GameState, opts: &str) {
    if has(opts, "--workshop") {
        demo::yards::workshop(s);
    }
    if has(opts, "--zoo") {
        demo::yards::zoo(s);
    }
}

/// What a guest does who has just joined.
pub fn join(s: &mut GameState, opts: &str) {
    if has(opts, "--aboard") {
        s.demo = Some(demo::Demo::passenger());
    }
    if has(opts, "--together") {
        s.demo = Some(demo::together::scene());
    }
}
