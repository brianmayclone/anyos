//! The grid is rebuilt through the same tools that a player can use.
use libanysky::rules::island::{index, Ground, HIGH, MEDIUM, SIDE};
use libanysky::rules::people::beds;
use libanysky::rules::research::{Topic, TOPICS};
use libanysky::rules::{goods, maintenance, save, Command, Kind, Refused, World};

fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap();
    w.field(x, y).building - 1
}

fn island() -> World {
    let mut w = World::plain(7);
    w.known = (1 << TOPICS.len()) - 1;
    w.crowns = 1_000_000;
    w.stock = [100; goods::COUNT];
    for y in 1..22 {
        for x in 1..42 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    w
}

fn residents(w: &mut World, level: u8) -> u16 {
    let id = build(w, Kind::House, 4 * i32::from(level), 18);
    let b = w.buildings[id as usize].as_mut().unwrap();
    b.level = level;
    b.people = beds(level);
    id
}

#[test]
fn research_and_local_skill_are_both_required() {
    for (voltage, topic, level) in [
        (0, Topic::LowVoltage, 2),
        (MEDIUM, Topic::MediumVoltage, 3),
        (HIGH, Topic::HighVoltage, 4),
    ] {
        for station in [false, true] {
            if station && voltage == 0 { continue; }
            let mut w = island();
            let project = if station {
                Command::Substation { x: 5, y: 6, voltage }
            } else {
                Command::Mast { x: 5, y: 6, voltage }
            };
            residents(&mut w, level - 1);
            let before = w.crowns;
            assert_eq!(w.run(project), Err(Refused::Electricians(voltage)));
            assert_eq!(w.crowns, before);
            assert_eq!(w.field(5, 6).above, 0);
            residents(&mut w, level);
            w.known &= !(1 << topic as u8);
            assert_eq!(w.run(project), Err(Refused::Unknown));
            w.known |= 1 << topic as u8;
            w.run(project).unwrap();
            assert!(w.crowns < before);
        }
    }
}

#[test]
fn each_voltage_has_its_own_reach_and_connections() {
    let mut w = island();
    residents(&mut w, 4);
    for (y, voltage, span) in [(2, 0, 5), (3, MEDIUM, 10), (4, HIGH, 15)] {
        w.run(Command::Mast { x: 3, y, voltage }).unwrap();
        w.run(Command::Mast { x: 3 + span, y, voltage }).unwrap();
        assert_eq!(w.spans(3, y).collect::<Vec<_>>(), [[3 + span, y]]);
        w.run(Command::Clear { x: 3 + span, y }).unwrap();
        w.run(Command::Mast { x: 4 + span, y, voltage }).unwrap();
        assert_eq!(w.spans(3, y).count(), 0);
    }
    for voltage in [MEDIUM, HIGH] {
        w.run(Command::Cable { x: 8, y: 8 }).unwrap();
        assert!(w.run(Command::Mast { x: 8, y: 8, voltage }).is_err());
        w.run(Command::Clear { x: 8, y: 8 }).unwrap();
    }
    assert!(w.run(Command::Substation { x: 8, y: 8, voltage: 0 }).is_err());
    assert!(w.run(Command::Mast { x: 8, y: 8, voltage: MEDIUM | HIGH }).is_err());
}

/// A 50 kW water wheel feeds a load via a symmetric row of substations.
/// In the high-voltage case, one medium-voltage mast joins each pair of stations.
fn transmission(voltage: u8, distance: i32) -> (World, u16) {
    let mut w = island();
    residents(&mut w, 2);
    residents(&mut w, 3);
    residents(&mut w, 4);
    w.fields[index(1, 6)].ground = Ground::Water;
    build(&mut w, Kind::WaterWheel, 2, 6);
    w.run(Command::Cable { x: 4, y: 6 }).unwrap();
    w.run(Command::Substation { x: 5, y: 6, voltage: MEDIUM }).unwrap();
    let first = if voltage == HIGH { 8 } else { 6 };
    let last = first + distance;
    for x in [first, last] {
        w.run(Command::Mast { x, y: 6, voltage }).unwrap();
    }
    if voltage == HIGH {
        for x in [first - 1, last + 1] {
            w.run(Command::Substation { x, y: 6, voltage: HIGH }).unwrap();
        }
        for x in [first - 2, last + 2] {
            w.run(Command::Mast { x, y: 6, voltage: MEDIUM }).unwrap();
        }
    }
    let end = last + (first - 5);
    w.run(Command::Substation { x: end, y: 6, voltage: MEDIUM }).unwrap();
    w.run(Command::Cable { x: end + 1, y: 6 }).unwrap();
    let load = build(&mut w, Kind::DustTrap, end + 2, 6);
    (w, load)
}

#[test]
fn conversion_and_distance_each_reduce_delivered_power() {
    for (voltage, length) in [(MEDIUM, 10), (HIGH, 15)] {
        let delivered = |distance| {
            let (w, load) = transmission(voltage, distance);
            let net = w.net_of(load, true).unwrap();
            assert!(net.supply > 0 && net.supply < 50);
            assert_eq!(net.supply + net.loss, 50);
            net.supply
        };
        let short = delivered(2);
        assert!(delivered(length) < short);
        let (w, load) = transmission(voltage, length + 1);
        assert_eq!(w.building(load).unwrap().rate, 0);
    }
}

#[test]
fn a_high_voltage_connection_needs_both_kinds_of_station_after_loading() {
    let (mut w, load) = transmission(HIGH, 15);
    let mut w = save::read(&save::write(&mut w)).unwrap();
    assert!(w.knows(Topic::HighVoltage));
    assert!(w.building(load).unwrap().rate > 0);
    for (x, voltage) in [(5, MEDIUM), (7, HIGH), (24, HIGH), (26, MEDIUM)] {
        w.run(Command::Clear { x, y: 6 }).unwrap();
        assert_eq!(w.building(load).unwrap().rate, 0);
        w.run(Command::Substation { x, y: 6, voltage }).unwrap();
        assert!(w.building(load).unwrap().rate > 0);
    }
}

#[test]
fn a_broken_terminal_needs_a_qualified_crew_even_for_emergency_work() {
    for (voltage, level) in [(0, 2), (MEDIUM, 3), (HIGH, 4)] {
        let mut w = island();
        let house = residents(&mut w, level);
        w.run(Command::Mast { x: 6, y: 6, voltage }).unwrap();
        let line = (2 * SIDE * SIDE) as u16 + index(6, 6) as u16;
        // One severely damaged section, no workshops or outstanding jobs.
        let mut wear = vec![0; 9];
        wear.extend(1u16.to_le_bytes());
        wear.extend(line.to_le_bytes());
        wear.push(20);
        wear.extend(0u32.to_le_bytes());
        wear.extend(u64::MAX.to_le_bytes());
        wear.extend(w.now.to_le_bytes());
        wear.extend([0u8; 4]);
        w.maintenance = maintenance::decode(&wear).unwrap();
        w.buildings[house as usize].as_mut().unwrap().people = 0;
        let before = w.crowns;
        for action in 0..=2 {
            assert_eq!(w.repair_action(line, action), Err(Refused::Electricians(voltage)));
        }
        assert_eq!(w.crowns, before);
        assert!(!w.repair_busy(line));
        w.buildings[house as usize].as_mut().unwrap().people = 1;
        w.repair_action(line, 1).unwrap();
        assert!(w.repair_busy(line));
    }
}

#[test]
fn local_generation_does_not_make_the_imported_power_lossless() {
    let (mut w, load) = transmission(MEDIUM, 10);
    let imported = w.net_of(load, true).unwrap().supply;
    w.fields[index(20, 4)].ground = Ground::Water;
    build(&mut w, Kind::WaterWheel, 18, 4);
    let net = w.net_of(load, true).unwrap();
    assert_eq!(net.supply, 50 + imported);
    assert_eq!(net.loss, 50 - imported);
}

#[test]
fn charging_a_remote_battery_spends_power_in_the_transformers_and_wires() {
    let (mut w, load) = transmission(MEDIUM, 10);
    let expected = w.net_of(load, true).unwrap().supply;
    w.run(Command::Clear { x: 19, y: 6 }).unwrap();
    let battery = build(&mut w, Kind::Battery, 19, 6);
    let net = w.net_of(battery, true).unwrap();
    assert_eq!(net.flow, expected);
    assert_eq!(net.flow + net.loss, 50);
    assert!(net.loss > 0);
    w.advance(5000);
    assert_eq!(w.building(battery).unwrap().charge, expected as u32 * 5);
}

#[test]
fn a_remote_battery_can_supply_a_full_load_and_pay_the_line_losses() {
    let (mut w, load) = transmission(MEDIUM, 10);
    w.run(Command::Clear { x: 2, y: 6 }).unwrap();
    let battery = build(&mut w, Kind::Battery, 2, 6);
    w.buildings[battery as usize].as_mut().unwrap().charge = 6000;
    w.run(Command::Road { x: 3, y: 3 }).unwrap();
    let net = w.net_of(load, true).unwrap();
    assert_eq!(net.demand, 10);
    assert_eq!(net.share, 1000);
    assert!(net.loss > 0);
    assert_eq!(-net.flow, net.demand + net.loss);
    let discharge = -net.flow as u32;
    w.advance(5000);
    assert_eq!(w.building(battery).unwrap().charge, 6000 - 5 * discharge);
}

#[test]
fn losing_the_last_local_specialist_disconnects_the_line_until_staff_returns() {
    let (mut w, load) = transmission(HIGH, 15);
    assert!(w.building(load).unwrap().rate > 0);
    w.run(Command::Clear { x: 16, y: 18 }).unwrap();
    assert_eq!(w.building(load).unwrap().rate, 0);
    let mut w = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(w.building(load).unwrap().rate, 0);
    residents(&mut w, 4);
    w.run(Command::Road { x: 5, y: 1 }).unwrap();
    assert!(w.building(load).unwrap().rate > 0);
}


#[test]
fn local_and_remote_loads_get_the_same_share_after_transmission_costs() {
    let (mut w, distant) = transmission(MEDIUM, 8);
    let local = build(&mut w, Kind::DustTrap, 4, 4);
    let net = w.net_of(distant, true).unwrap();
    assert_eq!(net.demand, 20);
    // Receiving one kW at each end costs 1 + 1/efficiency kW at the wheel.
    // The two transformers, two terminal connections and eight-field span
    // retain ~81.38%, so 50 kW can deliver 44.86 kW across the two loads.
    assert_eq!(net.supply, 44);
    assert_eq!(net.loss, 6);
    assert_eq!(w.net_of(local, true), Some(net));
}
