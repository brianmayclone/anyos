//! Server and guests talk through memory. Also with broken, greedy and
//! cheating guests.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/lib.rs"]
mod core_game;
pub use core_game::*;

use life::farm::{Farm, Tie};
use life::{Order, Species};
use math::*;
use net::client::{Client, News};
use net::protocol::*;
use net::server::{Server, GUESTS};
use sim::Sim;
use world::World;

const DT: f32 = 1.0 / 60.0;

struct Guest {
    link: usize,
    client: Client,
    sim: Sim,
    pos: V3,
    pitch: f32,
    news: Vec<News>,
}

struct Game {
    server: Server,
    sim: Sim,
    guests: Vec<Guest>,
    hour: f32,
}

fn game(survival: bool) -> Game {
    let mut world = World::new(164);
    world.ensure_chunks_around(0, 0, 3);
    world.hosting = true;
    Game { server: Server::new(survival, 600, Some("Host".into())), sim: Sim::new(world), guests: Vec::new(), hour: 9.0 }
}

impl Game {
    fn join(&mut self, name: &str) -> usize {
        let link = self.guests.len() + 10;
        assert!(self.server.open(link));
        self.guests.push(Guest { link, client: Client::new(name), sim: Sim::new(World::new(1)), pos: [0.0; 3], pitch: 0.1, news: Vec::new() });
        self.run(3);
        let g = self.guests.last_mut().unwrap();
        let Some(News::Begin { spawn, .. }) = g.news.first() else { panic!("{:?}", g.news) };
        g.pos = *spawn;
        g.sim.world.ensure_chunks_around(0, 0, 3);
        self.guests.len() - 1
    }

    fn run(&mut self, steps: usize) {
        for _ in 0..steps {
            for g in &mut self.guests {
                g.client.step(&mut g.sim, g.pos, 0.3, g.pitch, DT);
                let bytes = std::mem::take(&mut g.client.out);
                self.server.receive(g.link, &bytes, &mut self.sim, self.hour);
            }
            let people: Vec<_> = self.server.people().collect();
            let effects = self.sim.step(&people, false, DT);
            self.server.step(&mut self.sim, &effects, None, self.hour, DT);
            for g in &mut self.guests {
                let Some(s) = self.server.guests.iter_mut().find(|s| s.link == g.link) else { continue };
                // In odd pieces, like a real connection.
                for piece in std::mem::take(&mut s.out).chunks(777) {
                    g.news.extend(g.client.receive(piece, &mut g.sim));
                }
            }
        }
    }

    fn gone(&self, link: usize) -> Option<&'static str> {
        self.server.guests.iter().find(|g| g.link == link).unwrap().gone
    }
}

fn below(g: &Game, at: usize) -> [i32; 3] {
    let p = g.guests[at].pos;
    [floor(p[0]), floor(p[1]) - 1, floor(p[2]) + 1]
}

fn same(a: &World, b: &World) {
    for (at, id) in &a.modifications {
        assert_eq!(b.get_block(at.0, at.1, at.2), a.get_block(at.0, at.1, at.2), "{at:?} {id}");
    }
}

/// The server tells which chunks stay as an older game made them.
#[test]
fn a_guest_sees_the_same_ground_in_an_old_world() {
    let mut g = game(false);
    let mut world = World::with_land(7, 7);
    let rows: Vec<_> = (0..5000).map(|i| [-20 + i % 2 * 9, i - 2500, 5]).collect();
    let trodden = [[5, 6, 7]];
    world.settle(world.lake(), land::kept::Kept::of(&rows), land::kept::Kept::of(&trodden));
    world.ensure_chunks_around(0, 0, 12);
    world.hosting = true;
    g.sim = Sim::new(world);
    let a = g.join("Ada");
    let guest = &mut g.guests[a].sim.world;
    assert_eq!(guest.lines.kept.rows(), g.sim.world.lines.kept.rows());
    assert_eq!(guest.lines.trodden.rows(), trodden);
    guest.ensure_chunks_around(0, 0, 12);
    let mut other = World::with_land(7, 7);
    other.ensure_chunks_around(0, 0, 12);
    let mut open = 0;
    for (x, z) in (-190..190).flat_map(|x| (-190..190).map(move |z| (x, z))) {
        for y in 40..130 {
            assert_eq!(guest.get_block(x, y, z), g.sim.world.get_block(x, y, z), "{x} {y} {z}");
            open += (guest.get_block(x, y, z) != other.get_block(x, y, z)) as u32;
        }
    }
    assert!(open > 20, "{open}");
}

#[test]
fn two_guests_share_a_world() {
    let mut g = game(false);
    g.sim.world.set_block(3, 100, 3, block::GLASS);
    let a = g.join("Ada");
    let b = g.join("Ada");
    assert_eq!(g.guests[b].sim.world.get_block(3, 100, 3), block::GLASS);
    g.run(20);
    let names: Vec<_> = g.guests[a].client.others.iter().map(|o| o.name.clone()).collect();
    assert_eq!(names, ["Host", "Ada 2"]);
    assert_eq!(g.guests[b].client.seen().count(), 1);

    let c = below(&g, a);
    g.run(60);
    let id = g.sim.world.get_block(c[0], c[1], c[2]);
    assert!(block::is_breakable(id));
    g.guests[a].client.send(ToServer::Break(c));
    g.run(10);
    assert_eq!(g.guests[b].sim.world.get_block(c[0], c[1], c[2]), g.sim.world.get_block(c[0], c[1], c[2]));
    assert_ne!(g.sim.world.get_block(c[0], c[1], c[2]), id);
    g.guests[b].client.send(ToServer::Place(c, block::BRICK));
    g.guests[b].client.send(ToServer::Chat("hello".into()));
    g.run(10);
    assert_eq!(g.guests[a].sim.world.get_block(c[0], c[1], c[2]), block::BRICK);
    assert!(g.guests[a].news.contains(&News::Said { from: "Ada 2".into(), text: "hello".into() }));
    assert_eq!(g.server.guests[1].inventory.count(block::BRICK), 63);
    same(&g.sim.world, &g.guests[a].sim.world);

    g.guests[a].client.send(ToServer::CallHelper);
    g.run(10);
    let helper = g.guests[b].sim.life.creatures.iter().find(|c| c.species == Species::Helper).unwrap().id;
    // Only the master gives orders.
    g.guests[b].client.send(ToServer::Order { helper, order: Order::Stay });
    g.run(10);
    let order = |g: &Game| g.sim.life.creatures.iter().find(|c| c.id == helper).unwrap().order;
    assert_eq!(order(&g), Order::Follow);
    g.guests[a].client.send(ToServer::Order { helper, order: Order::Stay });
    g.run(10);
    assert_eq!(order(&g), Order::Stay);

    g.server.close(g.guests[b].link);
    g.run(5);
    assert_eq!(g.guests[a].client.others.len(), 1);
    // Back again with the same supplies.
    let link = 99;
    g.server.open(link);
    g.guests[b] = Guest { link, client: Client::new("Ada 2"), sim: Sim::new(World::new(1)), pos: [0.0; 3], pitch: 0.1, news: vec![] };
    g.run(5);
    assert!(g.guests[b].news.iter().any(|n| matches!(n, News::Supplies(c) if c[block::BRICK as usize] == 63)));
}

#[test]
fn a_falling_tower_looks_the_same_at_the_guest() {
    let mut g = game(false);
    let a = g.join("Ada");
    let p = g.guests[a].pos;
    let (x, y, z) = (floor(p[0]), 110, floor(p[2]) - 4);
    for h in 0..6 {
        for d in 0..4 {
            g.sim.world.set_block(x + d, y + h, z, block::BRICK);
        }
    }
    g.sim.changed([x, y, z], p);
    g.run(8);
    assert!(!g.guests[a].sim.bodies.bodies.is_empty());
    g.run(1500);
    assert!(g.guests[a].sim.bodies.bodies.is_empty());
    same(&g.sim.world, &g.guests[a].sim.world);
}

#[test]
fn cheating_changes_nothing() {
    let mut g = game(true);
    let a = g.join("Eve");
    g.run(120);
    let c = below(&g, a);
    let before = g.sim.world.modifications.clone();
    let far = [c[0] + 30, c[1], c[2]];
    for wish in [
        ToServer::Break(far),
        ToServer::Break([c[0], 0, c[2]]),
        ToServer::Place([c[0], c[1] + 2, c[2]], block::DIAMOND_ORE),
        ToServer::Craft(200),
        ToServer::Hit(12345),
        ToServer::Order { helper: 7, order: Order::Build },
    ] {
        g.guests[a].client.send(wish);
    }
    g.run(5);
    assert_eq!(g.sim.world.modifications, before);
    assert_eq!(g.server.guests[0].inventory.counts_snapshot(), [0; block::KINDS]);
    // Faster than any hand: only the first few come through.
    for d in 0..6 {
        for e in 0..4 {
            g.guests[a].client.send(ToServer::Break([c[0] - 2 + d, c[1], c[2] - 2 + e]));
        }
    }
    g.run(2);
    let dug = g.sim.world.modifications.values().filter(|&&id| id == block::AIR).count();
    assert!((1..=7).contains(&dug), "{dug} at once");
    // A leap across the land is taken back.
    let real = g.server.guests[0].pos;
    g.guests[a].pos = add(real, [80.0, 0.0, 0.0]);
    g.run(10);
    assert!(g.guests[a].news.iter().any(|n| matches!(n, News::Teleport(_))));
    assert!(length(sub(g.server.guests[0].pos, real)) < 1.0);
    // Everything else is dropped with the guest.
    assert_eq!(g.gone(g.guests[a].link), None);
}

