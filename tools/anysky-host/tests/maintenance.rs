//! Wear only applies after the grace period. A service call must survive
//! a save in the middle of its outward trip without a second bill.
use libanysky::rules::goods;
use libanysky::rules::island::{index, Ground, SIDE};
use libanysky::rules::maintenance::{decode, encode, output, PRICE};
use libanysky::rules::research::{Topic, TOPICS};
use libanysky::rules::{save, Command, Kind, World};

const MINUTE: u64 = 60_000;

fn mill() -> (World, u16) {
    let mut w = World::plain(7);
    w.known = (1u64 << TOPICS.len()) - 1;
    w.crowns = 1_000_000;
    w.stock = [100; goods::COUNT];
    w.anywhere = true;
    for y in 1..8 {
        for x in 1..8 {
            w.fields[index(x,y)].ground = Ground::Rock;
        }
    }
    w.run(Command::Build { kind: Kind::Wind, x: 2, y: 2, turn: 0 }).unwrap();
    let id = w.field(2,2).building - 1;
    w.run(Command::Cable { x: 2, y: 1 }).unwrap();
    assert!(w.knows(Topic::Shield));
    (w, id)
}

#[test]
fn grace_period_and_output_steps() {
    let (mut w, id) = mill();
    w.advance(20 * MINUTE);
    assert_eq!(w.condition(id), 100);
    w.advance(60 * MINUTE);
    assert_eq!(w.condition(id), 40);
    assert_eq!(output(w.condition(id)), 100);
    w.advance(MINUTE);
    assert_eq!(output(w.condition(id)), 90);
    w.advance(19 * MINUTE);
    assert_eq!(output(w.condition(id)), 70);
}

#[test]
fn only_one_crew_and_one_payment_even_after_loading() {
    let (mut w, id) = mill();
    w.advance(85 * MINUTE);
    let before = w.crowns;
    w.repair_action(id, 1).unwrap();
    assert_eq!(w.crowns, before - PRICE);
    assert!(w.repair_action(id, 1).is_err());
    assert!(w.repair_action(id, 2).is_err());
    w.advance(15_000);
    let bytes = encode(&w.maintenance);
    assert!(decode(&bytes[..bytes.len()-1]).is_none());
    let mut loaded = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(loaded.maintenance, w.maintenance);
    loaded.advance(MINUTE);
    w.advance(10_000);
    w.advance(50_000);
    assert_eq!(loaded.maintenance, w.maintenance);
    assert_eq!(loaded.crowns, w.crowns);
    assert_eq!(w.condition(id), 100);
}

#[test]
fn a_patch_is_available_on_a_stranded_island() {
    let (mut w, id) = mill();
    w.advance(85 * MINUTE);
    w.crowns = 0;
    w.stock.fill(0);
    assert!(w.repair_action(id, 1).is_err());
    w.repair_action(id, 2).unwrap();
    assert!(w.repair_busy(id));
    w.advance(2 * MINUTE);
    assert_eq!(w.condition(id), 40);
    assert!(!w.repair_busy(id));
}

