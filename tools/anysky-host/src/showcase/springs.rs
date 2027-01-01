//! The dry glass works irrigate their own fields: a beam pump, a bed along
//! the last road and two fields that no water cart ever visits.
use super::{index, must, Command, Ground, Kind, Top, World, BASE, SIDE};
use libanysky::rules::springs::Vein;

/// Pump and fields stand side by side on this side of the road at `row`, the
/// stream runs behind them and round the corner to the rim.
pub(super) fn irrigate(w: &mut World, row: i32, out: i32) {
    // The side nearest to the road, and the row of the stream.
    let [wide, deep] = Kind::Acre.size(0);
    let near = |deep: i32| if out > 0 { row + 1 } else { row - deep };
    let bed = row + out * (deep + 1);
    for x in 4..SIDE - 16 {
        let end = x + 3 + 2 * wide;
        let shelf: Vec<[i32; 2]> = (x - 1..=end + 1).flat_map(|a| (1..=deep + 2).map(move |b| [a, row + out * b])).collect();
        let free = |w: &World, [a, b]: [i32; 2]| { let f = w.field(a, b); matches!(f.ground, Ground::Rock | Ground::Sky) && f.top == Top::Free && f.building == 0 && f.above == 0 };
        if !(0..3 + 2 * wide).all(|a| w.field(x + a, row).top.road()) || !shelf.iter().all(|p| free(w, *p)) {
            continue;
        }
        for [a, b] in shelf {
            w.fields[index(a, b)].ground = Ground::Rock;
        }
        let mut fields: Vec<[i32; 2]> = (4..=deep).map(|b| [x + 1, row + out * b]).collect();
        fields.extend((x + 1..=end).map(|a| [a, bed]));
        fields.extend((1..).map(|k| [end, bed + out * k]).take_while(|[a, b]| w.field(*a, *b).ground != Ground::Sky));
        for [a, b] in fields {
            let f = &mut w.fields[index(a, b)];
            (f.ground, f.level, f.dug) = (Ground::Water, BASE, true);
            w.springs.beds.insert(index(a, b) as u16);
        }
        w.springs.veins = vec![Vein { at: index(x + 1, near(3) + 1) as u16, gives: 60, found: true }];
        for (kind, x) in [(Kind::BeamPump, x), (Kind::Acre, x + 3), (Kind::Acre, x + 3 + wide)] {
            must(w, Command::Build { kind, x, y: near(kind.size(0)[1]), turn: if out > 0 { 2 } else { 0 } });
        }
        // The well was drilled long ago.
        w.digs.clear();
        return;
    }
    panic!("{:?}: no room for a spring at {row}", w.site);
}

/// Veins nobody has found yet, in the hills that grew around the town.
pub(super) fn hide(w: &mut World) {
    let known: Vec<Vein> = w.springs.veins.iter().copied().filter(|v| v.found).collect();
    w.springs.veins.clear();
    w.lay_veins();
    w.springs.veins.retain(|v| known.iter().all(|k| k.at != v.at));
    w.springs.veins.splice(0..0, known);
}
