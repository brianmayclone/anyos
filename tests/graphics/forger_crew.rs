//! The campaign with several players: everybody works on the same story, has
//! talks and races of their own, and guests only see what the server tells.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
#[path = "../../apps/forger/src/tokamak.rs"]
mod tokamak;
#[path = "../../apps/forger/src/reactor.rs"]
mod reactor;
#[path = "../../apps/forger/src/research.rs"]
mod research;
#[path = "../../apps/forger/src/lab.rs"]
mod lab;
#[path = "../../apps/forger/src/archery.rs"]
mod archery;
#[path = "../../apps/forger/src/angling.rs"]
mod angling;
#[path = "../../apps/forger/src/fire.rs"]
mod fire;
#[path = "../../apps/forger/src/hearth.rs"]
mod hearth;
#[path = "../../apps/forger/src/block.rs"]
mod block;
#[path = "../../apps/forger/src/circuit.rs"]
mod circuit;
#[path = "../../apps/forger/src/inventory.rs"]
mod inventory;
#[path = "../../apps/forger/src/life.rs"]
mod life;
#[path = "../../apps/forger/src/math.rs"]
mod math;
#[path = "../../apps/forger/src/net.rs"]
mod net;
#[path = "../../apps/forger/src/noise.rs"]
mod noise;
#[path = "../../apps/forger/src/rest.rs"]
mod rest;
#[path = "../../apps/forger/src/plants.rs"]
mod plants;
#[path = "../../apps/forger/src/physics.rs"]
mod physics;
#[path = "../../apps/forger/src/machines.rs"]
mod machines;
#[path = "../../apps/forger/src/sim.rs"]
mod sim;
#[path = "../../apps/forger/src/diving.rs"]
mod diving;
#[path = "../../apps/forger/src/survival.rs"]
mod survival;
#[path = "../../apps/forger/src/weather.rs"]
mod weather;
#[path = "../../apps/forger/src/land.rs"]
mod land;
#[path = "../../apps/forger/src/relief.rs"]
mod relief;
#[path = "../../apps/forger/src/world.rs"]
mod world;
#[path = "../../apps/forger/src/beacon.rs"]
mod beacon;
#[path = "../../apps/forger/src/story.rs"]
mod story;
#[path = "../../apps/forger/src/campaign.rs"]
mod campaign;

/// What the story asks the system and the picture for.
pub use std::println;
pub mod sys {
    use std::sync::atomic::{AtomicU32, Ordering};
    pub static NOW: AtomicU32 = AtomicU32::new(1000);
    pub fn uptime_ms() -> u32 {
        NOW.load(Ordering::Relaxed)
    }
}
mod player {
    pub const EYE_HEIGHT: f32 = 1.62;
}
mod render {
    pub fn hour(_: u32) -> f32 {
        9.0
    }
    pub fn dark(_: f32) -> bool {
        false
    }
    pub mod smoke {
        pub struct Disc {
            pub pos: [f32; 3],
            pub wide: f32,
            pub high: f32,
            pub light: f32,
            pub dense: f32,
        }
    }
}

use beacon::Beacons;
use campaign::{course, shared, Campaign};
use life::village::NAMES;
use life::Species;
use math::*;
use net::client::{Client, News};
use net::protocol::*;
use net::server::Server;
use net::telling::{line, Board, Cue, Part, Row, Tone, Voice};
use sim::Sim;
use story::choices::COAL;
use story::tasks::BOILER;
use story::{Story, Who};
use world::World;