#[test]
fn broken_and_hostile_bytes_only_end_the_connection() {
    let mut random = Random(77);
    for round in 0..3000u32 {
        let mut g = Server::new(true, 600, None);
        let mut sim = Sim::new(World::new(1));
        g.open(1);
        if round % 2 == 0 {
            g.receive(1, &ToServer::Hello { name: "x".into() }.encode(), &mut sim, 1.0);
        }
        let mut bytes = ToServer::Move { pos: [0.5, 90.0, 0.5], yaw: 0.0, pitch: 0.0 }.encode();
        bytes.extend(ToServer::Place([1, 2, 3], 4).encode());
        for _ in 0..1 + random.next() % 4 {
            let at = random.next() as usize % bytes.len();
            bytes[at] = random.next() as u8;
        }
        g.receive(1, &bytes, &mut sim, 1.0);
        let junk: Vec<u8> = (0..random.next() % 600).map(|_| random.next() as u8).collect();
        g.receive(1, &junk, &mut sim, 1.0);
    }
    let mut g = game(true);
    let a = g.join("Eve");
    let link = g.guests[a].link;
    for value in [f32::NAN, f32::INFINITY, 1.0e30] {
        let bytes = ToServer::Move { pos: [value, 0.0, 0.0], yaw: 0.0, pitch: 0.0 }.encode();
        assert_eq!(ToServer::decode(&bytes[2..]), None);
    }
    g.server.receive(link, &[0xFF, 0xFF], &mut g.sim, 1.0);
    assert!(g.gone(link).is_some());

    // A flood, a missing greeting, a full house and silence.
    let mut g = game(true);
    let a = g.join("Eve");
    let flood: Vec<u8> = (0..5000).flat_map(|_| ToServer::CallHelper.encode()).collect();
    let link = g.guests[a].link;
    g.server.receive(link, &flood, &mut g.sim, 1.0);
    assert_eq!(g.gone(link), Some("too many messages"));
    let mut s = Server::new(true, 600, None);
    for link in 0..GUESTS {
        assert!(s.open(link));
    }
    assert!(!s.open(100));
    s.receive(0, &ToServer::Craft(1).encode(), &mut g.sim, 1.0);
    assert!(s.guests[0].gone.is_some());
    for _ in 0..1000 {
        s.step(&mut g.sim, &[], None, 1.0, DT);
    }
    assert!(s.guests.iter().all(|g| g.gone.is_some()));
}

#[test]
fn a_hostile_server_cannot_harm_a_guest() {
    let mut random = Random(5);
    let messages = [
        ToGuest::Welcome { id: 2, seed: 1, land: 0, lake: None, survival: true, spawn: [0.0; 3], day_seconds: 600, hour: 9.0 }.encode(),
        ToGuest::Kept(vec![[-3, 9, 40]; 50]).encode(),
        ToGuest::Edits(vec![([1, 2, 3], 4); 50]).encode(),
        ToGuest::Body { id: 1, pivot: [0.0; 3], tips: Some([1.0, 0.0, 0.0]), parts: vec![([0, 80, 0], 9); 20] }.encode(),
        ToGuest::Supplies([3; block::KINDS]).encode(),
        ToGuest::Flames { fire: vec![([1, 70, -3], 200)], spits: vec![([4, 70, -3], block::FISH, 90)] }.encode(),
        ToGuest::Volcanoes(vec![([1200, -640], 61.5), ([-900, 40], 0.0)]).encode(),
        ToGuest::Labs {
            vessels: vec![([1, 80, 2], lab::Vessel { stuff: [(lab::Stuff::Acid, 2.0), (lab::Stuff::Water, 5.0)].into(), heat: 60.0, burner: 1, fizz: 0.5 })],
            acid: vec![[2, 80, 2]],
        }.encode(),
        ToGuest::Arrows {
            arrows: vec![archery::Arrow::shown(3, [1.0, 90.0, 2.0], [0.0, 1.0, -20.0], archery::Held::Beast(4, [0.1, 0.5, 0.2]), true)],
            draws: vec![(2, 200)],
        }.encode(),
        ToGuest::Chat { from: "a".into(), text: "b".into() }.encode(),
    ];
    for _ in 0..3000 {
        let mut client = Client::new("x");
        let mut sim = Sim::new(World::new(1));
        let mut bytes: Vec<u8> = messages.concat();
        for _ in 0..random.next() % 5 {
            let at = random.next() as usize % bytes.len();
            bytes[at] = random.next() as u8;
        }
        client.receive(&bytes, &mut sim);
        client.step(&mut sim, [0.0; 3], 0.0, 0.0, DT);
    }
    // A list that claims more than it holds.
    assert_eq!(ToGuest::decode(&[3, 0xFF, 0xFF, 1, 2, 3]), None);
}

fn desert_welcome() -> ToGuest {
    ToGuest::Welcome { id: 2, seed: 1, land: 0, lake: None, survival: true, spawn: [0.0, 70.0, 0.0], day_seconds: 600, hour: 9.0 }
}

#[test]
fn desert_species_and_their_warning_reach_a_guest_in_a_mixed_list() {
    assert_eq!([Species::Snake as u8, Species::Scorpion as u8], [11, 12]);
    let mut client = Client::new("Ada");
    let mut sim = Sim::new(World::new(1));
    assert!(matches!(client.receive(&desert_welcome().encode(), &mut sim).as_slice(), [News::Begin { .. }]));
    // Reuse the same IDs to check that the guest also clears the warning.
    for raised in [true, false] {
        let animals = [(1, Species::Snake, raised), (2, Species::Deer, false), (3, Species::Scorpion, !raised)];
        let packet = ToGuest::Beasts(animals.map(|(id, species, rears)| Beast {
            id, species, pos: [id as f32, 70.0, 3.0], ahead: [1.0, 0.0, 0.0], stride: 0.5,
            health: 255, hurt: false, master: 0, order: Order::Follow, farm: Farm::default(),
            nature: life::spider::Nature { rears, ..Default::default() }.to_u16(),
        }).to_vec());
        let bytes = packet.encode();
        assert_eq!(ToGuest::decode(&bytes[2..]), Some(packet));
        for part in bytes.chunks(13) {
            assert!(client.receive(part, &mut sim).is_empty());
        }
        let seen: Vec<_> = sim.life.creatures.iter().map(|c| (c.id, c.species, c.nature.rears)).collect();
        assert_eq!(seen, animals);
    }
}

#[test]
fn desert_protocol_rejects_both_greetings_from_version_46() {
    let hello = ToServer::Hello { name: "Ada".into() };
    let welcome = desert_welcome();
    let mut from_guest = hello.encode();
    let mut from_host = welcome.encode();
    assert_eq!(ToServer::decode(&from_guest[2..]), Some(hello));
    assert_eq!(ToGuest::decode(&from_host[2..]), Some(welcome));
    // Keep length, message type, magic and payload unchanged.
    for bytes in [&mut from_guest, &mut from_host] {
        assert_eq!(&bytes[7..9], &VERSION.to_le_bytes());
        bytes[7..9].copy_from_slice(&46u16.to_le_bytes());
    }
    assert_eq!(ToServer::decode(&from_guest[2..]), None);
    assert_eq!(ToGuest::decode(&from_host[2..]), None);
}

#[test]
fn desert_venom_delays_recovery_until_a_bandage_is_applied() {
    use survival::{food, Cause, Vitals};
    for cause in [Cause::Snake, Cause::Scorpion] {
        let mut patient = Vitals::new(true);
        // Leave enough missing health to observe regeneration after treatment.
        patient.health = 25.0;
        patient.strike(12.0, cause);
        assert_eq!(patient.recovering, 12.0);
        assert!(!patient.step(70.0, true, false, false));
        assert_eq!(patient.health, 13.0);
        let mut fed = patient;
        fed.treat(block::FISH, food(block::FISH).unwrap());
        assert_eq!(fed.recovering, patient.recovering);
        patient.strike(1.0, Cause::Fall);
        assert!(patient.recovering > 11.0);
        patient.treat(block::BANDAGE, food(block::BANDAGE).unwrap());
        assert_eq!(patient.recovering, 0.0);
        let healed = patient.health;
        assert!(healed > 13.0 && healed < 100.0);
        assert!(!patient.step(70.0, true, false, false));
        assert!(patient.health > healed);
    }
}

