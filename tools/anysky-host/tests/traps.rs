//! Places from which there must be a way back.

use libanysky::rules::goods;
use libanysky::rules::island::{index, Ground, SIDE};
use libanysky::rules::kinds::Kind;
use libanysky::rules::research::TOPICS;
use libanysky::rules::{Command, Refused, World};

/// Lifters without steam carry nothing. What brings the steam back may still
/// be built, everything else has to wait.
#[test]
fn cold_lifters_can_be_warmed_again() {
    let mut w = World::plain(1);
    w.known = (1 << TOPICS.len()) - 1;
    for x in 1..SIDE - 1 {
        for y in 1..SIDE - 1 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    let fill = |w: &mut World| (w.crowns, w.stock) = (1_000_000, [400; goods::COUNT]);
    // The first free place, wherever it is.
    let build = |w: &mut World, kind: Kind| {
        fill(w);
        let mut last = Err(Refused::Taken);
        for i in 0..SIDE * SIDE {
            last = w.run(Command::Build { kind, x: i % SIDE, y: i / SIDE, turn: 0 });
            if matches!(last, Ok(()) | Err(Refused::Weight)) {
                break;
            }
        }
        last
    };
    // Two lifters that never had a fire below them, and smiths until it is full.
    build(&mut w, Kind::Lifter).unwrap();
    build(&mut w, Kind::Lifter).unwrap();
    let full = (0..60).find_map(|_| build(&mut w, Kind::Smith).err());
    assert_eq!(full, Some(Refused::Weight));
    assert_eq!(build(&mut w, Kind::Boiler), Ok(()));
    let (tons, most) = (w.weight().0, w.may_carry(Kind::Boiler));
    assert!(tons <= most);
}
