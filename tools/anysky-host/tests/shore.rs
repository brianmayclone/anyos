//! The rim: however much is built around an isle, its streams still fall into
//! the sky and its docks can still be reached.

use libanysky::rules::island::{index, Ground, PIECE, SIDE};
use libanysky::rules::research::TOPICS;
use libanysky::rules::sites::Site;
use libanysky::rules::{goods, Command, Kind, Refused, World};

fn rich(w: &mut World) {
    (w.crowns, w.stock, w.known) = (1_000_000, [500; goods::COUNT], (1 << TOPICS.len()) - 1);
}
fn pieces() -> impl Iterator<Item = [i32; 2]> {
    (0..SIDE / PIECE).flat_map(|y| (0..SIDE / PIECE).map(move |x| [x * PIECE, y * PIECE]))
}
/// Lay all platforms that the ground allows, as if nothing weighed anything.
/// Returns how many fields that were.
fn surround(w: &mut World) -> usize {
    let mut laid = 0;
    loop {
        let before = laid;
        for [x, y] in pieces() {
            if !matches!(w.can_lay_platform(x, y), Ok(()) | Err(Refused::Weight)) {
                continue;
            }
            let level = w.deck_level(x, y);
            for (a, b) in (x..x + PIECE).flat_map(|a| (y..y + PIECE).map(move |b| (a, b))) {
                let f = &mut w.fields[index(a, b)];
                if f.ground == Ground::Sky {
                    (f.ground, f.level) = (Ground::Deck, level);
                    laid += 1;
                }
            }
        }
        if laid == before {
            return laid;
        }
    }
}
fn open(w: &World, kind: Kind) -> bool {
    w.all().filter(|(_, b)| b.kind == kind).all(|(_, b)| b.around().any(|([x, y], _)| w.field(x, y).ground == Ground::Sky))
}

#[test]
fn nobody_walls_in_streams_and_docks() {
    let (mut wet, mut docks) = (0, 0);
    for site in [Site::Home, Site::Spring, Site::Glass, Site::Storm, Site::Growth] {
        for seed in 1..=100 {
            let mut w = World::wild(site, seed);
            rich(&mut w);
            if site == Site::Home {
                let spot = (0..SIDE * SIDE).find(|i| w.run(Command::Build { kind: Kind::Dock, x: i % SIDE, y: i / SIDE, turn: 0 }).is_ok());
                assert!(spot.is_some(), "no place for a dock on {seed}");
            }
            wet += usize::from(!w.drains().is_empty());
            docks += w.all().filter(|(_, b)| b.kind == Kind::Dock).count();
            let laid = surround(&mut w);
            assert!(laid > 1000, "{site:?} {seed}: only {laid} fields");
            assert!(w.drains().iter().all(|d| d.1.is_some()), "{site:?} {seed}: a stream without a way out");
            assert!(open(&w, Kind::Dock), "{site:?} {seed}: a dock without sky");
        }
    }
    assert!(wet >= 100 && docks >= 500, "{wet} isles with streams, {docks} docks");
}

/// The smallest case of both, with the reason the player reads.
#[test]
fn the_reason_is_told_and_nothing_is_paid() {
    let mut w = World::plain(1);
    rich(&mut w);
    w.fields.iter_mut().for_each(|f| f.ground = Ground::Sky);
    for (x, y) in (24..32).flat_map(|x| (24..28).map(move |y| (x, y))) {
        w.fields[index(x, y)].ground = Ground::Rock;
    }
    for x in 24..32 {
        w.fields[index(x, 27)].ground = Ground::Water;
    }
    let lay = |w: &mut World, x, y| w.run(Command::Platform { x, y });
    // Below the whole stream, then its two ends: one of them stays open.
    lay(&mut w, 24, 28).unwrap();
    lay(&mut w, 28, 28).unwrap();
    lay(&mut w, 32, 24).unwrap();
    let before = (w.crowns, w.stock);
    assert_eq!(lay(&mut w, 20, 24), Err(Refused::Falls));
    assert_eq!((w.crowns, w.stock), before);
    assert_eq!(w.field(23, 27).ground, Ground::Sky);
}