#[test]
fn every_message_survives_the_way() {
    let all = [
        ToGuest::Refused("full".into()),
        ToGuest::Joined { id: 3, name: "Zoë".into() },
        ToGuest::People(vec![Look { id: 1, pos: [1.0, 2.0, 3.0], yaw: 0.5, pitch: 0.1, gear: survival::Outfit::Suit, bed: Some([4, 70, -9]) }]),
        ToGuest::Night { lies: true, night: rest::Night { abed: 2, needed: 3, shut: true } },
        ToGuest::Beasts(vec![Beast { id: 1, species: Species::Husk, pos: [1.0; 3], ahead: [1.0, 0.0, 0.0], stride: 2.0, health: 9, hurt: true, master: 1, order: Order::Guard, nature: 0x3FF & !(3 << 2), farm: Farm::default() }]),
        ToGuest::Beasts(vec![Beast { id: 2, species: Species::Shaggy, pos: [1.0; 3], ahead: [1.0, 0.0, 0.0], stride: 2.0, health: 9, hurt: false, master: 0, order: Order::Follow, nature: 0x3FF & !(3 << 2), farm: Farm { kept: true, wares: 1.0, young: life::farm::YOUNG, lying: true, genes: life::family::Genes { female: false, coat: [2, 1] }, tie: Tie::Post([-4, 90, 7]), ..Farm::default() } }]),
        ToGuest::Things(vec![Thing { key: 8, item: true, id: 3, pos: [-5.0; 3], turn: [1, -2, 3, -4, 5, -6] }]),
        ToGuest::Poses(vec![Pose { id: 1, moved: [0.0, -4.0, 0.0], turn: [127, 0, 0, 0, 127, 0] }]),
        ToGuest::Burst { id: 3, pos: [1.0; 3], count: 3 },
        // Numbers beyond one byte.
        ToGuest::Edits(vec![([1, 80, -2], block::SAIL + 3), ([1, 81, -2], block::CHEST)]),
        ToGuest::Body { id: 2, pivot: [0.0; 3], tips: None, parts: vec![([0, 80, 0], block::SAIL + 1)] },
        ToGuest::Things(vec![Thing { key: 9, item: true, id: block::SAIL, pos: [5.0; 3], turn: [0; 6] }]),
        ToGuest::Strike { damage: 4.0, from: [1.0; 3], cause: survival::Cause::Wolf },
        ToGuest::Died { name: "Zoë".into(), cause: survival::Cause::Boar },
        ToGuest::Deaths(70_000),
        ToGuest::Left(4),
        ToGuest::Ice { holes: vec![world::ice::Hole { at: [1.5, -7.0], wide: 1.25, cm: 2.0 }], strains: vec![world::ice::Strain { person: 2, at: [3.0, 4.0], by: 0.5 }], breaks: 3 },
        ToGuest::Word(life::learn::Word::Watched),
        ToGuest::Word(life::learn::Word::Lacks(block::BRICK, 300)),
        ToGuest::Word(life::learn::Word::Better(life::learn::skill::Skill::Fighting, 4)),
        ToGuest::Hour(12.5),
        ToGuest::Ride { body: 7, seat: [1.0, 2.0, 3.0] },
        ToGuest::Cannot(physics::craft::Refusal::TooHeavy),
        ToGuest::Fishes(vec![Swimmer { id: 4, kind: angling::fish::Kind::Pike, weight: 3.5, pos: [1.0; 3], vel: [0.5, 0.0, -0.5] }]),
        ToGuest::Lines(vec![(2, [1.0, 60.0, 3.0], angling::State::Fight, 200)]),
        ToGuest::Angled(angling::News::Caught(angling::fish::Kind::Trout, 1.25)),
    ];
    for m in all {
        let bytes = m.encode();
        assert_eq!(u16::from_le_bytes([bytes[0], bytes[1]]) as usize, bytes.len() - 2);
        assert_eq!(ToGuest::decode(&bytes[2..]), Some(m));
        for cut in 2..bytes.len() {
            assert_eq!(ToGuest::decode(&bytes[2..cut]), None);
        }
    }
    let (s, c) = sin_cos(100.0);
    assert!((s - 100f32.sin()).abs() < 1e-4 && (c - 100f32.cos()).abs() < 1e-4);
}

#[test]
fn a_guest_flips_a_switch_and_sees_the_lamp() {
    let mut g = game(false);
    let a = g.join("Ada");
    let [x, y, z] = below(&g, a);
    let y = y + 1;
    for (i, id) in [block::BATTERY, block::SWITCH, block::LAMP].into_iter().enumerate() {
        g.sim.world.set_block(x + i as i32, y - 1, z, block::STONE);
        g.sim.world.set_block(x + i as i32, y, z, id);
    }
    g.run(20);
    assert_eq!(g.guests[a].sim.world.get_block(x + 2, y, z), block::LAMP);
    g.guests[a].client.send(ToServer::Touch([x + 1, y, z]));
    g.run(40);
    assert_eq!(g.guests[a].sim.world.get_block(x + 2, y, z), block::LAMP_ON);
    // A state is nothing to own.
    g.guests[a].client.send(ToServer::Place([x, y + 1, z], block::LAMP_ON));
    g.run(10);
    assert_eq!(g.sim.world.get_block(x, y + 1, z), block::AIR);
    // And an explosion is heard.
    g.sim.world.set_block(x, y + 1, z, block::CHARGE);
    g.guests[a].client.send(ToServer::Touch([x, y + 1, z]));
    g.run(240);
    assert!(g.guests[a].news.iter().any(|n| matches!(n, News::Blast(_))));
    same(&g.sim.world, &g.guests[a].sim.world);
}

#[test]
fn guests_see_the_weather_of_the_server_and_start_beside_each_other() {
    let mut g = game(false);
    g.sim.weather.set(3.5, weather::Kind::Rain, 0.0, 0.7);
    g.sim.weather.settle();
    let a = g.join("Ada");
    let b = g.join("Bo");
    for at in [a, b] {
        let (here, there) = (&g.guests[at].sim.weather, &g.sim.weather);
        assert_eq!(here.kind, weather::Kind::Rain);
        assert!((here.season - there.season).abs() < 0.01 && (here.snow - there.snow).abs() < 0.05);
        assert!(here.fall > 0.5 && here.flakes > 0.9);
    }
    let apart = length(sub(g.guests[a].pos, g.guests[b].pos));
    assert!((0.9..6.0).contains(&apart), "{apart}");
    g.sim.weather.set(1.5, weather::Kind::Clear, 0.0, 0.0);
    g.run(6 * 60);
    assert_eq!(g.guests[a].sim.weather.kind, weather::Kind::Clear);
}

#[test]
fn a_guest_swaps_with_a_villager_and_uses_a_workbench() {
    use life::village::{Home, NAMES};
    let mut g = game(false);
    let a = g.join("Ada");
    g.run(5);
    let me = g.guests[a].pos;
    let id = g.sim.life.add(Species::Villager, [me[0] + 1.5, me[1], me[2]]).id;
    let c = g.sim.life.creatures.iter_mut().find(|c| c.id == id).unwrap();
    let bed = math::cell(me);
    c.mind.home = Some(Home { address: ([0, 0, 0], 2), step: bed, bed });
    // Nobody hits people of a village, and nobody talks from afar.
    let health = c.health;
    g.guests[a].client.send(ToServer::Hit(id));
    g.guests[a].client.send(ToServer::Talk(id));
    g.run(10);
    assert_eq!(g.sim.life.creatures.iter().find(|c| c.id == id).unwrap().health, health);
    let speech = |g: &Game| g.guests[a].news.iter().rev().find_map(|n| if let News::Speech(s) = n { Some(*s) } else { None });
    let first = speech(&g).expect("an answer");
    assert!(!first.thanks && (first.name as usize) < NAMES.len());
    let (want, give) = (first.favour.want, first.favour.give);
    let count = |g: &Game, id| g.server.guests[0].inventory.count(id);
    let before = (count(&g, want.0), count(&g, give.0));
    assert!(before.0 >= want.1);
    g.guests[a].client.send(ToServer::Talk(id));
    g.run(10);
    assert!(speech(&g).unwrap().thanks);
    assert_eq!((count(&g, want.0), count(&g, give.0)), (before.0 - want.1, before.1 + give.1));

    // Glass, only beside a workbench.
    let glass = count(&g, block::GLASS);
    g.guests[a].client.send(ToServer::Craft(5));
    g.run(10);
    assert_eq!(count(&g, block::GLASS), glass);
    let [x, y, z] = math::cell(g.guests[a].pos);
    g.sim.world.set_block(x + 2, y, z, block::WORKBENCH);
    g.guests[a].client.send(ToServer::Craft(5));
    g.run(10);
    assert_eq!(count(&g, block::GLASS), glass + 1);
}

#[test]
fn guests_sail_together() {
    let mut g = game(false);
    let (a, b) = (g.join("Ada"), g.join("Bo"));
    g.run(20);
    // A cart on a high even place above the start.
    let [x, _, z] = math::cell(g.guests[a].pos);
    let y = 140;
    for i in -14..=14 {
        for j in -14..=14 {
            g.sim.world.set_block(x + i, y - 1, z + j, block::BEDROCK);
        }
    }
    for (i, j) in (-1..=1).flat_map(|i| (-2..=1).map(move |j| (i, j))) {
        g.sim.world.set_block(x + i, y + 1, z + j, block::WOOD_PLANKS);
        if i != 0 && (j == -2 || j == 1) {
            g.sim.world.set_block(x + i, y, z + j, block::WHEEL);
        }
    }
    let helm = [x, y + 2, z - 1];
    g.sim.world.set_block(helm[0], helm[1], helm[2], block::HELM);
    for (n, at) in [(a, [x as f32 + 0.5, y as f32 + 2.0, z as f32 + 0.5]), (b, [x as f32 + 2.5, y as f32, z as f32 + 1.5])] {
        g.server.guests[n].pos = at;
        g.guests[n].pos = at;
    }
    g.run(20);
    // Nobody joins or steers what does not move yet.
    g.guests[b].client.send(ToServer::Join { body: 1, on: helm });
    g.guests[b].client.send(ToServer::Steer([1, 0]));
    g.guests[a].client.send(ToServer::Board(helm));
    g.run(20);
    let (body, _) = g.guests[a].client.ride.expect("on board");
    assert!(g.guests[b].client.ride.is_none());
    assert_eq!(g.guests[b].sim.world.get_block(helm[0], helm[1], helm[2]), block::AIR);
    g.guests[b].client.send(ToServer::Join { body, on: [x + 1, y + 1, z + 1] });
    g.run(10);
    assert_eq!(g.guests[b].client.ride.map(|r| r.0), Some(body));
    // Only the first one steers.
    g.guests[b].client.send(ToServer::Steer([-1, 1]));
    g.guests[a].client.steer([1, 0]);
    let before = g.server.guests[b].pos;
    g.run(60);
    let way = math::sub(g.server.guests[b].pos, before);
    assert!(math::length(way) > 2.0, "{way:?}");
    let seen = g.guests[b].sim.bodies.bodies.iter().find(|c| c.id == body).unwrap();
    let real = g.sim.bodies.bodies.iter().find(|c| c.id == body).unwrap();
    assert!(math::length(math::sub(seen.moved, real.moved)) < 1.5);
    let saved = g.sim.moored().values().filter(|id| **id == block::WHEEL).count();
    assert_eq!(saved, 4, "a save holds the cart");
    g.guests[a].client.send(ToServer::Leave);
    g.guests[b].client.send(ToServer::Leave);
    g.run(20);
    assert!(g.guests[a].client.ride.is_none() && g.guests[b].client.ride.is_none());
    assert_eq!(g.sim.world.modifications.values().filter(|id| **id == block::WHEEL).count(), 4);
    same(&g.sim.world, &g.guests[b].sim.world);
}

