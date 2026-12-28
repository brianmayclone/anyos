//! The bag with supplies and recipes, in pictures of every size.
#[path = "../../apps/forger/src/ui/table.rs"]
mod table;
#[path = "../../apps/forger/src/ui/grip.rs"]
mod grip;
use grip::Grip;
use table::{back, roll, Table};

const TABS: i32 = 408;

/// There is one place where the rows stand, so the tests take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Cells somebody can reach by rolling through the whole page.
fn reached(w: i32, h: i32, recipes: bool, supplies: usize, count: usize, wish: [i32; 2]) -> Vec<bool> {
    let mut seen = vec![false; count];
    back();
    for _ in 0..=count {
        let t = Table::new(w, h, recipes, supplies, TABS, wish);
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
            let t = Table::new(w, h, false, supplies, TABS, [0, 0]);
            assert!(t.y >= 0 && t.y + t.high <= h - 58 && t.x >= 0 && t.x + t.wide <= w, "{w}x{h} with {supplies}");
            assert!(reached(w, h, false, supplies, supplies, [0, 0]).iter().all(|s| *s), "{w}x{h}");
            assert!(reached(w, h, true, supplies, 90, [0, 0]).iter().all(|s| *s), "{w}x{h}");
        }
    }
}

#[test]
fn a_bar_tells_if_there_is_more() {
    let _turn = TURN.lock();
    back();
    let small = Table::new(640, 480, false, 122, TABS, [0, 0]);
    let (_, top, long) = small.bar(122).unwrap();
    assert!(top >= small.y && top + long <= small.y + small.high);
    assert_eq!(Table::new(1600, 900, false, 122, TABS, [0, 0]).bar(122), None);
    // Wide enough: no need to roll although the picture is low.
    assert_eq!(Table::new(1000, 700, false, 134, TABS, [0, 0]).bar(134), None);
}

#[test]
fn any_size_keeps_inside_of_the_picture_and_reaches_everything() {
    let _turn = TURN.lock();
    for (w, h) in [(640, 480), (1280, 720), (3840, 2160)] {
        for wish in [[1, 1], [500, 300], [777, 0], [0, 333], [1100, 640], [9999, 9999]] {
            let t = Table::new(w, h, false, 160, TABS, wish);
            assert!(t.x >= 0 && t.x + t.wide <= w && t.y >= 0 && t.y + t.high <= h - 58, "{w}x{h} {wish:?}");
            assert!(reached(w, h, false, 160, 160, wish).iter().all(|s| *s), "{w}x{h} {wish:?}");
            assert!(reached(w, h, true, 160, 90, wish).iter().all(|s| *s), "{w}x{h} {wish:?}");
        }
    }
    let t = Table::new(1280, 720, false, 160, TABS, [700, 400]);
    assert_eq!((t.wide, t.high), (700, 400));
}

#[test]
fn the_edge_stays_below_the_hand() {
    let new = |wish| Table::new(1280, 720, false, 160, TABS, wish);
    let t = new([700, 400]);
    let corner = [t.x + t.wide - 3, t.y + t.high - 3];
    assert_eq!(t.edge(corner[0], corner[1]), Some([1, 1]));
    assert_eq!(t.edge(t.x, t.y + 200), Some([-1, 0]));
    assert_eq!(t.edge(t.x + 300, t.y + t.high + 2), Some([0, 1]));
    assert_eq!((t.edge(t.x + 300, t.y + 200), t.edge(t.x - 9, t.y + 200)), (None, None));
    let grip = Grip::new([1, 1], corner, [t.wide, t.high], [700, 400]);
    let pulled = new(grip.pull([corner[0] + 60, corner[1] + 40]));
    assert!((pulled.x + pulled.wide - 3 - corner[0] - 60).abs() <= 1);
    assert!((pulled.y + pulled.high - 3 - corner[1] - 40).abs() <= 1);
}

#[test]
fn only_what_is_pulled_changes() {
    let grip = Grip::new([-1, 0], [100, 100], [776, 500], [0, 0]);
    // A click alone leaves the choice to the game.
    assert_eq!(grip.pull([100, 100]), [0, 0]);
    assert_eq!(grip.pull([90, 180]), [796, 500]);
    let grip = Grip::new([0, 1], [100, 100], [616, 500], [1400, 500]);
    // Chosen on a larger picture, and still there when it is large again.
    assert_eq!(grip.pull([90, 110]), [1400, 520]);
}
