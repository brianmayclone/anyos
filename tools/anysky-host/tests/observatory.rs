//! The instrument, its cards and the single course for the whole fleet.
use libanysky::rules::cards::{Sign, What};
use libanysky::rules::goods::COUNT;
use libanysky::rules::island::{Ground, SIDE};
use libanysky::rules::observatory::{self, UPGRADE, SELECT, PLAN};
use libanysky::rules::research::TOPICS;
use libanysky::rules::space::Mission;
use libanysky::rules::{save, Command, Kind, World};

fn tower() -> (World, u16) {
    let mut w = World::new(1);
    for f in &mut w.fields {
        if f.ground == Ground::Sky { f.ground = Ground::Rock; }
    }
    w.known = (1 << TOPICS.len()) - 1;
    w.anywhere = true;
    w.crowns = 1_000_000;
    w.stock = [100; COUNT];
    w.run(Command::Build { kind: Kind::Observatory, x: SIDE / 2 + 5, y: SIDE / 2 + 5, turn: 0 }).unwrap();
    let n = w.all().find(|(_, b)| b.kind == Kind::Observatory).unwrap().0;
    (w, n)
}

fn action(n: u16, action: u8) -> Command {
    Command::Telescope { building: n, action }
}

#[test]
fn paid_upgrades_survive_reload_and_catch_up() {
    let (mut w, n) = tower();
    assert_eq!(w.scope(n).level, 1);
    for level in 1..=3 {
        let (goods, delay) = observatory::upgrade(level).unwrap();
        w.stock = [100; COUNT];
        w.run(action(n, UPGRADE)).unwrap();
        let paid = w.stock;
        assert!(w.run(action(n, UPGRADE)).is_err());
        assert_eq!(w.stock, paid);
        for &(good, count) in goods {
            assert_eq!(paid[good as usize], 100 - i32::from(count));
        }
        w.advance(delay / 2);
        let mut loaded = save::read(&save::write(&mut w)).unwrap();
        loaded.catch_up(delay / 2);
        w.advance(delay / 2);
        assert_eq!(loaded.scope(n), w.scope(n));
        assert_eq!(w.scope(n).level, level + 1);
    }
    assert!(w.run(action(n, UPGRADE)).is_err());
    w.run(action(n, SELECT + 3)).unwrap();
    w.run(action(n, PLAN)).unwrap();
    assert_eq!(w.scope(n).target, 3);
    assert!(!w.planner_online());
    let bytes = observatory::encode(&w.observatory);
    assert_eq!(observatory::decode(&bytes).as_ref(), Some(&w.observatory));
    assert!(observatory::decode(&bytes[..bytes.len()-1]).is_none());
}

#[test]
fn forecast_and_card_have_distinct_thresholds() {
    let (mut w, n) = tower();
    let sign = Sign { what: What::Warning, above: true, level: 0 };
    let (start, _, _) = w.next_storm().unwrap();
    w.now = start - 150_000;
    assert_eq!(w.storm_warning(), 90_000);
    assert!(!w.holds(sign));
    w.flown[Mission::Satellite as usize] = 1;
    assert_eq!(w.storm_warning(), 600_000);
    assert!(w.holds(sign));
    assert!(!w.holds(Sign { what: What::Storm, ..sign }));
    assert!(w.run(action(n, SELECT + 1)).is_err());
}

#[test]
fn manual_lock_and_demolition_reset_only_the_tower() {
    let (mut w,n) = tower();
    w.run(action(n, observatory::MANUAL)).unwrap();
    assert!(!w.scope(n).enabled);
    assert!(!w.tracking(n));
    let b=w.building(n).unwrap();
    let (x,y)=(b.x,b.y);
    w.run(Command::Clear { x, y }).unwrap();
    assert_eq!(w.scope(n), Default::default());
    assert!(!w.tracking(n));
}