#[test]
fn guests_ride_a_train() {
    let mut g = game(false);
    let (a, b) = (g.join("Ada"), g.join("Bo"));
    let [x, _, z] = math::cell(g.guests[a].pos);
    let y = 140;
    for i in -3..=40 {
        for j in -2..=2 {
            g.sim.world.set_block(x + i, y - 1, z + j, block::BEDROCK);
        }
        let at = [x + i, y, z];
        assert!(g.sim.put(at, block::RAIL, math::sub(sim::middle(at), [1.0, 0.0, 0.0])));
    }
    for (i, kind) in [(6, block::LOCO), (3, block::COACH)] {
        let at = [x + i, y, z];
        assert!(g.sim.put(at, kind, math::sub(sim::middle(at), [1.0, 0.0, 0.0])));
    }
    g.sim.rails.trains.iter_mut().flat_map(|t| &mut t.cars).for_each(|c| (c.coal, c.steam) = (20, 1.0));
    let far = [x as f32 + 30.0, y as f32, z as f32 + 1.8];
    for (n, at) in [(a, [x as f32 + 6.5, y as f32, z as f32 + 1.8]), (b, far)] {
        g.server.guests[n].pos = at;
        g.guests[n].pos = at;
    }
    g.run(20);
    let id = |kind| g.sim.rails.seen.iter().find(|c| c.kind == kind).unwrap().id;
    let (loco, coach) = (id(block::LOCO), id(block::COACH));
    g.guests[a].client.send(ToServer::Handle { car: loco, with: block::AIR });
    // Too far away to step in.
    g.guests[b].client.send(ToServer::Handle { car: coach, with: block::AIR });
    g.run(20);
    assert_eq!(g.guests[a].client.ride.map(|r| r.0), Some(loco));
    assert!(g.guests[b].client.ride.is_none());
    let near = [x as f32 + 3.5, y as f32, z as f32 + 1.8];
    (g.server.guests[b].pos, g.guests[b].pos) = (near, near);
    g.run(5);
    g.guests[b].client.send(ToServer::Handle { car: coach, with: block::AIR });
    g.run(20);
    assert_eq!(g.guests[b].client.ride.map(|r| r.0), Some(coach));
    let before = g.server.guests[b].pos;
    g.guests[a].client.steer([1, 0]);
    g.run(180);
    let way = math::sub(g.server.guests[b].pos, before);
    // The carriage was coupled when they touched, or is pulled from the start.
    assert_eq!(g.sim.rails.trains.len(), 1);
    assert!(math::length(way) > 3.0, "{way:?}");
    let real = g.sim.rails.seen.iter().find(|c| c.id == loco).unwrap();
    let seen = g.guests[b].sim.rails.seen.iter().find(|c| c.id == loco).unwrap();
    assert!(math::length(math::sub(seen.pos, real.pos)) < 1.5);
}

#[test]
fn a_guest_feeds_ropes_and_shears() {
    let mut g = game(true);
    let at = g.join("Ada");
    let who = g.server.guests[at].id;
    let c = g.sim.life.add(Species::Woolly, math::add(g.guests[at].pos, [1.5, 0.5, 0.0]));
    let animal = c.id;
    for thing in [block::HAY, block::ROPE] {
        assert!(g.server.guests[at].inventory.add_block(thing));
    }
    let count = |g: &Game, id| g.server.guests[at].inventory.count(id);
    let farm = |g: &Game| g.sim.life.creatures.iter().find(|c| c.id == animal).unwrap().farm;
    // Nothing without the thing in the supplies.
    g.guests[at].client.hold(block::HAY);
    g.guests[at].client.send(ToServer::Care { animal, with: block::HAY });
    g.run(4);
    assert_eq!(g.server.people().next().unwrap().hand, block::AIR);
    assert!(farm(&g).kept && count(&g, block::HAY) == 0);
    g.guests[at].client.send(ToServer::Care { animal, with: block::ROPE });
    g.run(8);
    assert_eq!((farm(&g).tie, count(&g, block::ROPE)), (Tie::Hand(who), 0));
    let seen = g.guests[at].sim.life.creatures.iter().find(|c| c.id == animal).unwrap();
    assert!(seen.farm.tie == Tie::Hand(who) && seen.farm.kept && seen.ready());
    g.guests[at].client.send(ToServer::Care { animal, with: block::AIR });
    g.guests[at].client.send(ToServer::Care { animal, with: block::AIR });
    g.guests[at].client.send(ToServer::Care { animal, with: block::AIR });
    g.run(8);
    assert_eq!((count(&g, block::WOOL), count(&g, block::ROPE), farm(&g).tie), (3, 1, Tie::Free));
    assert!(!g.guests[at].sim.life.creatures.iter().find(|c| c.id == animal).unwrap().ready());
    // Food is only spent if it is there, and what is no food stays.
    g.guests[at].client.send(ToServer::Eat(block::MILK));
    g.guests[at].client.send(ToServer::Eat(block::WOOL));
    g.run(4);
    assert_eq!(count(&g, block::WOOL), 3);
    // A tool in the hand is no reason to throw somebody out.
    g.guests[at].client.send(ToServer::Handle { car: 1, with: block::PICKAXE });
    g.run(4);
    assert_eq!(g.gone(g.guests[at].link), None);
}

#[test]
fn a_guest_fishes_in_the_lake_of_the_host() {
    use angling::{fish::Kind, State};
    let mut g = game(true);
    let at = g.join("Ada");
    let who = g.server.guests[at].id;
    let [x, y, z] = math::cell(g.guests[at].pos);
    for (dx, dz) in (-8..=8).flat_map(|dx| (-26..=-2).map(move |dz| (dx, dz))) {
        for up in -6..=14 {
            let edge = dx == -8 || dx == 8 || dz == -26 || dz == -2 || up == -6;
            let id = if up >= 0 { block::AIR } else if edge { block::STONE } else { block::WATER };
            g.sim.world.set_block(x + dx, y + up, z + dz, id);
        }
    }
    g.run(20);
    let look = [0.0, 0.0, -1.0];
    // Without a rod nothing flies.
    g.guests[at].client.hold(block::ROD);
    g.guests[at].client.send(ToServer::Cast(look));
    g.run(6);
    assert!(g.sim.angling.lines.is_empty());
    assert!(g.server.guests[at].inventory.add_block(block::ROD));
    g.guests[at].client.send(ToServer::Cast(look));
    g.run(150);
    assert_eq!(g.sim.angling.line(who).map(|l| l.state), Some(State::Waiting));
    assert_eq!(g.guests[at].sim.angling.line(who).map(|l| l.state), Some(State::Waiting));
    let float = g.sim.angling.line(who).unwrap().float;
    g.sim.angling.shoal.fish.clear();
    g.sim.angling.shoal.add(Kind::Perch, 0.4, math::add(float, [1.0, -1.4, 0.0]));
    let mut caught = false;
    for _ in 0..60 * 150 {
        let Some(l) = g.sim.angling.line(who).cloned() else { break };
        let on = match l.state {
            State::Bite(_) => true,
            State::Fight if l.reels => l.strain < 0.65 && !(l.runs && l.strain > 0.45),
            State::Fight => l.strain < 0.35 && !l.runs,
            _ => false,
        };
        if on != l.reels {
            g.guests[at].client.send(ToServer::Reel(on));
        }
        g.run(1);
        caught |= g.guests[at].news.iter().any(|n| matches!(n, News::Angled(angling::News::Caught(Kind::Perch, _))));
    }
    g.run(6);
    caught |= g.guests[at].news.iter().any(|n| matches!(n, News::Angled(angling::News::Caught(Kind::Perch, _))));
    assert!(caught, "not caught");
    assert_eq!(g.server.guests[at].inventory.count(block::FISH), 1);
    assert!(g.guests[at].sim.angling.lines.is_empty());
}

#[test]
fn a_guest_shoots_only_with_bow_and_arrow() {
    let mut g = game(true);
    let at = g.join("Ada");
    let who = g.server.guests[at].id;
    let [x, y, z] = math::cell(g.guests[at].pos);
    for (dx, dz) in (-3..=3).flat_map(|dx| (-30..=2).map(move |dz| (dx, dz))) {
        for up in -1..=8 {
            g.sim.world.set_block(x + dx, y + up, z + dz, if up < 0 || dz == -30 { block::DIRT } else { block::AIR });
        }
    }
    g.run(20);
    let look = [0.0, 0.05, -1.0];
    let mut shoot = |g: &mut Game| {
        g.guests[at].client.hold(block::BOW);
        g.guests[at].client.send(ToServer::Draw);
        g.run(70);
        let seen = g.sim.archery.pull(who);
        g.guests[at].client.send(ToServer::Loose(Some(look)));
        g.run(12);
        seen
    };
    assert_eq!(shoot(&mut g), 0.0);
    g.server.guests[at].inventory.add_block(block::BOW);
    assert_eq!(shoot(&mut g), 0.0, "no arrow");
    g.server.guests[at].inventory.add_block(block::ARROW);
    assert!(shoot(&mut g) > 0.9);
    assert_eq!(g.server.guests[at].inventory.count(block::ARROW), 0);
    assert_eq!(g.sim.archery.arrows.len(), 1);
    g.run(120);
    // The guest sees it where it is.
    let (host, guest) = (g.sim.archery.arrows[0], g.guests[at].sim.archery.arrows[0]);
    assert!(matches!(host.held, archery::Held::Block(_)) && host.held == guest.held, "{:?} {:?}", host, guest);
}

