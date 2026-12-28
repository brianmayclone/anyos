//! What villages make, lack and swap, without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;


use land::Region;
use life::market::{Market, Markets, Trade, ANGRY, GOODS};
use life::{Life, Person, Species};
use world::World;

const HERE: physics::Cell = [100, 70, 40];

fn market(all: &mut Markets) -> &mut Market {
    all.at(HERE, Region::Meadow)
}

#[test]
fn stocks_settle_and_every_trade_has_something_to_sell() {
    let mut dead = 0;
    for n in 0..40 {
        let mut all = Markets { now: 1000, ..Markets::default() };
        let m = all.at([n * 777, 70, n * 31], [Region::Meadow, Region::Forest, Region::North][n as usize % 3]);
        for (id, _, plenty) in GOODS {
            let has = m.stock[&id];
            assert!((0.0..=plenty * 2.2).contains(&has), "{id}: {has} of {plenty}");
            assert!((0.3..=5.0).contains(&m.scarce(id)));
        }
        for house in 0..5 {
            let f = m.offer(house, 0);
            assert!(f.want.0 != f.give.0 && f.want.1 > 0 && f.give.1 > 0 && f.want.1 <= 32 && f.give.1 <= 64);
            assert!(m.trade_of(house).makes().iter().any(|g| g.0 == f.give.0));
            dead += (m.stock[&f.give.0] < 1.0) as u32;
        }
    }
    // Some lack what they need for their work, but few.
    assert!(dead < 20, "{dead} of 200 have nothing");
}

#[test]
fn what_is_brought_gets_cheap_and_time_makes_it_dear_again() {
    let mut all = Markets { now: 1000, ..Markets::default() };
    let first = market(&mut all).offer(0, 0);
    let before = market(&mut all).price(first.want.0);
    for _ in 0..6 {
        market(&mut all).swap(&first);
    }
    let after = market(&mut all).price(first.want.0);
    assert!(after < before * 0.75, "{before} then {after}");
    all.now += 200;
    let later = market(&mut all).price(first.want.0);
    assert!(later > after, "{after} then {later}");
}

#[test]
fn nobody_gets_rich_in_one_village() {
    [false, true].into_iter().for_each(swap_around);
}

fn swap_around(lit: bool) {
    // Swap around everything that is offered, always what pays most.
    let mut all = Markets { now: 1000, ..Markets::default() };
    let m = market(&mut all);
    m.lit = lit;
    let worth = |bag: &std::collections::BTreeMap<block::Id, u32>| bag.iter().map(|(id, n)| GOODS.iter().find(|g| g.0 == *id).map_or(0.0, |g| g.1) * *n as f32).sum::<f32>();
    let mut bag: std::collections::BTreeMap<block::Id, u32> = GOODS.iter().map(|g| (g.0, 40)).collect();
    let start = worth(&bag);
    for round in 0..400u16 {
        let f = m.offer((round % 5) as u8, 8);
        let has = bag.entry(f.want.0).or_default();
        if *has >= f.want.1 as u32 {
            *has -= f.want.1 as u32;
            *bag.entry(f.give.0).or_default() += f.give.1 as u32;
            m.swap(&f);
        }
    }
    let end = worth(&bag);
    println!("light {lit}: {start} became {end}");
    assert!(end < start * 1.6, "{start} became {end}");
}

#[test]
fn a_village_with_light_makes_and_gives_more() {
    let (mut dark, mut all) = (Markets::default(), Markets::default());
    let (a, b) = (market(&mut dark).clone(), market(&mut all));
    b.lit = true;
    let worth = |m: &Market, house: u8| {
        let f = m.offer(house, 2);
        m.price(f.give.0) * f.give.1 as f32 / (m.price(f.want.0) * f.want.1 as f32)
    };
    let sum = |m: &Market| (0..5).map(|h| worth(m, h)).sum::<f32>();
    assert!(sum(b) > sum(&a) * 1.1, "{} {}", sum(b), sum(&a));
    dark.now = 240;
    all.now = 240;
    let stock = |m: &Market| life::market::GOODS.iter().map(|g| g.1 * m.stock[&g.0]).sum::<f32>();
    let (a, b) = (stock(market(&mut dark)), stock(market(&mut all)));
    assert!(b > a * 1.03, "{b} {a}");
}

#[test]
fn friends_get_more_for_the_same() {
    let mut all = Markets { now: 1000, ..Markets::default() };
    let m = market(&mut all);
    let mut better = 0;
    for house in 0..5 {
        let rate = |done: u16| {
            let f = m.offer(house, done);
            f.give.1 as f32 * m.price(f.give.0) / (f.want.1 as f32 * m.price(f.want.0))
        };
        better += (0..6).map(rate).sum::<f32>().lt(&(100..106).map(rate).sum::<f32>()) as u32;
    }
    assert!(better >= 4, "{better} of 5");
}

