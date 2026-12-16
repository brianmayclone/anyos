//! Run with rustc --test tests/compositor_damage.rs -o build/damage && build/damage
#[allow(dead_code)]
#[path = "../system/compositor/compositor/src/compositor/rect.rs"]
mod rect;

use rect::{compact_damage, Rect};

#[test]
fn animation_and_dirty_layer_cost_one_surface() {
    let mut input = [Rect::new(0, 0, 1280, 720); 120];
    assert_eq!(compact_damage(&mut input), 1);
    assert_eq!((input[0].width, input[0].height), (1280, 720));
}

#[test]
fn join_rows_but_keep_distant_updates_separate() {
    let mut input = [
        Rect::new(0, 0, 100, 8),
        Rect::new(0, 8, 100, 8),
        Rect::new(500, 300, 10, 10),
    ];
    assert_eq!(compact_damage(&mut input), 2);
    assert_eq!((input[0].width, input[0].height), (100, 16));
}

#[test]
fn random_damage_preserves_coverage_and_never_raises_pixel_cost() {
    let mut seed = 5u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 27
    };
    let area = |rs: &[Rect]| rs.iter().map(|r| r.width * r.height).sum::<u32>();
    for n in 1..160 {
        let original: Vec<_> = (0..n)
            .map(|_| Rect::new(next() as i32, next() as i32, next()/2, next()/2))
            .collect();
        let mut merged = original.clone();
        let count = compact_damage(&mut merged);
        merged.truncate(count);
        assert!(area(&merged) <= area(&original));
        for r in &original {
            assert!(r.is_empty() || merged.iter().any(|m| m.fully_contains(r)));
        }
    }
}

#[test]
fn interleaved_scroll_bands_cover_the_viewport_once() {
    let mut bands: Vec<_> = (0..256)
        .map(|i| Rect::new(0, 5 * ((i * 53) % 128), 1024, 5))
        .collect();
    assert_eq!(compact_damage(&mut bands), 1);
    assert_eq!((bands[0].width, bands[0].height), (1024, 640));
}

#[test]
fn retained_texture_exposes_hidden_changes_and_clips_at_screen_edges() {
    let bounds = Rect::new(-7, 9, 41, 31);
    let mut snapshot = vec![0u32; (bounds.width * bounds.height) as usize];
    let mut source = snapshot.clone();
    let mut seed = 41_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 16
    };
    for _ in 0..800 {
        for _ in 0..7 {
            let at = next() as usize % source.len();
            source[at] ^= next();
        }
        let clip = Rect::new(next() as i32 % 55 - 17, next() as i32 % 48, next() % 40, next() % 40);
        let mut reference: Option<Rect> = None;
        for (i, (&a, &b)) in snapshot.iter().zip(&source).enumerate() {
            let x = (i as u32 % bounds.width) as i32;
            let y = (i as u32 / bounds.width) as i32;
            if a != b && clip.contains(x + bounds.x, y + bounds.y) {
                let px = Rect::new(x, y, 1, 1);
                reference = Some(reference.map_or(px, |r| r.union(&px)));
            }
        }
        let got = rect::changed_samples(&snapshot, &source, bounds, clip);
        let coords = |r: Rect| (r.x, r.y, r.width, r.height);
        assert_eq!(got.map(coords), reference.map(coords));
        if let Some(delta) = got {
            for y in delta.y..delta.bottom() {
                let off = (y as u32 * bounds.width + delta.x as u32) as usize;
                let end = off + delta.width as usize;
                snapshot[off..end].copy_from_slice(&source[off..end]);
            }
        }
        assert!(rect::changed_samples(&snapshot, &source, bounds, clip).is_none());
    }
    // A mesh samples all texels, including the part previously off screen.
    source[0] = snapshot[0] ^ 1;
    let last = snapshot.len() - 1;
    source[last] = snapshot[last] ^ 1;
    let all = rect::changed_samples(&snapshot, &source, bounds, bounds).unwrap();
    assert_eq!(all.x, 0);
    assert_eq!(all.y, 0);
    assert_eq!((all.width, all.height), (bounds.width, bounds.height));
}

#[test]
#[ignore = "timing depends on host load, run with --ignored --nocapture"]
fn compare_visible_texture_cost() {
    use std::{hint::black_box, time::Instant};
    let bounds = Rect::new(0, 0, 1920, 1080);
    let clip = Rect::new(78, 101, 384, 144);
    let before = vec![0x80405060u32; (bounds.width * bounds.height) as usize];
    let after = before.clone();
    for area in [bounds, clip] {
        let start = Instant::now();
        for _ in 0..300 {
            let change = rect::changed_samples(black_box(&before), black_box(&after), bounds, area);
            assert!(change.is_none());
        }
        println!("{}x{} unchanged texture, 300 comparisons {:?}",
                 area.width, area.height, start.elapsed());
    }
}
