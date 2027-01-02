// SPDX-License-Identifier: MIT
use libslides::{templates, whole::Sheet, Deck, LayoutId};

fn markers(deck: &Deck) -> Vec<(usize, usize, usize, String, i64, i64)> {
    let mut markers = Vec::new();
    for (i, s) in deck.slides.iter().enumerate() {
        for (j, shape) in s.shapes.iter().enumerate() {
            let whole = deck.whole(Sheet::Slide(s), shape);
            for (k, level) in whole.levels.iter().enumerate() {
                if let Some(Some(item)) = level.para.item {
                    let bullet = deck.lists.level(item).unwrap();
                    markers.push((
                        i,
                        j,
                        k,
                        bullet.text.clone(),
                        level.para.left.unwrap_or(bullet.left),
                        level.para.first.unwrap_or(bullet.first),
                    ));
                }
            }
        }
    }
    markers
}

#[test]
fn template_lists_follow_the_master_through_every_layout() {
    for n in 0..templates::NAMES.len() {
        let mut d = templates::deck(n);
        for layout in 1..d.masters[0].layouts.len() {
            let slide = templates::slide(&d, LayoutId { master: 0, layout });
            d.add(d.slides.len(), slide);
        }
        assert!(libpptx::losses(&d).is_empty(), "{}", templates::NAMES[n]);
        let expected = markers(&d);
        assert!(expected.iter().any(|m| m.3 == "•"));
        assert!(expected.iter().any(|m| m.3 == "–"));
        let (opened, _) = libpptx::read(&libpptx::write(&d, None).unwrap()).unwrap();
        for (src, dst) in d.slides.iter().zip(&opened.slides) {
            for (a, b) in src.shapes.iter().zip(&dst.shapes) {
                let old = d.whole(Sheet::Slide(src), a);
                let new = opened.whole(Sheet::Slide(dst), b);
                for (x, y) in old.levels.iter().zip(&new.levels) {
                    if x.para.item == Some(None) {
                        assert_eq!(y.para.item, Some(None));
                        assert_eq!(x.para.left.unwrap_or(0), y.para.left.unwrap_or(0));
                        assert_eq!(x.para.first.unwrap_or(0), y.para.first.unwrap_or(0));
                    }
                }
            }
        }
        assert_eq!(markers(&opened), expected, "{}", templates::NAMES[n]);
    }
}
