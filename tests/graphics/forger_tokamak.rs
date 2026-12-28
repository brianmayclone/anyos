//! The rules of the Tokamak alone.
#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;

use tokamak::*;

const GOOD: Build = Build { vessel: 1.0, coils: 1.0, cooling: 1.0, heaters: 1000.0, flow: 1.0, turbines: 16000.0 };

fn run(r: &mut Ring, wish: &Wish, build: &Build, seconds: u32) -> (Yield, Vec<Event>) {
    let (mut events, mut wish) = (Vec::new(), *wish);
    let mut last = Yield::default();
    for _ in 0..seconds * 20 {
        last = r.step(&mut wish, build, 0.05);
        events.extend(last.event);
    }
    (last, events)
}

fn cold(fuel: f32) -> Ring {
    let mut r = Ring::new();
    let mut seconds = 0;
    while r.cold >= CARRIES - 2.0 {
        run(&mut r, &Wish::default(), &GOOD, 1);
        seconds += 1;
        assert!(seconds < 400, "{r:?}");
    }
    println!("cold after {seconds} s");
    assert!(seconds > 60);
    r.fuel = fuel;
    r
}

fn burning() -> Ring {
    let mut r = cold(1.0);
    let field = Wish { field: 1.0, ..Wish::default() };
    run(&mut r, &field, &GOOD, 40);
    let mut seconds = 0;
    while !r.lit() {
        let (_, events) = run(&mut r, &Wish { gas: 0.8, heating: 1.0, ..field }, &GOOD, 1);
        assert!(events.iter().all(|e| *e == Event::Lights), "{r:?}");
        seconds += 1;
        assert!(seconds < 60, "{r:?}");
    }
    println!("lights after {seconds} s");
    r
}

const CALM: Wish = Wish { field: 1.0, gas: 0.8, heating: 0.0 };

#[test]
fn it_lights_and_then_burns_by_itself() {
    let mut r = burning();
    let (y, events) = run(&mut r, &CALM, &GOOD, 300);
    println!("{r:?} {y:?}");
    assert!(events.is_empty() && r.lit() && y.power > 2500.0 && y.strain < 0.95, "{y:?}");
    assert!(r.wear == 0.0 && r.fuel > 0.9);
}

#[test]
fn it_needs_everything_at_once() {
    let on = Wish { field: 1.0, gas: 0.8, heating: 1.0 };
    for (name, build) in [
        ("a gap in the ring", Build { vessel: 0.94, ..GOOD }),
        ("a coil too few", Build { coils: 0.9, ..GOOD }),
        ("half the coolers", Build { cooling: 0.25, ..GOOD }),
        ("no heaters", Build { heaters: 0.0, ..GOOD }),
        ("too few heaters", Build { heaters: 250.0, ..GOOD }),
    ] {
        let mut r = Ring::new();
        r.fuel = 1.0;
        run(&mut r, &CALM, &build, 400);
        let (y, _) = run(&mut r, &on, &build, 200);
        assert!(!r.lit() && y.power < 600.0, "{name}: {r:?} {y:?}");
    }
    let mut empty = cold(0.0);
    run(&mut empty, &on, &GOOD, 100);
    assert_eq!(empty.gas, 0.0);
}

#[test]
fn too_much_gas_breaks_it_off_but_never_melts_it() {
    let mut r = burning();
    let (_, events) = run(&mut r, &Wish { gas: 1.0, ..CALM }, &GOOD, 60);
    assert_eq!(events.first(), Some(&Event::BreaksOff));
    assert!(r.wear > 0.1 && r.wear < 0.5 && !r.lit(), "{r:?}");
    // A weak field lets it get cold, and it goes out without harm.
    let mut r = burning();
    let (_, events) = run(&mut r, &Wish { field: 0.6, ..CALM }, &GOOD, 60);
    assert!(events.is_empty() && !r.lit() && r.wear == 0.0, "{events:?} {r:?}");
}

#[test]
fn heating_on_after_it_burns_is_too_much() {
    let mut r = burning();
    let (_, events) = run(&mut r, &Wish { heating: 1.0, ..CALM }, &GOOD, 90);
    assert_eq!(events, [Event::BreaksOff], "{r:?}");
}

#[test]
fn warm_coils_lose_their_current_after_some_grace() {
    let mut r = burning();
    let dark = Build { cooling: 0.0, ..GOOD };
    let (y, events) = run(&mut r, &CALM, &dark, 15);
    assert!(events.is_empty() && y.power > 2000.0, "{r:?}");
    let (y, events) = run(&mut r, &CALM, &dark, 60);
    assert!(events[0] == Event::BreaksOff || events[0] == Event::Quench, "{events:?}");
    assert!(y.power == 0.0 && r.cold > 60.0, "{r:?}");
}

#[test]
fn without_water_the_wall_wears_out() {
    let mut r = burning();
    let (_, events) = run(&mut r, &CALM, &Build { flow: 0.0, ..GOOD }, 120);
    assert!(events.contains(&Event::Cracks), "{r:?} {events:?}");
}

#[test]
fn a_long_step_is_like_many_short_ones() {
    let (mut a, mut b) = (burning(), burning());
    (0..200).for_each(|_| {
        a.step(&mut CALM.clone(), &GOOD, 0.05);
    });
    b.step(&mut CALM.clone(), &GOOD, 10.0);
    assert!((a.heat - b.heat).abs() < 2.0 && (a.fuel - b.fuel).abs() < 0.001, "{a:?} {b:?}");
}
