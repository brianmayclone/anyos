// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
use libslides::*;

#[test]
fn texts_carry_colours_of_the_theme() {
    for slot in Slot::ALL {
        let ink = Ink::theme(slot).lighter(40, 60);
        assert_eq!(Ink::of_text(ink.to_text()), Some(ink));
    }
    let plain = Ink::rgb(0x123456);
    assert_eq!(Ink::of_text(plain.to_text()), Some(plain));
    assert_eq!(Ink::of_text(libdocument::Colour::Auto), None);
}

#[test]
fn lightness_changes_and_hue_stays() {
    let theme = Theme::default();
    assert_eq!(Ink::rgb(0xFF0000).lighter(50, 50).resolve(&theme), 0xFF8080);
    assert_eq!(Ink::rgb(0xFF0000).lighter(50, 0).resolve(&theme), 0x800000);
    assert_eq!(Ink::rgb(0x000000).lighter(50, 50).resolve(&theme), 0x808080);
    assert_eq!(Ink::rgb(0xFFFFFF).lighter(75, 0).resolve(&theme), 0xBFBFBF);
}

#[test]
fn every_outline_stays_in_its_box() {
    for name in outline::KNOWN {
        for (w, h) in [(100., 50.), (30., 200.), (0.01, 0.01)] {
            let pieces = outline::pieces(&Outline::named(name), w, h);
            assert!(!pieces.is_empty());
            let [l, t, r, b] = outline::bounds(&pieces[0].path).unwrap();
            // Bubbles reach to the one who speaks, control points of hearts a little beyond.
            let room = if name.contains("Callout") { 0.3 } else { 0.12 };
            assert!(l >= -w * room - 1e-6 && t >= -h * room - 1e-6 && r <= w * (1. + room) + 1e-6 && b <= h * (1. + room) + 1e-6, "{name} {w} {h}: {l} {t} {r} {b}");
        }
    }
}
