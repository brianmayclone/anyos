extern crate alloc;
#[path = "../../apps/surf/src/image_priority.rs"]
mod image_priority;
use image_priority::Viewport;

fn rank(hint: i32, bounds: Option<(i32, i32, i32, i32)>, y: i32, height: i32) -> i32 {
    Viewport {
        y,
        width: 900,
        height,
    }
    .rank(hint, bounds)
}

#[test]
fn large_visible_photo_beats_icon_strip_and_clipped_wide_image() {
    let viewport = Viewport {
        y: 12000,
        width: 900,
        height: 500,
    };
    let mut queue: Vec<_> = (0..75).map(|i| (24 * i, 12000, 24, 24)).collect();
    queue.push((-254, 12020, 255, 800));
    let photo = (20, 12100, 640, 180);
    queue.push(photo);
    let mut best = image_priority::take_best(&mut queue, 1, |bounds| {
        Some(viewport.rank(if *bounds == photo { -5000 } else { 8000 }, Some(*bounds)))
    });
    assert_eq!(best.next(), Some(photo));
}

#[test]
fn prefetch_and_reserved_slots_respect_viewport_edges() {
    let viewport = Viewport {
        y: 12000,
        width: 900,
        height: 500,
    };
    for outside in [
        (900, 12000, 1, 1),
        (-10, 12000, 10, 1),
        (10, 11499, 1, 1),
        (10, 14000, 1, 1),
        (i32::MAX, 12000, i32::MAX, 10),
    ] {
        assert!(!viewport.contains(outside, false));
    }
    for near in [(10, 11500, 1, 1), (10, 12500, 1, 1), (10, 13999, 1, 1)] {
        assert!(viewport.contains(near, false));
        assert!(!viewport.contains(near, true));
    }
    assert!(viewport.contains((899, 12499, i32::MAX, i32::MAX), true));
    assert!(viewport.contains((-10, 11999, 11, 2), true));
    assert_eq!(viewport.rank(0, Some((900, 12000, 500, 500))), 0);
}

#[test]
fn visible_lazy_beats_offscreen_eager() {
    let scroll = 97_000;
    let visible = rank(-5000, Some((8, 96_999, 300, 75)), scroll, 500);
    let next = rank(8000, Some((0, 97_500, 300, 250)), scroll, 500);
    let distant = rank(8000, Some((0, 0, 300, 250)), scroll, 500);
    assert!(visible > next && next > distant);
    assert!(visible > rank(8000, None, scroll, 500));
}

#[test]
fn near_rows_win_even_at_the_end_of_a_long_document() {
    let near = rank(-5000, Some((0, 1400, 320, 100)), 1000, 400);
    let further = rank(8000, Some((0, 2200, 320, 100)), 1000, 400);
    assert!(near > further);
    assert!(further > rank(8000, None, 1000, 400));
    assert!(rank(0, Some((5, 1200, 20, 0)), 1000, 400) > near);
    assert!(rank(0, Some((0, i32::MAX, 0, 50)), 0, 400) < near);
}

#[test]
fn script_and_font_completions_never_block_first_visible_images() {
    use image_priority::backlog_full;
    let mut queue = vec![
        "font", "script", "script", "script", "module", "font", "font", "font",
    ];
    let full =
        |queue: &[&str]| backlog_full(queue, 8, |item| *item == "image" || *item == "iframe");
    assert!(!full(&queue));
    queue.extend(["image"; 7]);
    assert!(!full(&queue));
    queue.push("iframe");
    assert!(full(&queue));
}

#[test]
fn batches_match_stable_sort_without_reordering_the_rest() {
    for size in [0, 1, 4, 17, 256, 4096] {
        for count in [0, 1, 6, 8, 24] {
            let mut queue: Vec<usize> = (0..size).collect();
            let score = |i: &usize| (*i % 5 != 0).then_some((i * 13 % 19) as i32 - 7);
            let mut expected = queue.clone();
            expected.retain(|i| score(i).is_some());
            expected.sort_by_key(|i| core::cmp::Reverse(score(i)));
            expected.truncate(count);
            let remaining: Vec<_> = (0..size).filter(|i| !expected.contains(i)).collect();
            let batch: Vec<_> = image_priority::take_best(&mut queue, count, score).collect();
            assert_eq!(batch, expected);
            assert_eq!(queue, remaining);
        }
    }
}

#[test]
fn prelayout_fetch_respects_author_hints_and_budget() {
    use image_priority::early_candidate;
    let mut remaining = 2;
    assert!(!early_candidate("Lazy", "high", &mut remaining));
    assert!(!early_candidate("eager", "low", &mut remaining));
    assert!(early_candidate("", "", &mut remaining));
    assert!(early_candidate("", "HIGH", &mut remaining));
    assert!(!early_candidate("eager", "", &mut remaining));
}