#[test]
fn extending_a_line_keeps_the_worn_field_and_disconnected_parts_stay_separate() {
    let mut w = World::plain(7);
    w.known = ((1u64 << TOPICS.len()) - 1) & !(1 << Topic::Shield as u32);
    w.crowns = 100_000;
    for y in 1..10 {
        for x in 1..10 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    w.run(Command::Cable { x: 4, y: 5 }).unwrap();
    // No other targets, so even a medium storm is enough.
    for _ in 0..24 {
        let (_, end, strength) = w.next_storm().unwrap();
        w.advance(end - w.now + 5_000);
        if strength >= 2 { break; }
    }
    let first = w.repair_list();
    // A slightly damaged cable is not yet due. The net still knows its anchor.
    let old = w.nets.iter().find(|t| t.power).unwrap().sections[0];
    let health = w.condition(old);
    assert!(health < 100);
    assert!(first.is_empty());
    w.run(Command::Cable { x: 4, y: 4 }).unwrap();
    assert_eq!(w.condition(old), health);
    assert_eq!(w.line_return(4, 5), 1);
    // A U turned on its side, with the joining bar in the next 8x8 square.
    for x in 5..=8 {
        w.run(Command::Cable { x, y: 5 }).unwrap();
        w.run(Command::Cable { x, y: 7 }).unwrap();
    }
    w.run(Command::Cable { x: 8, y: 6 }).unwrap();
    let net = w.nets.iter().find(|t| t.power && t.sections.contains(&old)).unwrap();
    assert_eq!(net.sections.len(), 3);
    assert_eq!(w.condition(old), health);
    let loaded = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(loaded.condition(old), health);
    assert_eq!(w.maintenance, loaded.maintenance);
}

#[test]
fn the_demolition_quote_and_refund_agree() {
    let (mut w, id) = mill();
    let fresh = w.demolition_value(id).unwrap();
    w.advance(85 * MINUTE);
    let (price, list) = w.demolition_value(id).unwrap();
    assert!(price < fresh.0);
    let before = w.crowns;
    let stock = w.stock;
    w.run(Command::Clear { x: 2, y: 2 }).unwrap();
    assert_eq!(w.crowns, before + price);
    for (good, n) in list {
        assert_eq!(w.stock[good as usize], stock[good as usize] + i32::from(n));
    }
    assert_eq!(w.condition(id), 100);
}

#[test]
fn a_repair_only_counts_work_done_with_a_specialist_present() {
    let (mut w, _) = mill();
    w.run(Command::Build { kind: Kind::House, x: 5, y: 3, turn: 0 }).unwrap();
    let house = usize::from(w.field(5, 3).building - 1);
    let home = w.buildings[house].as_mut().unwrap();
    home.level = 2;
    home.people = 1;
    w.run(Command::Mast { x: 6, y: 6, voltage: 0 }).unwrap();
    let mast = (2 * SIDE * SIDE) as u16 + index(6, 6) as u16;
    // A badly damaged mast needs 45 seconds of work after arrival.
    let mut wear = vec![0; 9];
    wear.extend(1u16.to_le_bytes());
    wear.extend(mast.to_le_bytes());
    wear.push(20);
    wear.extend(0u32.to_le_bytes());
    wear.extend(u64::MAX.to_le_bytes());
    wear.extend(w.now.to_le_bytes());
    wear.extend([0; 4]);
    w.maintenance = decode(&wear).unwrap();
    w.repair_action(mast, 1).unwrap();
    w.advance(30_000 + 10_000);
    w.buildings[house].as_mut().unwrap().level = 1;
    w.advance(40_000);
    assert!(w.repair_busy(mast));
    assert_eq!(w.condition(mast), 20);
    let mut loaded = save::read(&save::write(&mut w)).unwrap();
    loaded.buildings[house].as_mut().unwrap().level = 2;
    assert_eq!(loaded.repair_status(mast).unwrap().1, 35);
    loaded.advance(34_999);
    assert_eq!(loaded.condition(mast), 20);
    loaded.advance(1);
    assert_eq!(loaded.condition(mast), 100);
    assert!(!loaded.repair_busy(mast));
}

/// Two more mills beside the one that is already worn.
fn three_mills() -> (World, [u16; 3]) {
    let (mut w, first) = mill();
    let [b, c] = [[4, 2], [6, 2]].map(|[x, y]| {
        w.run(Command::Build { kind: Kind::Wind, x, y, turn: 0 }).unwrap();
        w.run(Command::Cable { x, y: 1 }).unwrap();
        w.field(x, y).building - 1
    });
    w.advance(85 * MINUTE);
    (w, [first, b, c])
}

#[test]
fn the_contractor_works_through_the_calls_one_after_another() {
    let (mut w, ids) = three_mills();
    let before = w.crowns;
    for id in ids {
        assert!(w.condition(id) < 40);
        w.repair_action(id, 1).unwrap();
        assert!(w.repair_action(id, 1).is_err(), "nobody pays twice");
    }
    assert_eq!(w.crowns, before - 3 * PRICE);
    assert_eq!(ids.map(|id| w.repair_place(id)), [None, Some(1), Some(2)]);
    // 30 seconds on the way and 45 on site for everybody before.
    assert_eq!(ids.map(|id| w.repair_status(id).unwrap().1), [30, 105, 180]);
    let mut loaded = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(loaded.maintenance, w.maintenance);
    for w in [&mut w, &mut loaded] {
        for done in 1..=3 {
            w.advance(80_000);
            let whole = ids.map(|id| w.condition(id) > 90);
            assert_eq!(whole, [0, 1, 2].map(|i| i < done));
        }
        assert!(ids.iter().all(|&id| !w.repair_busy(id)));
    }
    assert_eq!(loaded.crowns, w.crowns);
}

#[test]
fn who_waits_for_the_contractor_gets_the_money_back() {
    let (mut w, [first, second, third]) = three_mills();
    for id in [first, second, third] { w.repair_action(id, 1).unwrap(); }
    let before = w.crowns;
    w.repair_action(second, 5).unwrap();
    assert_eq!(w.crowns, before + PRICE);
    assert!(w.repair_action(second, 5).is_err());
    assert!(w.repair_action(first, 5).is_err(), "already on the way");
    assert_eq!(w.repair_place(third), Some(1));
    // A demolished building leaves the line too.
    let (price, _) = w.demolition_value(third).unwrap();
    let before = w.crowns;
    w.run(Command::Clear { x: 6, y: 2 }).unwrap();
    assert_eq!(w.crowns, before + price + PRICE);
    assert_eq!(w.repair_place(third), None);
}

#[test]
fn a_game_from_before_the_line_of_calls_still_opens() {
    let (mut w, ids) = three_mills();
    w.repair_action(ids[0], 1).unwrap();
    let bytes = encode(&w.maintenance);
    assert_eq!(decode(&bytes[..bytes.len() - 2]).as_ref(), Some(&w.maintenance));
    // Nobody waits for a crew that is already there, or twice.
    let with = |calls: &[u16]| {
        let mut b = bytes[..bytes.len() - 2].to_vec();
        b.extend((calls.len() as u16).to_le_bytes());
        for c in calls { b.extend(c.to_le_bytes()); }
        decode(&b)
    };
    assert!(with(&[ids[1], ids[2]]).is_some());
    for bad in [&[ids[0]][..], &[ids[1], ids[1]], &[u16::MAX], &[999]] { assert!(with(bad).is_none()); }
}
