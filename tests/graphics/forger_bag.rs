//! The bag with supplies and recipes, in pictures of every size.
#[path = "../../apps/forger/src/ui/table.rs"]
mod table;
use table::{back, roll, Table};

const TABS: i32 = 408;

/// There is one place where the rows stand, so the tests take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Cells somebody can reach by rolling through the whole page.
fn reached(w: i32, h: i32, recipes: bool, supplies: usize, count: usize) -> Vec<bool> {
    let mut seen = vec![false; count];
    back();
    for _ in 0..=count {
        let t = Table::new(w, h, recipes, supplies, TABS);
        let first = t.first(count);
        for (i, seen) in seen.iter_mut().enumerate() {
            let Some((x, y)) = t.place(i, first) else { continue };
            // Inside of the panel, above the bar with the slots, and a click
            // finds what is drawn there.
            assert!(x >= t.x && x + 58 <= t.x + t.wide && y + 35 <= t.y + t.high, "{w}x{h}");
            assert_eq!(t.at(x + 5, y + 5, count), Some(i), "{w}x{h}");
            *seen = true;
        }
        roll(1);
    }
    back();
    seen
}

#[test]
fn everything_is_reached_and_nothing_covers_the_slots() {
    let _turn = TURN.lock();
    for (w, h) in [(640, 480), (1000, 700), (1022, 640), (1280, 720), (1600, 900), (3840, 2160)] {
        for supplies in [122, 160, 300] {
            let t = Table::new(w, h, false, supplies, TABS);
            assert!(t.y >= 0 && t.y + t.high <= h - 58 && t.x >= 0 && t.x + t.wide <= w, "{w}x{h} with {supplies}");
            assert!(reached(w, h, false, supplies, supplies).iter().all(|s| *s), "{w}x{h}");
            assert!(reached(w, h, true, supplies, 90).iter().all(|s| *s), "{w}x{h}");
        }
    }
}

#[test]
fn a_bar_tells_if_there_is_more() {
    let _turn = TURN.lock();
    back();
    let small = Table::new(640, 480, false, 122, TABS);
    let (_, top, long) = small.bar(122).unwrap();
    assert!(top >= small.y && top + long <= small.y + small.high);
    assert_eq!(Table::new(1600, 900, false, 122, TABS).bar(122), None);
    // Wide enough: no need to roll although the picture is low.
    assert_eq!(Table::new(1000, 700, false, 134, TABS).bar(134), None);
}
