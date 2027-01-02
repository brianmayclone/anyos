//! The dry glass works irrigate their own fields: a beam pump, a bed along
//! the last road and two fields that no water cart ever visits.
use super::ground::lot;
use super::{index, must, Command, Ground, Kind, Top, World, BASE, SIDE};
use libanysky::rules::springs::Vein;

/// The pump stands south of the road at `row`, its two fields west of it. The
/// stream runs behind them through the level valley to the western rim, and
/// roads cross it on bridges.
pub(super) fn irrigate(w: &mut World, row: i32) {
    let [wide, deep] = Kind::Acre.size(0);
    let bed = row + deep + 1;
    let free = |w: &World, [a, b]: [i32; 2]| { let f = w.field(a, b); f.ground == Ground::Rock && f.level == BASE && f.building == 0 && f.top == Top::Free && f.above == 0 };
    for x in (4 + 2 * wide..SIDE - 20).rev() {
        // A lot at the road, with room for the stream behind it.
        let room = |w: &World, x: i32, wide: i32| (x..x + wide).all(|a| w.field(a, row).top.road() && (row + 1..=bed).all(|b| free(w, [a, b])));
        let stream: Vec<[i32; 2]> = (0..=x + 1).rev().map(|a| [a, bed]).take_while(|[a, b]| w.field(*a, *b).ground != Ground::Sky).collect();
        if !room(w, x, 3) || !stream.iter().all(|p| free(w, *p) || w.field(p[0], p[1]).top.road()) {
            continue;
        }
        let mut acres: Vec<i32> = Vec::new();
        for a in (4..=x - wide).rev() {
            if acres.len() < 2 && acres.last().is_none_or(|last| a + wide <= *last) && room(w, a, wide) && (a..a + wide).all(|x| !lot(w.site, x, row + 1)) { acres.push(a); }
        }
        if acres.len() < 2 { continue; }
        let mut fields: Vec<[i32; 2]> = (4..=deep).map(|b| [x + 1, row + b]).collect();
        fields.extend(stream);
        for [a, b] in fields {
            let f = &mut w.fields[index(a, b)];
            (f.ground, f.level, f.dug) = (Ground::Water, BASE, true);
            w.springs.beds.insert(index(a, b) as u16);
        }
        w.springs.veins = vec![Vein { at: index(x + 1, row + 2) as u16, gives: 60, found: true }];
        for (kind, x) in [(Kind::BeamPump, x), (Kind::Acre, acres[0]), (Kind::Acre, acres[1])] {
            must(w, Command::Build { kind, x, y: row + 1, turn: 2 });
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