#[test]
fn a_guest_works_at_the_laboratory_of_the_host() {
    use lab::{Deed, Stuff};
    let mut g = game(true);
    let at = g.join("Ada");
    let [x, y, z] = math::cell(g.guests[at].pos);
    let bench = [x + 1, y, z - 1];
    g.sim.world.set_block(bench[0], bench[1], bench[2], block::LAB);
    g.run(20);
    let send = |g: &mut Game, deed| {
        g.guests[at].client.send(ToServer::Work(bench, deed));
        g.run(6);
    };
    // Nothing comes from empty hands.
    send(&mut g, Deed::Add(block::ACID));
    assert!(g.sim.labs.vessels.is_empty());
    for id in [block::ACID, block::LYE] {
        g.server.guests[at].inventory.add_block(id);
        send(&mut g, Deed::Add(id));
        assert_eq!(g.server.guests[at].inventory.count(id), 0);
    }
    g.run(60 * 10);
    let seen = &g.guests[at].sim.labs.vessels[&bench];
    assert!(seen.amount(Stuff::Salt) > 0.9 && seen.heat > 25.0, "{:?}", seen);
    send(&mut g, Deed::Take);
    assert_eq!(g.server.guests[at].inventory.count(block::SALT), 1);
}

#[test]
fn a_guest_opens_a_chest_and_gets_what_is_in_it() {
    let mut g = game(false);
    let a = g.join("Ada");
    g.run(20);
    let [x, y, z] = math::cell(g.guests[a].pos);
    let at = [x + 2, y, z];
    let closed = block::set_cell(block::Set { item: block::CHEST, direction: 1, second: false, open: false });
    g.sim.world.set_block(at[0], at[1], at[2], closed);
    g.run(10);
    let before: u32 = g.server.guests[0].inventory.counts_snapshot().iter().map(|n| *n as u32).sum();
    // Twice at once gives the goods one time.
    g.guests[a].client.send(ToServer::Touch(at));
    g.guests[a].client.send(ToServer::Touch(at));
    g.run(20);
    let found: Vec<_> = g.guests[a].news.iter().filter_map(|n| if let News::Found(f) = n { Some(f.clone()) } else { None }).collect();
    assert_eq!(found.len(), 1);
    let more: u32 = found[0].goods.iter().map(|x| x.1 as u32).sum();
    let after: u32 = g.server.guests[0].inventory.counts_snapshot().iter().map(|n| *n as u32).sum();
    assert_eq!(after, before + more);
    assert!(block::set(g.sim.world.get_block(at[0], at[1], at[2])).unwrap().open);
}

#[test]
fn guests_study_and_steer_a_reactor() {
    let mut g = game(false);
    let a = g.join("Ada");
    g.run(20);
    let [x, y, z] = math::cell(g.guests[a].pos);
    let (desk, panel, core) = ([x + 2, y, z], [x + 2, y, z + 1], [x + 3, y, z - 2]);
    g.sim.world.set_block(desk[0], desk[1], desk[2], block::DESK);
    g.sim.world.set_block(panel[0], panel[1], panel[2], block::PANEL);
    g.sim.world.set_block(core[0], core[1], core[2], block::CORE);
    g.run(90);
    g.sim.reactors.load(&g.sim.world, core);
    // Without samples nothing is found out.
    for &(id, _) in research::STUDIES[0].samples {
        g.server.guests[0].inventory.hand_out(id, u16::MAX);
    }
    g.guests[a].client.send(ToServer::Study(desk, 0));
    g.run(20);
    assert_eq!(g.sim.science.research.known, 0);
    for &(id, n) in research::STUDIES[0].samples {
        (0..n).for_each(|_| {
            g.server.guests[0].inventory.add_block(id);
        });
    }
    g.guests[a].client.send(ToServer::Study(desk, 0));
    g.guests[a].client.send(ToServer::Rods(panel, 40));
    // From here there is no panel.
    g.guests[a].client.send(ToServer::Rods(desk, 90));
    g.run(200);
    assert_eq!((g.sim.science.research.known, g.guests[a].sim.science.research.known), (1, 1));
    assert_eq!(g.server.guests[0].inventory.count(research::STUDIES[0].samples[0].0), 0);
    assert_eq!(g.sim.reactors.units[&core].wish, 0.4);
    let seen = &g.guests[a].sim.reactors.units[&core];
    assert!(seen.wish == 0.4 && seen.core.fuel > 0.2, "{seen:?}");
}

#[test]
fn guests_steer_a_ring_and_see_it() {
    let mut g = game(false);
    let a = g.join("Ada");
    g.run(20);
    let [x, y, z] = math::cell(g.guests[a].pos);
    let (panel, heart) = ([x + 2, y, z], [x + 3, y, z - 2]);
    g.sim.world.set_block(panel[0], panel[1], panel[2], block::CONSOLE);
    g.sim.world.set_block(heart[0], heart[1], heart[2], block::HEART);
    g.run(90);
    g.guests[a].client.send(ToServer::Ring(panel, [100, 50, 20]));
    // From here there is no panel, and more than everything is refused.
    g.guests[a].client.send(ToServer::Ring(heart, [0, 0, 0]));
    assert_eq!(ToServer::decode(&ToServer::Ring(panel, [101, 0, 0]).encode()[2..]), None);
    g.sim.rings.load(&g.sim.world, heart, block::DROPS);
    g.run(120);
    let own = g.sim.rings.units[&heart].clone();
    assert_eq!((own.wish.field, own.wish.gas, own.wish.heating), (1.0, 0.5, 0.2));
    let seen = &g.guests[a].sim.rings.units[&heart];
    assert_eq!((seen.wish, seen.parts, seen.ring.fuel, seen.news), (own.wish, own.parts, own.ring.fuel, own.news));
}

#[test]
fn a_guest_rides_a_lift_that_everybody_sees() {
    let mut g = game(false);
    let a = g.join("Ada");
    g.run(20);
    let [x, y, z] = math::cell(g.guests[a].pos);
    // A free shaft around the guest with a floor beside it, and power.
    for h in 0..12 {
        (-1..=2).for_each(|dx| g.sim.world.set_block(x + dx, y + h, z, block::AIR));
    }
    g.sim.world.set_block(x, y - 1, z, block::LIFT);
    g.sim.world.set_block(x, y - 1, z + 1, block::BATTERY);
    g.sim.world.set_block(x + 1, y + 4, z, block::BRICK);
    g.run(60);
    let block = [x, y - 1, z];
    assert_eq!(g.guests[a].sim.machines.lifts.cabs.len(), 1);
    g.guests[a].pitch = -0.8;
    g.run(10);
    g.guests[a].client.send(ToServer::Touch(block));
    for _ in 0..240 {
        g.run(1);
        // The feet of a guest follow the platform as it sees it.
        let pos = g.guests[a].pos;
        if let Some(floor) = g.guests[a].sim.machines.lifts.floor(pos) {
            g.guests[a].pos[1] = floor;
        }
    }
    assert_eq!(g.sim.machines.lifts.heights(), [(block, 5.0)]);
    let seen = g.guests[a].sim.machines.lifts.heights()[0].1;
    assert!((seen - 5.0).abs() < 0.05, "{seen}");
    assert!((g.server.guests[0].pos[1] - (y as f32 + 5.0)).abs() < 0.1, "{:?}", g.server.guests[0].pos);
}

#[test]
fn a_cell_beyond_all_blocks_is_refused() {
    for id in [block::COUNTER, block::FUEL_ROD, block::DROPS, block::DROPS + 1, 999, 1000, u16::MAX] {
        assert_eq!(ToGuest::decode(&ToGuest::Edits(vec![([1, 80, 2], id)]).encode()[2..]), None, "{id}");
    }
    let place = ToServer::Place([1, 80, 2], block::SAIL);
    assert_eq!(ToServer::decode(&place.encode()[2..]), Some(place));
}

#[test]
fn a_guest_throws_away_only_what_there_is() {
    let mut g = game(true);
    let at = g.join("Ada");
    let who = g.server.guests[at].id;
    g.server.guests[at].inventory.gain(block::MEAT, 2);
    let count = |g: &Game, id| g.server.guests.iter().find(|q| q.id == who).unwrap().inventory.count(id);
    let lying = |g: &Game, id| g.sim.bodies.cubes.iter().filter(|c| c.id == id).count();
    let had = count(&g, block::MEAT);
    let look = [0.0, 0.1, -1.0];
    g.guests[at].client.send(ToServer::Toss(block::MEAT, look));
    g.guests[at].client.send(ToServer::Toss(block::DIAMOND_ORE, look));
    g.run(3);
    assert_eq!((count(&g, block::MEAT), lying(&g, block::MEAT), lying(&g, block::DIAMOND_ORE)), (had - 1, 1, 0));
    // It flies away from the hand and not to the feet.
    let from = g.guests[at].pos;
    g.run(20);
    let far = g.sim.bodies.cubes.iter().find(|c| c.id == block::MEAT).map(|c| math::length(math::sub(c.pos, from)));
    assert!(far.is_none_or(|far| far > 2.0), "{far:?}");
}

#[test]
fn a_name_proven_at_the_gate_counts_more_than_words() {
    let mut s = Server::new(true, 600, Some("Host".into()));
    s.greeting = "Welcome!".into();
    let mut sim = Sim::new(World::new(7));
    assert_eq!(s.enter(1, "Runa"), None);
    s.receive(1, &ToServer::Hello { name: "Host".into() }.encode(), &mut sim, 1.0);
    assert_eq!(s.guests[0].name.as_deref(), Some("Runa"));
    let greeting = ToGuest::Chat { from: "".into(), text: "Welcome!".into() }.encode();
    assert!(s.guests[0].out.windows(greeting.len()).any(|w| w == greeting));
    // The same player from a new connection takes the place of the old one,
    // with everything it had.
    s.guests[0].pos = [5.0, 70.0, 5.0];
    assert_eq!(s.enter(2, "Runa"), Some(1));
    s.receive(2, &ToServer::Hello { name: "Runa".into() }.encode(), &mut sim, 1.0);
    assert_eq!(s.guests.len(), 1);
    assert_eq!((s.guests[0].link, s.guests[0].pos), (2, [5.0, 70.0, 5.0]));
}

