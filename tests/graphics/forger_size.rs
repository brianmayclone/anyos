//! How large the land is drawn for a window.
#[path = "../../apps/forger/src/render/size.rs"]
mod size;
use size::{scaled, Detail};

fn rows(window: [u32; 2], slow: u8) -> u32 {
    scaled(window, Detail::Auto.part(window, window, slow))[1]
}

#[test]
fn a_large_screen_never_asks_for_all_its_points_by_itself() {
    for window in [[5120, 2880], [3840, 2160], [6016, 3384], [7680, 4320], [5120, 1440]] {
        let [w, h] = scaled(window, Detail::Auto.part(window, window, 0));
        assert!(w * h <= 2560 * 1440 * 9 / 8, "{window:?} {w}x{h}");
    }
    assert_eq!(rows([5120, 2880], 0), 1440);
}

#[test]
fn usual_windows_stay_complete() {
    for window in [[1280, 720], [1920, 1080], [2560, 1440], [2560, 1600]] {
        assert_eq!(scaled(window, Detail::Auto.part(window, window, 0)), window);
    }
}

#[test]
fn a_slow_card_gets_less_but_not_too_little() {
    assert_eq!([0, 1, 2, 9].map(|slow| rows([1920, 1080], slow)), [1080, 720, 540, 540]);
    assert_eq!([0, 1, 2, 9].map(|slow| rows([5120, 2880], slow)), [1440, 1152, 960, 960]);
    for h in 400..3000 {
        for slow in 0..6 {
            let now = rows([h * 16 / 9, h], slow);
            assert!(now >= (h / 2).min(720), "{h} {slow} {now}");
            assert!(rows([h * 16 / 9, h], slow + 1) <= now);
        }
    }
}

#[test]
fn a_choice_counts_however_slow_it_is() {
    for (detail, part) in Detail::ALL.into_iter().zip([None, Some((1, 1)), Some((3, 4)), Some((2, 3)), Some((1, 2))]) {
        if let Some(part) = part {
            assert_eq!([0, 4].map(|slow| detail.part([5120, 2880], [2560, 1440], slow)), [part; 2]);
        }
    }
    assert_eq!(Detail::named("67"), Some(Detail::TwoThirds));
    assert_eq!(Detail::named("99"), None);
}

#[test]
fn a_fine_screen_gets_what_its_menus_have() {
    for (window, canvas, high) in [([5120, 2880], [2560, 1440], 1440), ([3840, 2400], [1920, 1200], 1600), ([5120, 2880], [1706, 960], 1440), ([2880, 1800], [1440, 900], 1200)] {
        assert_eq!(scaled(window, Detail::Auto.part(window, canvas, 0))[1], high, "{window:?}");
    }
}
