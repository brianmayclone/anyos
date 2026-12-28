//! What a finger touches in Forger is what is drawn there.
#[path = "../../apps/forger/src/ui/place.rs"]
mod place;
mod inventory {
    pub const HOTBAR_SLOTS: usize = 9;
}
use place::{bar_width, lesson, slot, slot_at};

#[test]
fn the_whole_introduction_reacts() {
    for w in [500, 800, 1280] {
        for lines in 1..=5 {
            let p = lesson(w, lines);
            // The last row has the words that one is to tap.
            let last = 14 + 92 + lines as i32 * 18 - 1;
            assert!(p.contains(w / 2, 14) && p.contains(w / 2, last), "{w} with {lines} lines");
            assert!(!p.contains(w / 2, last + 1) && !p.contains(w / 2, 13));
            assert!(!p.contains(p.x - 1, 50) && !p.contains(p.x + p.w, 50));
        }
    }
}

#[test]
fn every_slot_is_found_where_it_is_drawn() {
    for (w, h) in [(500, 1000), (844, 390), (1921, 1080)] {
        for n in 0..inventory::HOTBAR_SLOTS {
            let s = slot(w, h, n);
            for (x, y) in [(s.x, s.y), (s.x + s.w - 1, s.y + s.h - 1), (s.x + 20, h - 1), (s.x, h - 64)] {
                assert_eq!(slot_at(w, h, x, y), Some(n), "{w}x{h}");
            }
            assert_eq!(slot_at(w, h, s.x, h - 65), None);
        }
        let left = slot(w, h, 0).x;
        assert_eq!(slot_at(w, h, left - 1, h - 20), None);
        assert_eq!(slot_at(w, h, left + bar_width(), h - 20), None);
    }
}
