//! A server without a window: Forger --server [--world=NAME] [--creative]
//! [--story] [--port=NUMBER]. Everything else stands in `server.conf` beside the worlds;
//! the file is written at the first start. Forger --tell=stop gives an order to
//! the running server, see `orders`.

use alloc::string::String;

use super::gate::{hash, invite};
use super::inbox::{self, Inbox};
use super::keys;
use super::lan::Door;
use super::orders::Order;
use super::rules::Rules;
use super::commands::Deed;
use super::server::{Absent, Notice, Server};
use super::steward;
use super::telling::Cue;
use crate::beacon::Beacons;
use crate::campaign::{course, shared, Campaign};
use crate::math::floor;
use crate::story::tasks;
use crate::sim::Sim;
use crate::survival::{Clock, STEP};
use crate::world::World;
use crate::{save, saver};

/// Steps between two looks at the tasks of the story.
const LOOK: u32 = 30;

/// True if the server was ended on purpose, false if it could not start.
pub fn run(options: &str) -> bool {
    // From the first question on, the system can ask to stop.
    let stop = anyos_std::process::stop_requested;
    if stop() {
        return true;
    }
    let option = |name: &str| options.split_whitespace().find_map(|arg| arg.strip_prefix(name));
    let Some(mut rules) = settings() else { return false };
    if let Some(world) = option("--world=") {
        rules.world = String::from(world);
    }
    if let Some(port) = option("--port=").and_then(|p| p.parse().ok()) {
        rules.port = port;
    }
    if options.split_whitespace().any(|arg| arg == "--creative") {
        rules.survival = false;
    }
    rules.story |= options.split_whitespace().any(|arg| arg == "--story");
    let (name, survival) = (rules.world.as_str(), rules.survival);
    let known = save::load_world_summaries().into_iter().find(|w| w.name == name || w.id == name);
    let seed = anyos_std::sys::uptime_ms().wrapping_mul(1664525).wrapping_add(1013904223);
    let Some(summary) = known.or_else(|| if rules.story { crate::theatre::create(name, seed) } else { save::create_world(name, seed, survival) }) else {
        anyos_std::println!("forger: the world could not be created");
        return false;
    };
    let Some(mut snapshot) = save::load_world(&summary.id) else {
        anyos_std::println!("forger: the world could not be loaded");
        return false;
    };
    let survival = snapshot.player.vitals.survival;
    let mut world = World::with_land(snapshot.summary.seed, snapshot.summary.land);
    world.modifications = core::mem::take(&mut snapshot.modifications);
    world.load_start();
    world.hosting = true;
    let mut sim = Sim::new(world);
    snapshot.wake(&mut sim);
    let mut campaign = snapshot.story.take().map(Campaign::new);
    if let Some(c) = &campaign {
        let done = tasks::all().filter(|t| c.story.is_done(t.number)).count();
        anyos_std::println!("forger: the campaign stands in chapter {}, {} tasks are done", c.story.chapter(), done);
    }
    let mut beacons = Beacons::default();
    let mut look = 0;
    let names = alloc::format!("worlds/{}/names.txt", summary.id);
    let Some(mut door) = Door::open(rules.clone(), &names, None) else {
        anyos_std::println!("forger: port {} is taken, or there is no key for this server", rules.port);
        return false;
    };
    let mut server = Server::new(survival, rules.day, None);
    server.room = rules.limits.players;
    server.chat = rules.chat;
    server.vigil.share = rules.sleepers;
    server.greeting = rules.greeting.clone();
    server.absent = core::mem::take(&mut snapshot.guests);
    anyos_std::println!("forger: serving \"{}\" on port {}, {} players, {}, {}", summary.name, rules.port, rules.limits.players,
        if rules.internet { "open to the internet" } else { "local network only" },
        if rules.secret.is_some() { "with a password" } else { "without a password" });
    anyos_std::println!("forger: invitation: {}", invite(&alloc::format!("ADDRESS:{}", rules.port), &door.key()));
    crate::clock::set_day(rules.day, 8.0);
    let Some(inbox) = Inbox::open() else {
        anyos_std::println!("forger: no thread for the orders");
        return false;
    };
    let mut clock = Clock::default();
    let mut saved = anyos_std::sys::uptime_ms();
    let mut ending = false;
    let mut wanted = false;
    let mut last = anyos_std::sys::uptime_ms();
    let mut pause = 0;
    loop {
        let now = anyos_std::sys::uptime_ms();
        pause = pause.max(now.wrapping_sub(last));
        last = now;
        let hour = crate::clock::hour(now);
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
            sim.hour = hour;
            sim.shielded = server.shielded().collect();
            sim.armoured = server.armoured().collect();
            effects.extend(sim.step(&people, crate::rest::dark(hour), STEP));
            server.step(&mut sim, &effects, None, hour, STEP);
            // The story goes on with whoever is there.
            let mut cues = shared::serve(&mut sim, &mut campaign, &beacons, None, &mut server);
            look += 1;
            if look >= LOOK {
                look = 0;
                beacons.look(&sim.world, now);
                cues.extend(shared::act(&mut sim, &mut campaign, &beacons, None, Some(&mut server), course::tick).1);
                shared::show(&mut sim, &mut campaign, &beacons, &mut server);
            }
            for cue in cues {
                if let Cue::Hour(hour) = cue {
                    crate::clock::set_day(rules.day, hour);
                }
            }
        }
        let asked = steward::listen(&mut door, &mut server, &mut sim, None);
        wanted |= asked.save;
        for deed in asked.deeds {
            if let Deed::Hour(hour) = deed {
                crate::clock::set_day(rules.day, hour);
            }
        }
        if core::mem::take(&mut server.morning) {
            crate::clock::set_day(rules.day, crate::rest::MORNING);
        }
        for (who, what) in server.news.drain(..) {
            match what {
                Notice::Joined => anyos_std::println!("forger: {} joined", who),
                Notice::Left => anyos_std::println!("forger: {} left", who),
                Notice::Died(cause) => anyos_std::println!("forger: {} has died: {}", who, cause.words()),
                // Talk is private, and it could fill the log.
                Notice::Said(_) => {}
            }
        }
        let due = now.wrapping_sub(saved) > rules.save * 1000;
        for order in inbox.orders() {
            match order {
                Order::Stop => ending = true,
                Order::Save => wanted = true,
                Order::Who => {
                    obey(Order::Who, &mut door, &mut server);
                    // How long guests had to wait at most since the last time.
                    anyos_std::println!("forger: longest turn {} ms", core::mem::take(&mut pause));
                }
                other => obey(other, &mut door, &mut server),
            }
        }
        let save_now = due || wanted;
        ending |= stop();
        if ending {
            server.guests.iter_mut().for_each(|g| g.gone = Some("The server is closing."));
        }
        if saver::outcome() == Some(false) {
            anyos_std::println!("{}", UNSAVED);
        }
        // A slow disk is not asked for more than it can do; the end waits.
        if (save_now && !saver::busy()) || ending {
            saved = now;
            wanted = false;
            snapshot.keep(&sim);
            snapshot.story = campaign.as_ref().map(|c| c.story.clone());
            snapshot.guests = everybody(&server);
            saver::begin(snapshot.clone());
            if ending {
                let done = saver::settle() == Some(true);
                door.flush();
                anyos_std::println!("{}", if done { "forger: saved" } else { UNSAVED });
            }
        }
        if ending {
            // The last words to the guests still have to leave.
            door.step(&mut server, &mut sim, hour);
            anyos_std::process::sleep(300);
            anyos_std::println!("forger: server ended");
            return true;
        }
        anyos_std::process::sleep(4);
    }
}