/// The first village on the railway, with people in it.
fn station(seed: u32) -> (World, Life, land::Site, Person) {
    let mut w = World::with_land(seed, 2);
    let [x, _, z] = w.lines.home().unwrap();
    let site = (-2..=2).find_map(|i| w.village(x, z + i * 60)).expect("a village");
    w.ensure_chunks_around(site.pos[0], site.pos[2], 4);
    let [x, h, z] = site.pos;
    let who = Person { id: 1, pos: [x as f32 + 3.5, h as f32 + 1.0, z as f32 + 3.5], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: false };
    let mut life = Life::new(3);
    for _ in 0..240 {
        life.step(&w, &[who], false, 1.0 / 60.0);
    }
    (w, life, site, who)
}

#[test]
fn people_tell_what_the_next_village_lacks() {
    let mut heard = 0;
    for seed in [42, 7, 1234] {
        let (w, mut life, site, _) = station(seed);
        let next = w.lines.neighbours(site.pos);
        assert_eq!(next.len(), 2);
        assert!(next[0][0] > site.pos[0] + 800 && next[1][0] < site.pos[0] - 800, "{next:?} around {:?}", site.pos);
        let ids: Vec<u32> = life.creatures.iter().filter(|c| c.species == Species::Villager).map(|c| c.id).collect();
        for id in ids {
            let speech = life.talk(id, 1, |_| 0).unwrap();
            let Some((good, there)) = speech.rumour else { continue };
            heard += 1;
            let at = next.iter().find(|n| [n[0], n[2]] == there).expect("a village of the line");
            assert!(w.lines.called(there).is_some_and(|n| !n.is_empty()));
            let m = &life.village.markets.all;
            assert!(m[at].price(good) > m[&site.pos].price(good) * 1.29);
        }
    }
    assert!(heard >= 6, "{heard} rumours");
}

#[test]
fn carrying_goods_to_the_next_village_pays() {
    let (w, mut life, site, _) = station(42);
    let there = w.lines.neighbours(site.pos)[0];
    let markets = &life.village.markets;
    let (good, gap) = markets.gap(site.pos, there).expect("something they lack");
    println!("{} is worth {gap} times as much there", block::name(good));
    let cheap = markets.all[&site.pos].price(good);
    let m = life.village.markets.all.get_mut(&there).unwrap();
    let before = m.price(good);
    m.swap(&life::village::Favour { want: (good, 10), give: (block::WHEAT, 1) });
    assert!(m.price(good) < before && before > cheap);
}

#[test]
fn who_breaks_houses_is_seen_and_gets_nothing_for_a_while() {
    let (_, mut life, site, who) = station(42);
    let near = math::cell(who.pos);
    let far = [near[0] + 300, near[1], near[2]];
    assert_eq!(life.wronged(site.pos, far), None, "nobody was there");
    assert_eq!(life.village.markets.all[&site.pos].grudge, 0.0);
    let id = life.creatures.iter().find(|c| c.species == Species::Villager).unwrap().id;
    let at = math::cell(life.creatures.iter().find(|c| c.id == id).unwrap().pos);
    assert!(life.wronged(site.pos, at).is_some());
    assert_eq!(life.wronged(site.pos, at), None, "says it once");
    (0..6).for_each(|_| {
        life.wronged(site.pos, at);
    });
    assert!(life.village.markets.all[&site.pos].grudge > ANGRY);
    life.talk(id, 1, |_| 99);
    let speech = life.talk(id, 1, |_| 99).unwrap();
    assert!(speech.sulks && !speech.thanks);
    life.village.markets.now += 60;
    assert!(!life.talk(id, 1, |_| 99).unwrap().sulks, "anger fades");
}

#[test]
fn trades_have_names_and_goods() {
    for t in Trade::ALL {
        assert!(!t.name().is_empty() && !t.makes().is_empty());
        for (id, _) in t.makes().iter().chain(t.needs()) {
            assert!(block::is_collectible(*id) && GOODS.iter().any(|g| g.0 == *id), "{:?} {}", t, id);
        }
    }
    assert!(GOODS.iter().all(|g| block::is_collectible(g.0) && !block::name(g.0).is_empty()));
}

#[test]
fn a_good_name_is_worth_something() {
    let mut all = Markets::default();
    let m = market(&mut all);
    // More for what one brings, the better people talk.
    let rate = |fame: i8| (0..5).map(|house| {
        let f = m.offer_to(house, 0, fame);
        f.give.1 as f32 * m.price(f.give.0) / (f.want.1 as f32 * m.price(f.want.0))
    }).sum::<f32>();
    let [bad, none, good] = [-10, 0, 10].map(rate);
    println!("{bad} {none} {good}");
    assert!(bad < none && none < good && bad > 0.0);
    assert!((0..5).all(|house| m.offer(house, 0) == m.offer_to(house, 0, 0)));
}