use story::Facts;
const PLENTY: Facts = Facts { carries: &|_| u16::MAX, stands: &|_| u16::MAX, joined: 99, stop: None, depth: 99.0, rides: true, homes: 99, water: None, blown: true, works: &|_| 99, power: 999.0, lit: 99, caught: true, places: 9, staked: [31; 2], line: 63, built: [7; 2], read: 15, known: u32::MAX, chain: 9999.0, sealed: 100, closed: 255, spring: true, dry: 7, flooded: true, lower: 99, ring: [99; 7], burns: 9999.0, cities: 2, pages: 1, temples: 1, sailed: 400, under: 99, above: 255, herd: 9, kinds: 6, quenched: 60, fed: 40, icefish: 1, frozen: 400, beacon: true, voyage: 900, home: true, rescued: 1, smuggled: 1, trail: 1, culled: 1, raids: 1, led: 1, shed: true, second: true, record: true, copied: 1, street: 1, skill: 5, branch: true, cargo: 999, posted: 1, glass: 99, swift: 200, dash: true };
const DT: f32 = 1.0 / 60.0;

struct Guest {
    link: usize,
    client: Client,
    sim: Sim,
    pos: V3,
    news: Vec<News>,
}

impl Guest {
    fn board(&self) -> &Board {
        self.news.iter().rev().find_map(|n| if let News::Story(b) = n { Some(b) } else { None }).expect("a board")
    }
    fn story(&self) -> Story {
        Story::unpack(&self.board().story).unwrap()
    }
    fn heard(&self, text: &str) -> bool {
        self.news.iter().any(|n| matches!(n, News::Cue(Cue::Say(_, l)) if l.text == text))
    }
}

/// A server without a player of its own.
struct Game {
    server: Server,
    sim: Sim,
    campaign: Option<Campaign>,
    beacons: Beacons,
    guests: Vec<Guest>,
    steps: u32,
}

fn game(story: Story) -> Game {
    let of = land::for_story(42);
    let mut world = World::with_land(of.seed, of.land);
    world.load_start();
    world.hosting = true;
    let mut sim = Sim::new(world);
    sim.rails.trains = physics::train::Rails::at_the_station(&sim.world);
    Game { server: Server::new(true, 600, None), sim, campaign: Some(Campaign::new(story)), beacons: Beacons::default(), guests: Vec::new(), steps: 0 }
}

impl Game {
    fn join(&mut self, name: &str) -> usize {
        let link = self.guests.len() + 10;
        assert!(self.server.open(link));
        self.guests.push(Guest { link, client: Client::new(name), sim: Sim::new(World::new(1)), pos: [0.0; 3], news: Vec::new() });
        self.run(3);
        let g = self.guests.last_mut().unwrap();
        let Some(News::Begin { spawn, .. }) = g.news.first() else { panic!("{:?}", g.news) };
        g.pos = *spawn;
        self.run(40);
        self.guests.len() - 1
    }

    fn run(&mut self, steps: usize) {
        for _ in 0..steps {
            sys::NOW.fetch_add(16, std::sync::atomic::Ordering::Relaxed);
            for g in &mut self.guests {
                g.client.step(&mut g.sim, g.pos, 0.3, 0.1, DT);
                let bytes = std::mem::take(&mut g.client.out);
                self.server.receive(g.link, &bytes, &mut self.sim, 9.0);
            }
            let people: Vec<_> = self.server.people().collect();
            let effects = self.sim.step(&people, false, DT);
            self.server.step(&mut self.sim, &effects, None, 9.0, DT);
            shared::serve(&mut self.sim, &mut self.campaign, &self.beacons, None, &mut self.server);
            self.steps += 1;
            if self.steps % 30 == 0 {
                shared::act(&mut self.sim, &mut self.campaign, &self.beacons, None, Some(&mut self.server), course::tick);
                shared::show(&mut self.sim, &mut self.campaign, &self.beacons, &mut self.server);
            }
            for g in &mut self.guests {
                let Some(s) = self.server.guests.iter_mut().find(|s| s.link == g.link) else { continue };
                assert_eq!(s.gone, None);
                for piece in std::mem::take(&mut s.out).chunks(777) {
                    g.news.extend(g.client.receive(piece, &mut g.sim));
                }
            }
        }
    }

