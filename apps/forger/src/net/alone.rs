//! A server without a window: Forger --server [--world=NAME] [--creative].

use alloc::string::String;

use super::lan::Door;
use super::server::{Absent, Notice, Server};
use crate::math::floor;
use crate::sim::Sim;
use crate::survival::{Clock, STEP};
use crate::world::World;
use crate::{render, save};

pub fn run(options: &str) {
    let option = |name: &str| options.split_whitespace().find_map(|arg| arg.strip_prefix(name));
    let name = option("--world=").unwrap_or("Server");
    let survival = !options.split_whitespace().any(|arg| arg == "--creative");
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
    let Some(mut door) = Door::open(&summary.name) else {
        anyos_std::println!("forger: port {} is taken", super::protocol::PORT);
        return;
    };
    let mut server = Server::new(survival, 600, None);
    server.absent = core::mem::take(&mut snapshot.guests);
    anyos_std::println!("forger: serving \"{}\" on port {}", summary.name, super::protocol::PORT);
    render::set_day(600, 8.0);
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
        if now.wrapping_sub(saved) > 30_000 {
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
