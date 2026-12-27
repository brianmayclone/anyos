//! Many guests at once over real connections: they walk, write, break off in
//! the middle and come back. For trying a server, without a picture.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::math::sin_cos;
use crate::net::client::{Client, News};
use crate::net::protocol::ToServer;
use crate::net::visit::{Came, Visit};
use crate::sim::Sim;
use crate::world::World;

const FORGER: &str = "/Applications/Forger.app/Forger";
pub const PASSWORD: &str = "Eikdal1903";

struct Bot {
    name: String,
    visit: Option<Visit>,
    client: Client,
    sim: Sim,
    pos: [f32; 3],
    yaw: f32,
    /// When it breaks off or comes back.
    turn: u32,
    begun: bool,
}

#[derive(Default)]
struct Tally {
    calls: u32,
    worlds: u32,
    breaks: u32,
    /// Connections that broke by themselves, and guests that stayed away.
    again: u32,
    lost: u32,
}

/// Start the server and the crowd beside this game.
pub fn begin(count: &str) {
    crate::net::keys::keep("server.conf", &format!("world = Crowd\nplayers = 24\nplayers-per-address = 24\ncalls-per-minute = 1000\npassword = {}\nsave = 10\n", PASSWORD));
    anyos_std::process::spawn_here(FORGER, "Forger --server");
    anyos_std::process::sleep(2500);
    anyos_std::process::spawn_here(FORGER, &format!("Forger --crowd-watch={}", count));
}

pub fn run(count: usize) {
    let mut dice = 12345u32;
    let mut roll = move |n: u32| {
        dice = dice.wrapping_mul(1664525).wrapping_add(1013904223);
        (dice >> 8) % n
    };
    let start = anyos_std::sys::uptime_ms();
    let mut bots: Vec<Bot> = (0..count.clamp(1, 20))
        .map(|i| {
            let name = format!("Gast{}", i + 1);
            let client = Client::new(&name);
            Bot { name, visit: None, client, sim: Sim::new(World::new(1)), pos: [0.0; 3], yaw: i as f32, turn: start + i as u32 * 150, begun: false }
        })
        .collect();
    let mut tally = Tally::default();
    let mut told = start;
    let mut beat = start;
    loop {
        let now = anyos_std::sys::uptime_ms();
        let walks = now.wrapping_sub(beat) > 60;
        if walks {
            beat = now;
        }
        for bot in &mut bots {
            let due = now.wrapping_sub(bot.turn) < 1 << 31;
            let Some(visit) = &mut bot.visit else {
                if due {
                    bot.visit = Visit::begin("127.0.0.1", &bot.name, PASSWORD, false);
                    bot.client = Client::new(&bot.name);
                    bot.begun = false;
                    bot.turn = now + 8000 + roll(20_000);
                    tally.calls += 1;
                }
                continue;
            };
            if due {
                // Gone without a word, as if the cable was pulled.
                bot.visit = None;
                bot.turn = now + 500 + roll(4000);
                tally.breaks += 1;
                continue;
            }
            match visit.read(&bot.name) {
                Came::Bytes(bytes) => {
                    for news in bot.client.receive(&bytes, &mut bot.sim) {
                        match news {
                            News::Begin { spawn, .. } => {
                                (bot.pos, bot.begun) = (spawn, true);
                                visit.played = true;
                                tally.worlds += 1;
                            }
                            News::Teleport(pos) => bot.pos = pos,
                            News::Lost(why) => {
                                anyos_std::println!("forger: crowd: {} was sent away: {}", bot.name, why);
                                tally.lost += 1;
                            }
                            _ => {}
                        }
                    }
                }
                Came::Failed(why) => {
                    anyos_std::println!("forger: crowd: {} stays outside: {:?}", bot.name, why);
                    tally.lost += 1;
                    bot.visit = None;
                    bot.turn = now + 3000;
                    continue;
                }
                // Not on purpose: the game calls again by itself.
                Came::Broke => {
                    tally.again += 1;
                    bot.begun = false;
                }
                Came::Again => bot.client = Client::new(&bot.name),
                Came::Nothing => bot.client.out.clear(),
                Came::Gone => {
                    tally.lost += 1;
                    bot.visit = None;
                    bot.turn = now + 3000;
                    continue;
                }
            }
            if bot.begun && walks {
                bot.yaw += (roll(100) as f32 - 50.0) * 0.004;
                let (s, c) = sin_cos(bot.yaw);
                bot.pos = [bot.pos[0] + s * 0.2, bot.pos[1], bot.pos[2] - c * 0.2];
                bot.client.send(ToServer::Move { pos: bot.pos, yaw: bot.yaw, pitch: 0.0 });
                if roll(200) == 0 {
                    bot.client.send(ToServer::Chat(String::from("Hallo zusammen!")));
                }
            }
            if let Some(visit) = &mut bot.visit {
                visit.write(&mut bot.client.out);
            }
        }
        if now.wrapping_sub(told) > 10_000 {
            told = now;
            let here = bots.iter().filter(|b| b.visit.is_some() && b.begun).count();
            anyos_std::println!("forger: crowd after {} s: {} here, {} calls, {} worlds, {} breaks, {} broke by themselves, {} lost", (now - start) / 1000, here, tally.calls, tally.worlds, tally.breaks, tally.again, tally.lost);
            crate::net::alone::tell("who");
        }
        anyos_std::process::sleep(4);
    }
}
