//! A road to the workings on three western headlands. Carts take the short
//! crossing; repair crews can also follow the service road around the ridge.

use super::must;
use libanysky::rules::island::{index, Ground};
use libanysky::rules::land::{corner, BASE};
use libanysky::rules::links::Span;
use libanysky::rules::sites::Site;
use libanysky::rules::{Command, Kind, World};

pub(super) fn build(w: &mut World) {
    let span = match w.site {
        Site::Storm => Span::Tunnel,
        Site::Wreck => Span::Viaduct,
        Site::Archive => Span::Lift,
        _ => return,
    };
    // The westbound road runs out of island at this point. Leave the rock
    // next to existing buildings alone, including the air behind a catcher.
    let y = 34;
    // Boarding the lift takes time. The service road skirts the whole
    // hillside so that carts still gain time by taking the lift.
    let bypass = y + if span == Span::Lift { 6 } else { 4 };
    let shore = (0..32).find(|&x| w.field(x, y).top.road()).expect("westbound road");
    let coast = (0..=shore).find(|&x| (y - 3..=bypass + 1).any(|j| w.field(x, j).ground != Ground::Sky)).unwrap();
    let east = coast - 1;
    let west = east - 6;
    assert!(west >= 3, "{:?}: no room for the headland", w.site);
    for x in west - 2..=shore {
        for j in y - 2..=bypass {
            let landing = x <= west + 1 && j <= y + 2;
            let span_bed = x <= east && (j == y || j == y + 1) && span != Span::Viaduct;
            let service = (x == west || x == east || j >= bypass - 1) && x <= east && j >= y;
            let approach = j == y && x >= east;
            if landing || span_bed || service || approach {
                let f = &mut w.fields[index(x, j)];
                if f.ground == Ground::Sky {
                    f.ground = Ground::Rock;
                    f.level = BASE;
                }
            }
        }
    }
    for x in west - 2..=east {
        for j in y - 2..=bypass + 1 {
            let rise = match span {
                Span::Lift => (east - x).min(4),
                Span::Tunnel if (east - 4..=east - 2).contains(&x) && (y..=y + 1).contains(&j) => 3,
                _ => 0,
            };
            w.land[corner(x, j)] = BASE + rise as u8;
        }
    }
    let road = |w: &mut World, x, y| {
        if !w.field(x, y).top.road() {
            must(w, Command::Road { x, y });
        }
    };
    for x in east..shore { road(w, x, y); }
    for j in y..=bypass {
        road(w, west, j);
        road(w, east, j);
    }
    for x in west..=east { road(w, x, bypass); }
    road(w, west - 1, y);
    must(w, Command::Span { span, from: [east, y], to: [west, y] });
    // A house overlooking the archive, salvage baskets on the wreck and
    // storm isles. The doorstep opens onto the upper/western landing.
    let kind = if w.site == Site::Archive { Kind::House } else { Kind::Catcher };
    must(w, Command::Build { kind, x: west - 1, y: y - 2, turn: 0 });
}
