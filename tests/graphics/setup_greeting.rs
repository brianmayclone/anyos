//! Check the setup lettering against the installer languages and the actual
//! translations. Reproduce both the immediate and the animated canvas updates
//! without a display server.

extern crate alloc;
use libpixel::dpi;

#[path = "../../system/compositor/settings/src/introduction/greeting/letters.rs"]
mod letters;
#[path = "../../system/compositor/settings/src/introduction/greeting/trace.rs"]
mod trace;

use letters::{word, Command};
use trace::{Trace, HEIGHT};

#[allow(dead_code)]
#[path = "../../libs/stdlib/src/i18n/languages.rs"]
mod languages;

fn greetings() -> Vec<String> {
    let source = std::path::Path::new(file!())
        .parent()
        .unwrap()
        .join("../../sysroot/System/translations");
    let catalog = |code: &str| source.join(format!("{code}.json"));
    let (_, ids) = languages::choices(|code| catalog(code).is_file());
    let mut greetings = Vec::new();
    for id in ids {
        let code = languages::CODES[id];
        if code == "en" {
            greetings.push(String::from("Hello"));
            continue;
        }
        let result = std::process::Command::new("python3")
            .args(["-c", "import json,sys; print(json.load(open(sys.argv[1], encoding='utf8'))['Hello'], end='')"])
            .arg(catalog(code))
            .output().unwrap();
        assert!(result.status.success(), "missing Hello in {code}");
        greetings.push(String::from_utf8(result.stdout).unwrap());
    }
    // Cover the new release languages even before their catalogs arrive.
    for text in ["Hola", "Cześć"] {
        if !greetings.iter().any(|g| g == text) {
            greetings.push(text.to_owned());
        }
    }
    assert!(greetings.iter().any(|g| g == "Hello"));
    greetings
}

#[test]
fn each_installer_greeting_has_complete_strokes() {
    for text in greetings() {
        let drawing = word(&text).unwrap_or_else(|| panic!("missing paths for {text}"));
        assert_eq!(drawing.letters.len(), text.chars().count(), "{text}");
        for &(_, commands) in drawing.letters.iter().chain(drawing.marks) {
            assert!(
                matches!(commands.first(), Some(Command::Move(..))),
                "{text}"
            );
            for (i, cmd) in commands.iter().enumerate() {
                if matches!(cmd, Command::Move(..)) {
                    assert!(
                        matches!(commands.get(i + 1), Some(Command::Curve(..))),
                        "{text}"
                    );
                }
            }
        }
    }
    assert!(word("").is_none());
    assert!(word("unknown greeting").is_none());
}

/// Independent bounding box of all pixels that actually changed in one frame.
fn changes(before: &[u32], after: &[u32], width: u32) -> Option<[u32; 4]> {
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for (i, (&old, &new)) in before.iter().zip(after).enumerate() {
        if old != new {
            assert!(new >> 24 > old >> 24, "a stroke faded");
            let (x, y) = (i as u32 % width, i as u32 / width);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
    }
    (left != u32::MAX).then(|| [left, top, right - left + 1, bottom - top + 1])
}

#[test]
fn animated_and_static_words_match_without_clipping() {
    for text in greetings() {
        let drawing = word(&text).unwrap();
        for percent in [100, 150, 200] {
            let width = dpi::scale_size(drawing.width, percent);
            let height = dpi::scale_size(HEIGHT, percent);
            let make = || Trace::new(&drawing, percent as f32 / 100.0).unwrap();
            let mut finished = vec![0; (width * height) as usize];
            let mut pixels = finished.clone();
            let bounds = make().draw(&mut finished, width, 1.0);
            assert_eq!(bounds, changes(&pixels, &finished, width));
            let [x, y, w, h] = bounds.expect("empty drawing");
            assert!(
                x > 0 && y > 0 && x + w < width && y + h < height,
                "{text} {percent}%"
            );

            let mut animation = make();
            for fraction in [0.0, 0.02, 0.13, 0.26, 0.5, 0.67, 0.95, 1.0, 1.0] {
                let before = pixels.clone();
                let damage = animation.draw(&mut pixels, width, fraction);
                assert_eq!(
                    damage,
                    changes(&before, &pixels, width),
                    "{text} {percent}% at {fraction}"
                );
                if fraction == 0.0 {
                    assert!(damage.is_none());
                } else if fraction == 0.5 {
                    assert!(pixels != finished && pixels.iter().any(|&p| p != 0));
                } else if fraction == 1.0 {
                    assert!(pixels == finished, "{text} {percent}%");
                }
            }
        }
    }
}

#[test]
fn dots_and_accents_come_after_the_last_letter() {
    for text in ["Hoi", "Ciao", "Bonjour", "Cześć"] {
        let mut drawing = word(text).unwrap();
        let width = drawing.width;
        let mut pixels = vec![0; (width * HEIGHT) as usize];
        let mut animated = Trace::new(&drawing, 1.0).unwrap();
        assert_eq!(drawing.marks.len(), if text == "Cześć" { 2 } else { 1 });
        drawing.marks = &[];
        let mut plain = pixels.clone();
        Trace::new(&drawing, 1.0)
            .unwrap()
            .draw(&mut plain, width, 1.0);
        animated.draw(&mut pixels, width, 0.99);
        assert!(pixels.iter().zip(&plain).all(|(p, q)| p >= q), "{text}");
        animated.draw(&mut pixels, width, 1.0);
        let [_, y, _, h] = changes(&plain, &pixels, width).unwrap();
        assert!(y + h < 41, "{text}");
    }
}

#[test]
fn a_word_grows_in_many_distinct_steps() {
    for text in greetings() {
        let word = word(&text).unwrap();
        let mut pixels = vec![0; (word.width * HEIGHT) as usize];
        let mut writing = Trace::new(&word, 1.0).unwrap();
        let changes = (1..=72)
            .filter(|&i| {
                writing
                    .draw(&mut pixels, word.width, i as f32 / 72.0)
                    .is_some()
            })
            .count();
        assert!(changes >= 55, "{text}: only {changes} steps");
        assert_eq!(None, writing.draw(&mut pixels, word.width, 1.0));
    }
}

#[test]
fn strokes_clip_to_the_destination() {
    use libpixel::pencil::Pencil;
    let mut buffer = [0; 20];
    assert!(Pencil::new(&mut buffer, 0, 0).is_none());
    assert!(Pencil::new(&mut buffer, 3, 0).is_none());
    let mut pencil = Pencil::new(&mut buffer, 5, 0xffffff).unwrap();
    pencil.line([-10.0, -5.0, 1.0], [-4.0, -5.0, 1.0]);
    assert!(pencil.damage().is_none());
    pencil.line([-2.0, 2.0, 2.0], [8.0, 2.0, 2.0]);
    assert_eq!(Some([0, 0, 5, 4]), pencil.damage());
}

#[test]
fn pencil_grain_preserves_partial_coverage_along_a_straight_edge() {
    // At y=2.5 the edge runs through the pixel centres. The grain should
    // leave a narrow range of half-covered pixels, even on a long stroke.
    let mut pixels = [0; 128 * 10];
    let mut pencil = libpixel::pencil::Pencil::new(&mut pixels, 128, 0xffffff).unwrap();
    pencil.line([0.0, 5.5, 3.0], [128.0, 5.5, 3.0]);
    for pixel in &pixels[256..384] {
        assert!((96..=154).contains(&(pixel >> 24)));
    }
}