#[test]
fn a_server_may_be_small_and_silent() {
    let mut s = Server::new(true, 600, None);
    s.room = 2;
    s.chat = false;
    let mut sim = Sim::new(World::new(7));
    assert!(s.open(1) && s.open(2) && !s.open(3));
    for link in [1, 2] {
        s.receive(link, &ToServer::Hello { name: "x".into() }.encode(), &mut sim, 1.0);
        s.guests[link - 1].out.clear();
    }
    s.receive(1, &ToServer::Chat("hello".into()).encode(), &mut sim, 1.0);
    assert!(s.guests[1].out.is_empty());
}

#[test]
fn many_guests_come_and_break_off_for_a_long_time() {
    let mut s = Server::new(true, 600, None);
    s.room = 6;
    let mut sim = Sim::new(World::new(7));
    let mut dice = 12345u32;
    let mut roll = |n: u32| {
        dice = dice.wrapping_mul(1664525).wrapping_add(1013904223);
        (dice >> 8) % n
    };
    let (mut link, mut came) = (0, 0);
    for step in 0..60 * 60 {
        if roll(20) == 0 {
            link += 1;
            let name = ["Ana", "Ben", "Cem", "Dora", "Eli", "Finn", "Gita", "Hugo"][roll(8) as usize];
            s.enter(link, name);
            let hello = ToServer::Hello { name: name.into() }.encode();
            // Some break off in the middle of their first words.
            let part = if roll(4) == 0 { hello.len() / 2 } else { hello.len() };
            s.receive(link, &hello[..part], &mut sim, 8.0);
            came += 1;
        }
        if roll(25) == 0 && !s.guests.is_empty() {
            let at = roll(s.guests.len() as u32) as usize;
            s.close(s.guests[at].link);
        }
        s.step(&mut sim, &[], None, 8.0, 1.0 / 60.0);
        s.guests.iter_mut().for_each(|g| g.out.clear());
        assert!(s.guests.len() <= 6, "step {step}");
        let mut names: Vec<_> = s.guests.iter().filter_map(|g| g.name.clone()).collect();
        let all = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all, "nobody is there twice");
    }
    assert!(came > 100);
    // Everybody is remembered once.
    assert!(s.absent.len() <= 8);
}

#[test]
fn the_owner_can_end_a_visit() {
    let mut s = Server::new(true, 600, None);
    let mut sim = Sim::new(World::new(7));
    s.enter(1, "Runa");
    s.receive(1, &ToServer::Hello { name: "Runa".into() }.encode(), &mut sim, 1.0);
    assert!(!s.dismiss("Levin", "x"));
    assert!(s.dismiss("runa", "You were sent away."));
    assert_eq!(s.guests[0].gone, Some("You were sent away."));
}

#[test]
fn guests_sleep_through_the_night_together() {
    use sim::beds;
    let mut g = game(true);
    let (a, b) = (g.join("Ada"), g.join("Bo"));
    let [x, y, z] = below(&g, a);
    let mut beds = Vec::new();
    for dz in [0, 2] {
        // A bed is two cells long.
        for dx in -1..=2 {
            for up in 1..=2 {
                g.sim.world.set_block(x + dx, y + up, z + dz, block::AIR);
            }
            g.sim.world.set_block(x + dx, y, z + dz, block::STONE);
        }
        let foot = [x, y + 1, z + dz];
        for second in [false, true] {
            let id = block::set_cell(block::Set { item: block::BED, direction: 1, second, open: false });
            g.sim.world.set_block(x + second as i32, y + 1, z + dz, id);
        }
        let berth = beds::berth(&g.sim.world, foot).expect("a whole bed");
        assert_eq!(berth.up, [1.0, 0.0, 0.0]);
        let (eye, yaw) = berth.eye();
        assert!(eye[0] > x as f32 + 1.0 && net::server::turned(yaw)[0] < -0.9, "on the pillow, with a view of the feet");
        assert_eq!(beds::of(&g.sim.world, [x + 1, y + 1, z + dz]), beds::of(&g.sim.world, foot));
        beds.push(beds::of(&g.sim.world, foot).unwrap());
    }
    let night = |g: &Game, who: usize| g.guests[who].news.iter().rev().find_map(|n| if let News::Night { lies, night } = n { Some((*lies, *night)) } else { None });
    g.run(20);
    // By day a bed is only where somebody comes back to.
    g.guests[a].client.send(ToServer::Bed(beds[0]));
    g.run(20);
    assert_eq!(night(&g, a), None);
    g.guests[a].client.send(ToServer::Rescue);
    g.run(5);
    let back = g.guests[a].news.iter().rev().find_map(|n| if let News::Teleport(p) = n { Some(*p) } else { None }).unwrap();
    assert_eq!([floor(back[0]), floor(back[1]), floor(back[2])], beds[0]);
    g.hour = 23.0;
    // No bed, no sleep.
    g.guests[b].client.send(ToServer::Bed([x, y, z]));
    g.guests[a].client.send(ToServer::Bed(beds[0]));
    g.run(20);
    let one = rest::Night { abed: 1, needed: 2, shut: false };
    assert_eq!((night(&g, a), night(&g, b)), (Some((true, one)), Some((false, one))));
    // Everybody sees who lies where, and one bed is for one.
    assert_eq!(g.guests[b].client.seen().next().unwrap().bed, Some(beds[0]));
    g.guests[b].client.send(ToServer::Bed(beds[0]));
    g.run(20);
    assert_eq!(night(&g, b), Some((false, one)));
    g.guests[a].client.send(ToServer::Rise);
    g.run(20);
    assert_eq!(night(&g, a), Some((false, rest::Night::default())));
    for (who, bed) in [(a, beds[0]), (b, beds[1])] {
        g.guests[who].client.send(ToServer::Bed(bed));
    }
    g.run(20);
    assert!(night(&g, a).unwrap().1.shut && night(&g, b).unwrap().0);
    assert!(!g.server.morning);
    g.run(120);
    assert!(g.server.morning);
    assert_eq!(night(&g, b), Some((false, rest::Night::default())));
    for who in [a, b] {
        let hours = g.guests[who].news.iter().filter(|n| matches!(n, News::Hour(h) if *h == rest::MORNING)).count();
        assert_eq!(hours, 1);
    }
}

#[test]
fn strangers_do_not_learn_the_sign_in_name() {
    use net::naming::first;
    assert_eq!(first(false, "vorname.nachname", "Player", 3821), "Player 4821");
    // Whoever is known on servers by it keeps it, with what they own there.
    assert_eq!(first(true, "vorname.nachname", "Player", 3821), "vorname.nachname");
    assert_eq!(first(true, " ", "Player", 9000), "Player 1000");
    assert!(first(false, "", "Giocatore", u32::MAX).len() <= net::protocol::NAME);
}

#[test]
fn a_guest_who_was_struck_down_is_left_alone_for_a_while() {
    let mut g = game(true);
    let a = g.join("Ada");
    let [x, y, z] = g.guests[a].pos.map(floor);
    for (i, k) in (-9..=9).flat_map(|i| (-9..=9).map(move |k| (i, k))) {
        g.sim.world.set_block(x + i, y - 1, z + k, block::STONE);
        (0..12).for_each(|h| g.sim.world.set_block(x + i, y + h, z + k, block::AIR));
    }
    let hits = |g: &mut Game, seconds: f32| {
        g.sim.life.creatures.retain(|c| c.species != Species::Husk);
        g.sim.life.add(Species::Husk, [x as f32 + 4.5, y as f32, z as f32 + 0.5]);
        g.guests[a].news.clear();
        for _ in 0..(seconds / DT) as usize {
            let people: Vec<_> = g.server.people().collect();
            let effects = g.sim.step(&people, true, DT);
            g.server.step(&mut g.sim, &effects, None, 23.0, DT);
            let guest = &mut g.guests[a];
            guest.client.step(&mut guest.sim, guest.pos, 0.3, guest.pitch, DT);
            let bytes = std::mem::take(&mut guest.client.out);
            g.server.receive(guest.link, &bytes, &mut g.sim, 23.0);
            let out = std::mem::take(&mut g.server.guests[0].out);
            guest.news.extend(guest.client.receive(&out, &mut guest.sim));
            if let Some(News::Teleport(to)) = guest.news.iter().rev().find(|n| matches!(n, News::Teleport(_))) {
                guest.pos = *to;
            }
        }
        g.guests[a].news.iter().filter(|n| matches!(n, News::Strike { .. })).count()
    };
    assert!(hits(&mut g, 6.0) > 0, "nothing to be spared from");
    g.guests[a].client.send(ToServer::Rescue);
    assert_eq!(hits(&mut g, 12.0), 0);
    assert_eq!(hits(&mut g, 12.0), 0);
    hits(&mut g, 8.0);
    assert!(hits(&mut g, 8.0) > 0, "not for ever");
}

#[test]
fn everybody_reads_who_has_died_and_the_dead_are_left_alone() {
    let mut g = game(true);
    let (a, b) = (g.join("Ada"), g.join("Bo"));
    let died = |g: &Game, who: usize| g.guests[who].news.iter().filter(|n| matches!(n, News::Died { .. })).cloned().collect::<Vec<_>>();
    let mortal = |g: &Game| g.server.people().map(|p| p.mortal).collect::<Vec<_>>();
    for _ in 0..2 {
        // The second one does not count, nobody dies twice.
        g.guests[a].client.send(ToServer::Died(survival::Cause::Wolf));
    }
    g.run(5);
    assert_eq!(died(&g, b), [News::Died { name: "Ada".into(), cause: survival::Cause::Wolf }]);
    assert!(died(&g, a).is_empty(), "the own death is known already");
    let told = g.server.news.iter().filter(|n| matches!(n, (name, net::server::Notice::Died(survival::Cause::Wolf)) if name == "Ada")).count();
    assert_eq!((told, g.server.guests[0].deaths, mortal(&g)), (1, 1, vec![false, true]));
    g.server.died(net::server::HOST, "Host", survival::Cause::Fall);
    g.run(5);
    assert_eq!((died(&g, a).len(), died(&g, b).len()), (1, 2));
    // Whoever leaves while dead comes back at the first place.
    g.server.guests[0].pos = [300.0, -20.0, 300.0];
    g.guests[a].pos = [300.0, -20.0, 300.0];
    let link = g.guests[a].link;
    g.server.close(link);
    let again = g.join("Ada");
    let ada = g.server.find("Ada").unwrap();
    assert_eq!((ada.deaths, ada.dead), (1, false));
    let start: V3 = g.sim.world.spawn().into();
    assert!(length(sub(ada.pos, start)) < 1.0, "{:?} is not {:?}", ada.pos, start);
    assert!(g.guests[again].news.contains(&News::Deaths(1)));
    assert_eq!(mortal(&g), [true, true]);
}

