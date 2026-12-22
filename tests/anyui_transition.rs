extern crate alloc;
#[path = "../libs/libanyui/src/transition.rs"]
mod transition;
use transition::*;

const W: u32 = 6;
fn page(base: u32) -> Vec<u32> { (0..W * 4).map(|i| base + i).collect() }
fn frame(kind: u32, position: u32) -> Vec<u32> {
    let (old, new) = (page(100), page(500));
    let t = Transition::capture(&old, W, (1, 1, 4, 2), kind, 300).unwrap();
    let mut out = new.clone();
    t.compose(&new, &mut out, W, position);
    out
}

#[test]
fn slides_between_the_pages_inside_the_area_only() {
    assert_eq!(frame(FORWARD, 128)[6..12], [506, 109, 110, 507, 508, 511]);
    assert_eq!(frame(BACK, 128)[6..12], [506, 509, 510, 107, 108, 511]);
    for kind in [FADE, FORWARD, BACK] {
        assert_eq!(frame(kind, 256), page(500));
        let first = frame(kind, 0);
        assert_eq!(first[7..11], page(100)[7..11]);
        assert_eq!((&first[..7], &first[17..]), (&page(500)[..7], &page(500)[17..]));
    }
}
#[test]
fn fade_mixes_every_channel() {
    let t = Transition::capture(&[0xFF00_0000], 1, (0, 0, 1, 1), FADE, 300).unwrap();
    let mut out = [0];
    t.compose(&[0xFFFF_8040], &mut out, 1, 128);
    assert_eq!(out[0], 0xFF7F_4020);
}
#[test]
fn time_starts_with_the_first_frame_and_only_moves_on() {
    let mut t = Transition::capture(&page(0), W, (0, 0, W, 4), FADE, 300).unwrap();
    let start = u32::MAX - 100;
    let steps: Vec<u32> = (0..=20).map(|i| t.position(start.wrapping_add(i * 15))).collect();
    assert_eq!((steps[0], steps[20]), (0, 256));
    assert!(steps.windows(2).all(|p| p[0] <= p[1]));
    assert!(steps[10] > 200);
}
#[test]
fn refuses_areas_outside_the_window() {
    for area in [(-1, 0, 2, 2), (3, 0, 4, 1), (0, 3, 1, 2), (0, 0, 0, 1)] {
        assert!(Transition::capture(&page(0), W, area, FADE, 300).is_none());
    }
    assert!(Transition::capture(&page(0), W, (0, 0, 1, 1), 3, 300).is_none());
}