    fn send(&mut self, at: usize, what: ToServer) {
        self.guests[at].client.send(what);
        self.run(8);
    }

    /// Somebody of the story comes to a guest.
    fn person(&mut self, who: Who, at: usize) -> u32 {
        let pos = add(self.guests[at].pos, [1.2, 0.0, 0.0]);
        let c = self.sim.life.add(Species::Villager, pos);
        c.master = NAMES.iter().position(|n| *n == who.name()).unwrap() as u32;
        c.id
    }

    fn give(&mut self, at: usize, id: block::Id, n: u16) {
        self.server.guests[at].inventory.gain(id, n);
    }

    fn count(&self, at: usize, id: block::Id) -> u16 {
        self.server.guests[at].inventory.count(id)
    }
}

/// The story once the first village was reached.
fn begun() -> Story {
    let mut done = Story::default().pack();
    done[0] |= 1;
    Story::unpack(&done).unwrap()
}

#[test]
fn everybody_reads_the_letter_and_closes_only_their_own() {
    let mut g = game(Story::default());
    let (a, b) = (g.join("Ada"), g.join("Bo"));
    for at in [a, b] {
        assert_eq!(g.guests[at].board().tale, Some((Voice::Letter, None)));
    }
    g.send(a, ToServer::Hush);
    assert_eq!(g.guests[a].board().tale, None);
    g.run(60);
    assert_eq!(g.guests[a].board().tale, None);
    assert_eq!(g.guests[b].board().tale, Some((Voice::Letter, None)));
}

#[test]
fn two_guests_mend_the_boiler_together() {
    let mut g = game(begun());
    let (a, b) = (g.join("Ada"), g.join("Bo"));
    let jorin = g.person(Who::Jorin, a);
    g.guests[b].pos = g.guests[a].pos;
    g.server.guests[1].pos = g.guests[a].pos;
    g.run(40);
    assert!(g.guests[a].story().open().any(|t| t.number == BOILER));
    let engine = g.sim.rails.seen.iter().find(|c| c.kind == block::LOCO).unwrap().id;
    assert!(g.server.cold.contains(&engine));
    for at in [a, b] {
        for id in [block::IRON_ORE, block::COAL_ORE] {
            let n = g.count(at, id);
            assert!(g.server.guests[at].inventory.trade((id, n), (block::AIR, 0)) || n == 0);
        }
    }
    g.give(a, block::IRON_ORE, 25);
    g.give(b, block::IRON_ORE, 100);
    g.give(b, block::COAL_ORE, 100);
    // The first talk only tells what is missing, the second hands it over.
    g.send(a, ToServer::Talk(jorin));
    assert_eq!(g.guests[a].board().tale, Some((Voice::Cast(Who::Jorin as u8), Some(BOILER))));
    assert_eq!(g.guests[b].board().tale.filter(|t| t.0 != Voice::Letter), None);
    g.send(a, ToServer::Talk(jorin));
    assert_eq!(g.count(a, block::IRON_ORE), 0);
    let row = |g: &Game, at: usize| *g.guests[at].board().rows.iter().find(|r| r.task == BOILER && r.need == 0).unwrap();
    assert_eq!((row(&g, a).has, row(&g, b).has, row(&g, b).all), (25, 25, 40));
    g.send(b, ToServer::Talk(jorin));
    g.send(b, ToServer::Talk(jorin));
    g.run(60);
    assert_eq!((g.count(b, block::IRON_ORE), g.count(b, block::COAL_ORE)), (85, 40));
    for at in [a, b] {
        assert!(g.guests[at].story().is_done(BOILER));
        assert!(g.guests[at].heard("Task done: {}"));
    }
    assert!(!g.server.cold.contains(&engine));
    // Whoever comes later finds the story as it stands.
    let c = g.join("Cid");
    assert!(g.guests[c].story().is_done(BOILER) && g.guests[c].board().tale.is_none());
}