fn thing(name: &str) -> Option<block::Id> {
    ["Stein", "Alte Kiste"].iter().zip([block::STONE, block::BRICK]).find(|(n, _)| **n == name).map(|(_, id)| id)
}

#[test]
fn give_completes_inventory_names_before_the_count() {
    use net::commands::fitting_items;
    let german = |name| match name {
        "Stone" => "Stein",
        "Sandstone" => "Sandstein",
        "Bucket" => "Eimer",
        "Bucket of water" => "Eimer mit Wasser",
        other => other,
    };
    assert_eq!(fitting_items("", german, 3), ["Grass", "Dirt", "Stein"]);
    assert_eq!(fitting_items("  STEI", german, 1), ["Stein"]);
    assert_eq!(fitting_items("stone", german, 1), ["Stone"]);
    assert_eq!(fitting_items("eimer M", german, 10), ["Eimer mit Wasser"]);
    assert_eq!(fitting_items("bucket of ", german, 10), ["Bucket of water"]);
    assert_eq!(fitting_items("bucket  of   w", german, 10), ["Bucket of water"]);
    assert_eq!(fitting_items("sand", german, 2), ["Sand", "Sandstein"]);
    assert!(fitting_items("Stein 12", german, 10).is_empty());
    assert!(fitting_items("Stein 12 Ada", german, 10).is_empty());
}

#[test]
fn commands_are_understood() {
    use net::commands::*;
    use net::orders::Order as O;
    use weather::Kind;
    let ok = |text: &str| read(text, &thing).unwrap_or_else(|e| panic!("{text}: {e:?}"));
    assert_eq!(ok("time 7:30"), Command::Time(7.5));
    assert_eq!(ok("time night"), Command::Time(22.0));
    assert_eq!(ok(" weather  storm "), Command::Weather(Kind::Storm));
    assert_eq!(ok("tp 10 -20"), Command::Go(Goal::Spot { x: 10.0, y: None, z: -20.0 }));
    assert_eq!(ok("tp Runa vom Berg"), Command::Go(Goal::Player("Runa vom Berg".into())));
    assert_eq!(ok("give Stein"), Command::Give { id: block::STONE, count: 1, to: None });
    assert_eq!(ok("give Alte Kiste 5 Runa vom Berg"), Command::Give { id: block::BRICK, count: 5, to: Some("Runa vom Berg".into()) });
    assert_eq!(ok("ban Runa vom Berg"), Command::Order(O::Ban("Runa vom Berg".into())));
    for text in ["help", "time 23:59", "time 0:07", "weather clear", "tp start", "tp volcano", "erupt", "tp Ada", "tp 1.5 80 -3", "tp 7 9", "give Stein 64", "give Stein 3 Ada B", "who", "trust Ada"] {
        // On the other side nobody knows the names of this language.
        assert_eq!(read(&ok(text).write(), &|_| None).unwrap(), ok(text), "{text}");
    }
    for text in ["", "fly", "time", "time 24", "time 7:60", "time -1", "time +7", "weather hot", "tp", "tp nan 3", "tp inf 0", "tp 1e9 0", "tp 0 300 0", "give", "give Gold", "give Stein 0",
        "give Stein 1000", "give Stein -1", "give #65535", "give #0", "give Stein Ada", "kick", "stop now", "help me", "erupt now"] {
        assert!(read(text, &thing).is_err(), "{text}");
    }
}

#[test]
fn every_command_has_a_rank() {
    use net::commands::*;
    let rank = |text: &str| read(text, &thing).unwrap().rank();
    for text in ["who", "help"] {
        assert_eq!(rank(text), Rank::Anybody);
    }
    for text in ["stop", "trust Ada", "distrust Ada"] {
        assert_eq!(rank(text), Rank::Owner);
    }
    for text in ["time 7", "weather rain", "tp start", "tp volcano", "erupt", "give Stein", "say x", "save", "kick A", "ban A", "pardon A", "forget A"] {
        assert_eq!(rank(text), Rank::Trusted, "{text}");
    }
    assert_eq!(fitting("").count(), LIST.len());
    assert_eq!(fitting("t").map(|e| e.word).collect::<Vec<_>>(), ["time", "tp", "trust"]);
    assert_eq!(fitting("sea").map(|e| e.word).collect::<Vec<_>>(), ["season"]);
    assert_eq!(fitting("tp 3").count(), 1);
}

#[test]
fn season_changes_the_time_of_year_and_keeps_the_weather() {
    use net::commands::*;
    let mut sim = Sim::new(World::new(1));
    sim.weather.brew(weather::Kind::Rain, 300.0);
    sim.weather.wet = 0.3;
    for (index, name) in ["spring", "summer", "autumn", "winter"].into_iter().enumerate() {
        let text = format!("season {name}");
        let command = read(&text, &thing).unwrap();
        assert_eq!(read(&format!("season {index}"), &thing).unwrap(), command);
        assert_eq!(command.write(), text);
        assert_eq!(command.rank(), Rank::Trusted);
        carry_out(&command, net::server::HOST, None, &mut sim, None);
        assert_eq!(sim.weather.season, index as f32 + 0.5);
        assert_eq!((sim.weather.kind, sim.weather.wet), (weather::Kind::Rain, 0.3));
    }
    assert_eq!(sim.weather.name(), "snowfall");
    assert!(sim.weather.snow > 0.0);
    carry_out(&read("season summer", &thing).unwrap(), net::server::HOST, None, &mut sim, None);
    assert_eq!((sim.weather.name(), sim.weather.snow), ("rain", 0.0));
    for text in ["season", "season -1", "season 4", "season 1.5", "season +1", "season 01", "season cold", "season summer winter"] {
        assert!(read(text, &thing).is_err(), "{text}");
    }
}

#[test]
fn commands_wait_for_somebody_who_may_allow_them() {
    let mut g = game(true);
    let a = g.join("Ada");
    let stone = g.server.guests[0].inventory.count(block::STONE);
    for _ in 0..5 {
        g.guests[a].client.send(ToServer::Command(format!("give #{} 64", block::STONE)));
    }
    g.run(5);
    // The server itself does nothing, and one at a time is enough.
    assert_eq!(g.server.asked.len(), 1);
    assert_eq!(g.server.guests[0].inventory.count(block::STONE), stone);
    // Nobody proved this name at a gate.
    assert_eq!(g.server.guests[0].proven(), None);
    g.run(30);
    g.guests[a].client.send(ToServer::Command("who".into()));
    g.run(5);
    assert_eq!(g.server.asked.len(), 2);
}

#[test]
fn give_without_a_name_goes_to_the_player_in_solo_play() {
    use net::commands::*;
    let mut sim = Sim::new(World::new(1));
    for (text, id, count) in [("give Stein ", block::STONE, 1), ("give Alte Kiste 12 ", block::BRICK, 12)] {
        let host = Host { name: "Host", at: [5.5, 90.0, 5.5], lies: false };
        let command = read(text, &thing).unwrap();
        assert_eq!(carry_out(&command, net::server::HOST, Some(host), &mut sim, None).1, Some(Deed::Gets(id, count)));
    }
}

#[test]
fn commands_do_what_they_say() {
    use net::commands::*;
    let mut g = game(true);
    let (a, b) = (g.join("Ada"), g.join("Bo"));
    let (ada, bo) = (g.server.guests[0].id, g.server.guests[1].id);
    let run = |g: &mut Game, who: u32, text: &str| {
        let host = Host { name: "Host", at: [5.5, 90.0, 5.5], lies: false };
        let command = read(text, &thing).unwrap();
        let out = carry_out(&command, who, Some(host), &mut g.sim, Some(&mut g.server));
        g.run(5);
        out
    };
    run(&mut g, ada, "give Stein 12");
    assert_eq!(g.server.guests[0].inventory.count(block::STONE), 12);
    run(&mut g, ada, "give Stein 7 bo");
    assert_eq!(g.server.guests[1].inventory.count(block::STONE), 7);
    assert!(g.guests[b].news.iter().any(|n| matches!(n, News::Supplies(c) if c[block::STONE as usize] == 7)));
    assert_eq!(run(&mut g, ada, "give Stein 7 Host").1, Some(Deed::Gets(block::STONE, 7)));
    assert_eq!(run(&mut g, 1, "give Stein").1, Some(Deed::Gets(block::STONE, 1)));
    assert_eq!(run(&mut g, ada, "give Stein 7 Nobody").1, None);
    assert_eq!(g.server.guests[0].inventory.count(block::STONE), 12);

    // Far away, on the ground, and the guest is not pulled back.
    run(&mut g, bo, "tp 200 -150");
    let at = g.server.guests[1].pos;
    assert_eq!([at[0], at[2]], [200.5, -149.5]);
    let [x, y, z] = cell(at);
    assert!(g.sim.world.is_solid(x, y - 1, z) || g.sim.world.get_block(x, y - 1, z) == block::WATER, "{at:?}");
    assert!(!g.sim.world.is_solid(x, y, z) && !g.sim.world.is_solid(x, y + 1, z));
    assert!(g.guests[b].news.contains(&News::Teleport(at)));
    g.guests[b].pos = at;
    g.run(60);
    assert_eq!(g.server.guests[1].pos, at);
    // Nobody ends up inside a mountain.
    run(&mut g, bo, "tp 200 2 -150");
    let [x, y, z] = cell(g.server.guests[1].pos);
    assert!(!g.sim.world.is_solid(x, y, z) && !g.sim.world.is_solid(x, y + 1, z));
    g.guests[b].pos = g.server.guests[1].pos;
    run(&mut g, ada, "tp BO");
    assert_eq!(g.server.guests[0].pos, g.server.guests[1].pos);
    g.guests[a].pos = g.server.guests[0].pos;
    run(&mut g, ada, "tp host");
    assert_eq!(g.server.guests[0].pos, [5.5, 90.0, 5.5]);
    assert_eq!(run(&mut g, 1, "tp Bo").1, Some(Deed::Goes(g.server.guests[1].pos)));

    assert_eq!(run(&mut g, ada, "time 18:15").1, Some(Deed::Hour(18.25)));
    run(&mut g, ada, "weather rain");
    assert_eq!(g.sim.weather.kind, weather::Kind::Rain);
    assert_eq!(g.guests[b].sim.weather.kind, weather::Kind::Rain);
    run(&mut g, ada, "season winter");
    assert_eq!(g.sim.weather.name(), "snowfall");
    assert_eq!(g.guests[b].sim.weather.season_name(), "Winter");
    assert_eq!(g.guests[b].sim.weather.name(), "snowfall");
    assert!(g.guests[b].sim.weather.snow > 0.0);
}

