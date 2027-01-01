//! A recipe change cannot relabel cargo. Switching a factory between recipes
//! must also resume with the original goods after a save in mid-batch.

use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::Ground;
use libanysky::rules::research::TOPICS;
use libanysky::rules::{save, Command, Kind, World};

fn plant(kind: Kind) -> (World, u16) {
    let mut w = World::plain(3);
    for tile in &mut w.fields { tile.ground = Ground::Rock; }
    w.known = (1 << TOPICS.len()) - 1;
    w.crowns = 100_000;
    w.stock = [300; goods::COUNT];
    w.anywhere = true;
    w.run(Command::Build { kind, x: 20, y: 20, turn: 0 }).unwrap();
    let n = w.field(20, 20).building - 1;
    (w, n)
}

#[test]
fn a_kitchen_waits_for_pickup_and_returns_unused_algae() {
    let (mut w, n) = plant(Kind::Kitchen);
    let algae = w.stock[Good::Algae as usize];
    let b = w.buildings[n as usize].as_mut().unwrap();
    b.has = [3, 4, 0];
    b.done = [1, 0, 0];
    w.run(Command::Crop { building: n, action: 1 }).unwrap();
    assert_eq!(w.recipe(n).unwrap().takes[0].0, Good::Algae);
    assert_eq!(w.stock[Good::Algae as usize], algae);
    w.buildings[n as usize].as_mut().unwrap().done = [0; 3];
    w.run(Command::Crop { building: n, action: 1 }).unwrap();
    assert_eq!(w.recipe(n).unwrap().takes[0].0, Good::Potato);
    assert_eq!(w.building(n).unwrap().has, [0, 4, 0]);
    assert_eq!(w.stock[Good::Algae as usize], algae + 3);
    let mut restored = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(restored.recipe(n).unwrap().takes[0].0, Good::Potato);
    restored.run(Command::Crop { building: n, action: 2 }).unwrap();
    assert_eq!(restored.recipe(n).unwrap().takes[0].0, Good::Bean);
    assert_eq!(restored.stock[Good::Algae as usize], algae + 3);
}

#[test]
fn the_pharmacy_keeps_its_medicine_reserve() {
    let (mut w, n) = plant(Kind::Pharmacy);
    w.stock[Good::Medicine as usize] = 0;
    w.run(Command::Crop { building: n, action: 1 }).unwrap();
    assert_eq!(w.recipe(n).unwrap().gives, &[(Good::Medicine, 1)]);
    w.stock[Good::Medicine as usize] = 30;
    w.run(Command::Crop { building: n, action: 1 }).unwrap();
    assert_eq!(w.recipe(n).unwrap().gives, &[(Good::Spray, 2)]);
    let mut loaded = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(loaded.farming, w.farming);
    loaded.stock[Good::Medicine as usize] = 0;
    loaded.run(Command::Crop { building: n, action: 1 }).unwrap();
    assert_eq!(loaded.recipe(n).unwrap().gives, &[(Good::Medicine, 1)]);
}