const UNSAVED: &str = "forger: THE WORLD COULD NOT BE SAVED";

/// Forger --tell=ORDER: hand an order to the server on this machine. Only
/// who may write its files can do that. True if a server took it.
pub fn tell(order: &str) -> bool {
    if super::orders::read(order).is_none() {
        anyos_std::println!("forger: orders are: stop, save, who, say TEXT, kick NAME, ban NAME, pardon NAME, forget NAME, trust NAME, distrust NAME");
        return false;
    }
    let answer = inbox::post(order);
    anyos_std::println!("forger: {}", match answer {
        Ok(true) => "the server has the order",
        Ok(false) => "no server answers",
        Err(()) => "the order could not be written",
    });
    answer == Ok(true)
}

fn obey(order: Order, door: &mut Door, server: &mut Server) {
    match &order {
        Order::Say(text) => server.say("", text),
        Order::Who => {
            for g in &server.guests {
                anyos_std::println!("forger: here: {}", g.name.as_deref().unwrap_or("(coming in)"));
            }
            anyos_std::println!("forger: {} of {} players", server.guests.len(), server.room);
        }
        _ => {}
    }
    let done = steward::manage(&order, door, server);
    anyos_std::println!("forger: {:?}: {}", order, if done { "done" } else { "nobody by that name" });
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
        if let Some(kept) = g.kept() {
            all.retain(|a| a.name != kept.name);
            all.push(kept);
        }
    }
    all
}
