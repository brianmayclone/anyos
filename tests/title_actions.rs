//! rustc --edition 2021 --test tests/title_actions.rs
extern crate alloc;
#[path = "../libs/libcompositor/src/title_actions.rs"]
mod actions;
#[path = "../system/compositor/compositor/src/desktop/title_layout.rs"]
mod layout;

use actions::{valid, ActionPage, TitleAction as Action, MAX_ACTIONS};
use layout::Strip;

#[test]
fn narrow_captions_measure_few_prefixes_and_keep_utf8_intact() {
    for text in ["", "🖥", "Änderungen – 仮想マシン 🖥", &"x".repeat(256)] {
        for width in 0..=text.len() {
            let mut calls = 0;
            let end = layout::fitting_prefix(text, |s| {
                calls += 1;
                s.len() <= width
            });
            assert_eq!(end, text.floor_char_boundary(width));
            assert!(calls <= 9);
        }
    }
}

#[test]
fn commands_are_distinct_and_cannot_name_an_external_file() {
    let a = Action::new(1, "chevron-left", "Back");
    assert!(valid(&[]));
    assert!(valid(&[a, Action::new(2, "cpu", "Test").enabled(false)]));
    assert!(!valid(&[a, a]));
    assert!(!valid(&[Action::new(0, "plus", "Add")]));
    for icon in ["", "/tmp/file", "../file", "my icon", &"x".repeat(41)] {
        assert!(!valid(&[Action::new(1, icon, "Hint")]));
    }
    let many: Vec<_> = (1..=MAX_ACTIONS + 1)
        .map(|i| Action::new(i as u32, "plus", ""))
        .collect();
    assert!(valid(&many[..MAX_ACTIONS]));
    assert!(!valid(&many));
}

#[test]
fn snapshots_are_bounded_and_stale_events_expire() {
    assert!(size_of::<ActionPage>() <= 4096);
    // The kernel zeroes the whole page. All members are atomic integers.
    let p: ActionPage = unsafe { core::mem::zeroed() };
    assert!(p.snapshot(0).is_none());
    let a = Action::new(7, "plus", &format!("{}☃", "a".repeat(79))).enabled(false);
    assert_eq!(a.hint().len(), 79);
    p.publish(1, &[a]);
    let first = p.snapshot(1).unwrap();
    assert_eq!(first[0].id, 7);
    assert!(!first[0].is_enabled());
    p.publish(2, &[]);
    assert!(p.snapshot(1).is_none());
    assert!(p.snapshot(2).unwrap().is_empty());
    p.publish(3, &[a, a]);
    assert!(p.snapshot(3).is_none());
    p.publish(4, &[a; MAX_ACTIONS + 1]);
    assert!(p.snapshot(4).is_none());
}

#[test]
fn commands_and_caption_share_the_same_reserved_bounds() {
    for dpi in [100, 125, 150, 175, 200, 300] {
        let scale = |n: i32| (n * dpi + 50) / 100;
        for monitor_count in 0..=8 {
            let width = scale(554);
            let start = scale(106);
            let end = width - scale(8) - monitor_count * scale(32);
            let bar = Strip::new(start, end, scale(32), 4);
            assert!(bar.left >= start + scale(32));
            assert_eq!(bar.hit(bar.left - 1), None);
            assert_eq!(bar.hit(end), None);
            for i in bar.first..4 {
                let x = bar.left + (i - bar.first) as i32 * bar.step;
                assert_eq!(bar.hit(x), Some(i));
                assert_eq!(bar.hit(x + bar.step - 1), Some(i));
            }
            let gap = scale(8);
            for text in [scale(10), bar.left - gap - start] {
                let x = bar.caption_x(start, width, text, gap);
                assert!(x >= start && x + text <= bar.left - gap);
            }
        }
    }
}

#[test]
fn narrow_windows_leave_a_drag_handle_and_keep_trailing_actions() {
    let narrow = Strip::new(100, 196, 32, 4);
    assert_eq!(narrow.hit(131), None);
    assert_eq!(narrow.hit(132), Some(2));
    assert_eq!(narrow.hit(195), Some(3));
    for end in [-80, 0, 100, 163] {
        let bar = Strip::new(100, end, 32, 4);
        assert_eq!(bar.first, 4);
        assert_eq!(bar.hit(end - 1), None);
    }
}
