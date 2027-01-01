//! Steam from the flanges of the pipes.

#[allow(dead_code)]
#[path = "../src/demo.rs"]
mod demo;

use libanysky::rules::island::PIPE;
use libanysky::rules::Kind;
use libanysky::view::leaks::leaks;

#[test]
fn a_few_flanges_leak_and_never_for_long() {
    let w = demo::town();
    let counts: Vec<usize> = (0..600).map(|s| leaks(&w, s as f32).len()).collect();
    let pipes = w.fields.iter().filter(|f| f.above & PIPE != 0).count();
    println!("{pipes} fields of pipe, at most {} leaks, {} in the middle", counts.iter().max().unwrap(), counts.iter().sum::<usize>() / counts.len());
    assert!(counts.iter().any(|n| *n > 0));
    assert!(counts.iter().all(|n| *n * 12 < pipes));
    for l in (0..600).flat_map(|s| leaks(&w, s as f32)) {
        assert!(l.since >= 0.0 && l.since < 8.0);
        let f = w.field(l.at[0] as i32, l.at[2] as i32);
        assert!(f.above & PIPE != 0, "nothing at {:?}", l.at);
    }
}

#[test]
fn cold_pipes_do_not_leak() {
    let mut w = demo::town();
    let fires: Vec<[i32; 2]> = w.all().filter(|(_, b)| matches!(b.kind, Kind::Boiler | Kind::ElectricBoiler | Kind::SteamTank | Kind::Computer)).map(|(_, b)| [b.x, b.y]).collect();
    assert!(!fires.is_empty());
    for [x, y] in fires {
        w.run(libanysky::rules::Command::Clear { x, y }).unwrap();
    }
    assert!((0..600).all(|s| leaks(&w, s as f32).is_empty()));
}
