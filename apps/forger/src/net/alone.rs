//! A server without a window: Forger --server [--world=NAME] [--creative]
//! [--port=NUMBER]. Everything else stands in `server.conf` beside the worlds;
//! the file is written at the first start.

use alloc::string::String;

use super::gate::{hash, invite};
use super::keys;
use super::lan::Door;
use super::rules::Rules;
use super::server::{Absent, Notice, Server};
use crate::math::floor;
use crate::sim::Sim;
use crate::survival::{Clock, STEP};
use crate::world::World;
use crate::{render, save};

pub fn run(options: &str) {
    let option = |name: &str| options.split_whitespace().find_map(|arg| arg.strip_prefix(name));
    let Some(mut rules) = settings() else { return };
    if let Some(world) = option("--world=") {
        rules.world = String::from(world);
    }
    if let Some(port) = option("--port=").and_then(|p| p.parse().ok()) {
        rules.port = port;
    }
    if options.split_whitespace().any(|arg| arg == "--creative") {
        rules.survival = false;
    }
    let (name, survival) = (rules.world.as_str(), rules.survival);
    let known = save::load_world_summaries().into_iter().find(|w| w.name == name || w.id == name);
    let seed = anyos_std::sys::uptime_ms().wrapping_mul(1664525).wrapping_add(1013904223);
    let Some(summary) = known.or_else(|| save::create_world(name, seed, survival)) else {
        anyos_std::println!("forger: the world could not be created");
        return;
    };
    let Some(mut snapshot) = save::load_world(&summary.id) else {
        anyos_std::println!("forger: the world could not be loaded");
        return;
    };
    let survival = snapshot.player.vitals.survival;
    let mut world = World::with_land(snapshot.summary.seed, snapshot.summary.land);
    world.modifications = core::mem::take(&mut snapshot.modifications);
    world.load_start();
    world.hosting = true;
    let mut sim = Sim::new(world);
    if let Some(weather) = snapshot.weather {
        weather.restore(&mut sim.weather);
    }
    sim.life.village.done = core::mem::take(&mut snapshot.favours);
    sim.life.village.markets = core::mem::take(&mut snapshot.markets);
    sim.life.lore = core::mem::take(&mut snapshot.lore);
    sim.rails.trains = core::mem::take(&mut snapshot.trains);
    let names = alloc::format!("worlds/{}/names.txt", summary.id);
    let Some(mut door) = Door::open(rules.clone(), &names, None) else {
        anyos_std::println!("forger: port {} is taken, or there is no key for this server", rules.port);
        return;
    };
    let mut server = Server::new(survival, rules.day, None);
    server.room = rules.limits.players;
    server.chat = rules.chat;
    server.greeting = rules.greeting.clone();
    server.absent = core::mem::take(&mut snapshot.guests);
    anyos_std::println!("forger: serving \"{}\" on port {}, {} players, {}, {}", summary.name, rules.port, rules.limits.players,
        if rules.internet { "open to the internet" } else { "local network only" },
        if rules.secret.is_some() { "with a password" } else { "without a password" });
    anyos_std::println!("forger: invitation: {}", invite(&alloc::format!("ADDRESS:{}", rules.port), &door.key()));
    render::set_day(rules.day, 8.0);
    let mut clock = Clock::default();
    let mut saved = anyos_std::sys::uptime_ms();
    loop {
        let now = anyos_std::sys::uptime_ms();
        let hour = render::hour(now);
        for _ in 0..clock.steps(now) {
            let mut effects = door.step(&mut server, &mut sim, hour);
            let people: alloc::vec::Vec<_> = server.people().collect();
            if people.is_empty() {
                // Nobody there, nothing happens.
                server.step(&mut sim, &effects, None, hour, STEP);
                continue;
            }
            let around: alloc::vec::Vec<_> = people.iter().map(|p| (floor(p.pos[0]), floor(p.pos[2]), 4)).collect();
            sim.world.stream_around(&around, 2, |_, _| {});
            effects.extend(sim.step(&people, render::dark(hour), STEP));
            server.step(&mut sim, &effects, None, hour, STEP);
        }
        for (who, what) in server.news.drain(..) {
            anyos_std::println!("forger: {} {}", who, match what {
                Notice::Joined => "joined",
                Notice::Left => "left",
                Notice::Said(_) => "wrote",
            });
        }
        if now.wrapping_sub(saved) > rules.save * 1000 {
            saved = now;
            snapshot.modifications = sim.moored();
            snapshot.guests = everybody(&server);
            snapshot.trains = sim.rails.trains.clone();
            snapshot.favours = sim.life.village.done.clone();
            snapshot.markets = sim.life.village.markets.clone();
            snapshot.lore = sim.life.lore.clone();
            snapshot.weather = Some(save::WeatherSnapshot::of(&sim.weather));
            save::save_world_snapshot(&snapshot);
        }
        anyos_std::process::sleep(4);
    }
}

/// The settings of the server. What is wrong in them is told, and then
/// nothing starts.
fn settings() -> Option<Rules> {
    const FILE: &str = "server.conf";
    let mut rules = match keys::read(FILE) {
        None => {
            let rules = Rules::default();
            keys::keep(FILE, &rules.write());
            anyos_std::println!("forger: wrote settings to {}/{}", save::data_root(), FILE);
            rules
        }
        Some(text) => match Rules::read(&text) {
            Ok(rules) => rules,
            Err(faults) => {
                for f in faults {
                    anyos_std::println!("forger: {} line {}: {}", FILE, f.line, f.what);
                }
                return None;
            }
        },
    };
    // The password itself stays on the disk no longer than it has to.
    if let Some(password) = rules.password.take() {
        rules.secret = Some(hash(&password, keys::fresh()?));
        if !keys::keep(FILE, &rules.write()) {
            anyos_std::println!("forger: {} cannot be written, so the password stays readable in it", FILE);
        }
    }
    if let Some(why) = rules.unsafe_because() {
        anyos_std::println!("forger: {}", why);
        return None;
    }
    Some(rules)
}

/// Things of all guests, there or not.
pub fn everybody(server: &Server) -> alloc::vec::Vec<Absent> {
    let mut all = server.absent.clone();
    for g in &server.guests {
        if let Some(name) = &g.name {
            all.retain(|a| a.name != *name);
            all.push(Absent { name: String::from(name.as_str()), pos: g.pos, counts: g.inventory.counts_snapshot() });
        }
    }
    all
}