#[test]
fn one_answer_counts_for_all_and_nobody_answers_unasked() {
    let mut story = Story::default();
    while story.question().is_none_or(|q| q.0 != COAL) {
        Who::ALL.into_iter().for_each(|w| while story.hand(w, |_| 500).is_ok() {});
        story.check(&PLENTY);
    }
    let asker = story.open().find(|t| t.needs.contains(&story::tasks::Need::Decide(COAL))).unwrap().told.unwrap().0;
    let mut g = game(story);
    let (a, b) = (g.join("Ada"), g.join("Bo"));
    g.send(b, ToServer::Choose(0));
    assert_eq!(g.guests[a].story().way(COAL), None, "nobody has asked them");
    let id = g.person(asker, a);
    g.send(a, ToServer::Talk(id));
    assert!(g.guests[a].board().tale.is_some());
    g.send(a, ToServer::Choose(9));
    g.send(b, ToServer::Choose(0));
    assert_eq!(g.guests[a].story().way(COAL), None);
    g.send(a, ToServer::Choose(1));
    g.run(40);
    for at in [a, b] {
        assert_eq!(g.guests[at].story().way(COAL), Some(1));
        assert!(g.guests[at].heard("You have decided: {}"));
    }
}

#[test]
fn whoever_leaves_takes_only_their_own_part() {
    let mut g = game(begun());
    let (a, b) = (g.join("Ada"), g.join("Bo"));
    let id = g.person(Who::Jorin, b);
    g.send(b, ToServer::Talk(id));
    assert!(g.guests[b].board().tale.is_some_and(|t| t.1 == Some(BOILER)));
    let link = g.guests[a].link;
    g.server.close(link);
    g.guests.remove(a);
    g.run(120);
    let b = 0;
    assert!(g.guests[b].board().tale.is_some_and(|t| t.1 == Some(BOILER)));
    // Nobody is left, and the next one finds the story again.
    let before = g.campaign.as_ref().unwrap().story.clone();
    let link = g.guests[b].link;
    g.server.close(link);
    g.guests.clear();
    g.run(120);
    let c = g.join("Cid");
    assert_eq!(g.guests[c].story(), before);
    assert_eq!(g.guests[c].board().tale, None);
}

#[test]
fn boards_and_cues_survive_the_way_and_nonsense_does_not() {
    let board = Board {
        story: begun().pack(),
        rows: vec![Row { task: 3, need: 1, has: 70_000, all: 80_000 }],
        marks: vec![([-900, 12_000], "The plant".into())],
        record: Some(77),
        dash: None,
        mail: Some((-1, -20)),
        tale: Some((Voice::Local(4, -2), Some(9))),
    };
    let told = line("{} {} {}").text("Coal").number(4).name("Eikdal".into());
    let all = [
        ToGuest::Story(Board::default()),
        ToGuest::Story(board),
        ToGuest::Cue(Cue::Say("Mara".into(), told.clone())),
        ToGuest::Cue(Cue::Near(Tone::Saw, 0.5)),
        ToGuest::Cue(Cue::At(Tone::Splash, [1.0, 2.0, 3.0], 1.0, 20.0)),
        ToGuest::Cue(Cue::Hour(21.5)),
    ];
    for m in all {
        let bytes = m.encode();
        assert_eq!(ToGuest::decode(&bytes[2..]), Some(m));
        for cut in 2..bytes.len() {
            assert_eq!(ToGuest::decode(&bytes[2..cut]), None);
        }
        for i in 2..bytes.len() {
            for v in [0, 1, 127, 255] {
                let mut bad = bytes.clone();
                bad[i] = v;
                _ = ToGuest::decode(&bad[2..]);
            }
        }
    }
    assert!(matches!(&told.parts[0], Part::Text(t) if t == "Coal"));
    for m in [ToServer::Choose(2), ToServer::Hush, ToServer::Read([1, 60, -4])] {
        assert_eq!(ToServer::decode(&m.encode()[2..]), Some(m));
    }
}