#[test]
fn a_guest_goes_to_a_volcano_and_sees_it_erupt() {
    use net::commands::*;
    use sim::volcano::{Stage, RUMBLES};
    let mut world = World::with_land(164, land::NEWEST);
    world.ensure_chunks_around(0, 0, 3);
    world.hosting = true;
    let mut g = Game { server: Server::new(true, 600, Some("Host".into())), sim: Sim::new(world), guests: Vec::new(), hour: 9.0 };
    let a = g.join("Ada");
    let ada = g.server.guests[0].id;
    for text in ["tp volcano", "erupt"] {
        let host = Host { name: "Host", at: [5.5, 90.0, 5.5], lies: false };
        carry_out(&read(text, &thing).unwrap(), ada, Some(host), &mut g.sim, Some(&mut g.server));
        g.guests[a].pos = g.server.guests[0].pos;
        g.run(5);
    }
    g.run(((RUMBLES + 3.0) / DT) as usize);
    let (here, there) = (&g.sim.volcanoes.awake, &g.guests[a].sim.volcanoes.awake);
    assert_eq!((here.len(), there.len()), (1, 1));
    assert_eq!((here[0].stage(), there[0].stage()), (Stage::Erupts, Stage::Erupts));
    assert_eq!(here[0].of.pos, there[0].of.pos);
    assert!((here[0].age - there[0].age).abs() < 1.5);
}

#[test]
fn rain_in_a_dug_hole_is_shared_with_present_and_late_guests() {
    use block::{STONE, WATER, AIR};
    use weather::Kind;
    let mut g = game(false);
    let first = g.join("First");
    for (x, z) in [(0, 0), (0, 1), (0, -1), (-1, 0), (1, 0)] {
        g.sim.world.set_block(x, 149, z, block::BEDROCK);
        for y in 150..=151 {
            g.sim.world.set_block(x, y, z, STONE);
        }
    }
    let at = [0, 151, 0];
    g.sim.dig(at, [0.5, 153.0, 0.5]);
    assert!(g.sim.world.rain.stored.contains_key(&at));
    g.sim.weather.set(1.0, Kind::Rain, 1.0, 0.0);
    g.sim.weather.brew(Kind::Rain, 80.0);
    g.sim.weather.settle();
    g.sim.rough = false;
    g.run(30);
    assert_eq!(g.sim.world.rain.stored[&at], 0.0);
    g.sim.rough = true;
    g.run(15 * 60);
    assert_eq!(g.sim.world.get_block(0, 151, 0), WATER);
    let late = g.join("Late");
    for i in [first, late] {
        assert_eq!(g.guests[i].sim.world.get_block(0, 151, 0), WATER);
    }
    g.sim.weather.set(3.5, Kind::Clear, 0.0, 0.0);
    g.sim.weather.settle();
    g.sim.world.set_block(1, 151, 0, AIR);
    g.run(180);
    assert_eq!(g.sim.world.get_block(0, 151, 0), WATER);
    g.sim.weather.set(1.0, Kind::Clear, 0.0, 0.0);
    g.sim.weather.settle();
    g.run(180);
    for i in [first, late] {
        assert_eq!(g.guests[i].sim.world.get_block(0, 151, 0), AIR);
    }
}

#[test]
fn rain_levels_follow_block_edits_even_when_pictures_are_skipped() {
    let mut g = game(false);
    g.sim.rough = false;
    let at = [-4, 151, 2];
    let [x, y, z] = at;
    g.sim.world.set_block(x, y, z, block::AIR);
    g.sim.world.catch_rain(at, 0.25);
    g.run(1); // No outstanding edits when the guest arrives.
    let a = g.join("First");
    assert_eq!(g.guests[a].sim.world.rain.stored.get(&at), Some(&0.25));

    g.server.guests[a].waiting = 256 * 1024;
    g.sim.world.catch_rain(at, 0.5);
    g.run(1);
    assert_eq!(g.guests[a].sim.world.rain.stored.get(&at), Some(&0.5));
    assert!(g.sim.world.rain.changed.is_empty());

    // A predicted placement out of reach gets corrected without a host edit.
    g.guests[a].sim.world.set_block(x, y, z, block::BRICK);
    g.guests[a].client.send(ToServer::Place(at, block::BRICK));
    g.run(1);
    assert_eq!(g.guests[a].sim.world.get_block(x, y, z), block::AIR);
    assert_eq!(g.guests[a].sim.world.rain.stored.get(&at), Some(&0.5));

    g.sim.world.set_block(x, y, z, block::WATER);
    g.sim.world.catch_rain(at, 1.0);
    g.run(1);
    assert_eq!(g.guests[a].sim.world.get_block(x, y, z), block::WATER);
    assert_eq!(g.guests[a].sim.world.rain.stored.get(&at), Some(&1.0));
    // Older worlds may still hold a partial level in a water block.
    g.sim.world.catch_rain(at, 0.75);
    let b = g.join("Late");
    for i in [a, b] {
        assert_eq!(g.guests[i].sim.world.rain.stored.get(&at), Some(&0.75));
    }

    g.sim.world.set_block(x, y, z, block::AIR);
    g.sim.world.catch_rain(at, 0.0);
    g.run(1);
    for i in [a, b] {
        assert_eq!(g.guests[i].sim.world.rain.stored.get(&at), Some(&0.0));
    }
    // Forget the excavation without another block edit. Zero was not removal.
    g.sim.world.rain.stored.remove(&at);
    g.sim.world.rain.changed.insert(at);
    g.run(1);
    for i in [a, b] {
        assert!(!g.guests[i].sim.world.rain.stored.contains_key(&at));
    }
}

#[test]
fn rain_frames_distinguish_dry_holes_and_reject_invalid_levels() {
    let cell = [-7, 151, 2];
    let levels = ToGuest::Rain(vec![(cell, None), (cell, Some(0.0)), (cell, Some(1.0))]);
    assert_eq!(ToGuest::decode(&levels.encode()[2..]), Some(levels));
    for level in [-0.01, 1.01, f32::NAN, f32::INFINITY] {
        let bytes = ToGuest::Rain(vec![(cell, Some(level))]).encode();
        assert_eq!(ToGuest::decode(&bytes[2..]), None);
    }
    let bytes = ToGuest::Rain(vec![(cell, Some(0.5)); EDITS]).encode();
    assert!(bytes.len() - 2 <= SERVER_FRAME);
    assert!(ToGuest::decode(&bytes[2..]).is_some());
    assert!(ToGuest::decode(&bytes[2..bytes.len() - 1]).is_none());
}

#[test]
fn two_guests_see_the_same_ford_after_old_and_new_world_reload() {
    for old in [true, false] {
        let mut saved = World::with_land(44, land::NEWEST);
        if old {
            let taken = land::clearing::Taken::new(&saved.lines, [(30, 75, 30)].into_iter(), [].into_iter());
            saved.found_late(&taken);
        } else {
            saved.found_cities(&Vec::new());
            for city in &mut saved.lines.cities {
                std::sync::Arc::make_mut(city).grow(9.);
            }
        }
        std::sync::Arc::make_mut(saved.lines.ford.as_mut().unwrap()).grow(9.);
        let rows = saved.city_rows();
        let mut host = World::with_land(44, land::NEWEST);
        host.found_cities(&rows);
        assert_eq!(host.lines.cities.is_empty(), old);
        let town = host.lines.ford.clone().unwrap();
        let [x, z] = town.world(land::ford::PLOTS[0].at);
        let y = town.pos[1] + 2;
        host.generate_chunk(x >> 4, z >> 4);
        host.set_block(x, y, z, block::RED_GLASS);
        host.hosting = true;
        let mut g = game(false);
        g.sim = Sim::new(host);
        g.join("A");
        g.join("B");
        g.run(4);
        for guest in &mut g.guests {
            let world = &mut guest.sim.world;
            assert_eq!(world.lines.cities.len(), g.sim.world.lines.cities.len());
            let other = world.lines.ford.as_ref().unwrap();
            assert_eq!(other.pos, town.pos);
            assert_eq!(other.eras, town.eras);
            assert_eq!(other.world([0, 27]), town.world([0, 27]));
            world.generate_chunk(x >> 4, z >> 4);
            assert_eq!(world.get_block(x, y, z), block::RED_GLASS);
            for h in town.pos[1]..=town.pos[1] + 52 {
                assert_eq!(world.get_block(x, h, z), g.sim.world.get_block(x, h, z), "old={old} y={h}");
            }
        }
    }
}
