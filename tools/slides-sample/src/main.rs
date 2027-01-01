// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Draws every template and a slide with shapes, for a look at them, and says how many
//! points differ after the presentation was saved and opened again:
//! `cargo run --release -- FONTS FOLDER`
extern crate libfont;

use libslides::draw::{points, slide};
use libslides::*;
use libtypeset::{slides::Slides, Bitmap, Fonts, System};
use std::rc::Rc;

/// The fonts of the image, from a folder of the repository.
fn system(folder: &str) -> System {
    libfont_client::init();
    let load = |name: &str| libfont_client::load_data(&std::fs::read(format!("{folder}/{name}.ttf")).expect(name)).expect(name);
    System {
        regular: load("inter-regular"), bold: load("inter-bold"), italic: load("inter-italic"),
        mono: load("jetbrains-mono"), symbols: load("dejavu-sans"), serif: load("eb-garamond"),
    }
}

/// One slide of each layout with words in it.
fn filled(number: usize) -> Deck {
    let mut deck = templates::deck(number);
    deck.slides.clear();
    for layout in 0..6 {
        let mut new = templates::slide(&deck, LayoutId { master: 0, layout });
        for (n, shape) in new.shapes.iter_mut().enumerate() {
            let shape = Rc::make_mut(shape);
            let text = shape.text.as_mut().unwrap();
            text.blocks = match (n, layout) {
                (0, 0) => Text::new("Mehr Zeit für das Wesentliche").blocks,
                (1, 0) => Text::new("Jahresbericht · Größe, Übergänge, Straßen").blocks,
                (0, 2) => Text::new("Zahlen und Fakten").blocks,
                (1, 2) => Text::new("Was sich seit dem Frühjahr geändert hat").blocks,
                (0, _) => Text::new("Drei Gründe für den Wechsel").blocks,
                (1, 4) => Text::new("Ein kurzer Absatz neben dem Bild erklärt, was man sieht.").blocks,
                (2, 4) => Text::new("Bild").blocks,
                _ => vec![
                    text::at_level("Einfach zu bedienen, vom ersten Tag an", 0),
                    text::at_level("Keine Schulung nötig", 1),
                    text::at_level("Läuft auf jedem Gerät", 0),
                    text::at_level("Sicher und schnell", 0),
                ],
            };
        }
        deck.add(layout, new);
    }
    deck
}

fn shapes() -> Deck {
    let mut deck = templates::deck(0);
    let mut new = templates::slide(&deck, LayoutId { master: 0, layout: 6 });
    let accents = [Slot::Accent1, Slot::Accent2, Slot::Accent3, Slot::Accent4, Slot::Accent5, Slot::Accent6];
    let inch = length::INCH;
    for (n, name) in outline::KNOWN.iter().enumerate() {
        let (x, y) = ((n % 9) as i64, (n / 9) as i64);
        let mut place = Place::new(inch / 4 + x * inch * 144 / 100, inch / 4 + y * inch * 143 / 100, inch * 12 / 10, inch);
        place.turn = if n % 9 == 8 { 20 * 60_000 } else { 0 };
        let ink = Ink::theme(accents[n % 6]);
        let fill = match n % 4 {
            0 => Fill::Gradient(Gradient { stops: vec![(0, ink.lighter(60, 40)), (1000, ink)], turn: Some(90 * 60_000) }),
            _ => Fill::Even(ink),
        };
        let connector = name.contains("onnector") || *name == "line";
        new.shapes.push(Rc::new(Shape {
            id: n as u32 + 1,
            place: Some(place),
            kind: if connector { Kind::Line(Outline::named(name)) } else { Kind::Form(Outline::named(name)) },
            fill: Some(fill),
            line: (connector || n % 3 == 0).then(|| Line { ink: Some(ink.lighter(60, 0)), width: 25_400, end: [Tip::Triangle, Tip::Arrow, Tip::Stealth, Tip::Circle][n % 4], ..Default::default() }),
            shadow: Some((n % 2 == 1).then_some(Shadow { ink: Ink::rgb(0).clear(110), blur: 110_000, away: 50_000, turn: 45 * 60_000 })),
            ..Default::default()
        }));
    }
    deck.slides.clear();
    deck.add(0, new);
    deck
}

const WIDTH: usize = 560;

fn paint(deck: &Deck, number: usize, supply: &mut Slides, width: usize) -> Vec<u32> {
    let height = width * 9 / 16;
    let mut commands = Vec::new();
    slide(deck, number, supply, &mut commands);
    let mut pixels = vec![0xFFFF_FFFFu32; width * height];
    let scale = width as f64 / points(deck.width);
    libpdfraster::paint(&commands, [scale, 0., 0., scale, 0., 0.], &mut libpdfraster::Surface { pixels: &mut pixels, width, height });
    pixels
}

fn save(deck: &Deck, supply: &mut Slides, columns: usize, width: usize, path: &str) {
    let height = width * 9 / 16;
    let rows = deck.slides.len().div_ceil(columns);
    let (all_w, all_h) = (columns * (width + 10), rows * (height + 10));
    let mut all = vec![0xFF9C_A3AFu32; all_w * all_h];
    for number in 0..deck.slides.len() {
        let start = std::time::Instant::now();
        let pixels = paint(deck, number, supply, width);
        println!("{path} {number}: {:?}", start.elapsed());
        let (x, y) = (number % columns * (width + 10), number / columns * (height + 10));
        for row in 0..height {
            all[(y + row) * all_w + x..][..width].copy_from_slice(&pixels[row * width..][..width]);
        }
    }
    let mut out = format!("P6 {all_w} {all_h} 255\n").into_bytes();
    out.extend(all.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
    std::fs::write(path, out).unwrap();
}

/// Saves, opens and compares.
fn again(deck: &Deck, supply: &mut Slides, path: &str) {
    let file = libpptx::write(deck, None).expect("write");
    let (back, _) = libpptx::read(&file).expect("read");
    std::fs::write(format!("{path}.pptx"), file).unwrap();
    let differ: Vec<usize> = (0..deck.slides.len()).map(|n| {
        let (a, b) = (paint(deck, n, supply, WIDTH), paint(&back, n, supply, WIDTH));
        a.iter().zip(&b).filter(|(a, b)| [16, 8, 0].iter().any(|s| (*a >> s & 255).abs_diff(*b >> s & 255) > 24)).count()
    }).collect();
    println!("{path}: points that differ after saving {differ:?}, losses {:?}", libpptx::losses(deck));
    save(&back, supply, 3, WIDTH, &format!("{path}-again.ppm"));
}

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let folder = &arguments[2];
    let mut supply = Slides::new(Fonts::with(system(&arguments[1])), |_| Some(Bitmap { width: 1, height: 1, pixels: vec![0xFF80_8080] }));
    for (number, name) in templates::NAMES.iter().enumerate() {
        let deck = filled(number);
        save(&deck, &mut supply, 3, WIDTH, &format!("{folder}/{name}.ppm"));
        again(&deck, &mut supply, &format!("{folder}/{name}"));
        let file = libtypeset::slides::pdf(name, &deck, 0..6, &mut supply).unwrap();
        std::fs::write(format!("{folder}/{name}.pdf"), file).unwrap();
    }
    save(&shapes(), &mut supply, 1, 1600, &format!("{folder}/shapes.ppm"));
    again(&shapes(), &mut supply, &format!("{folder}/shapes"));
}
