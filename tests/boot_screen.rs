//! The UEFI start screen on an ordinary buffer. BOOT_SCREEN_DIR keeps pictures.
#[path = "../bootloader/uefi/src/screen.rs"]
mod screen;
/// The real module asks the firmware, so its table is read from the source.
mod language {
    pub fn t(english: &'static str) -> &'static str {
        super::german().into_iter().find(|(from, _)| *from == english && super::GERMAN.get()).map_or(english, |(_, to)| to)
    }
}
#[allow(dead_code)]
#[path = "../bootloader/uefi/src/mode.rs"]
mod mode;
pub use mode::FramebufferFormat;
use screen::*;

const TITLES: [&str; 14] = ["Normal start"; 14];

fn draw(w: u32, h: u32, paint: impl Fn(&Screen)) -> Vec<u32> {
    // A longer row and a guard behind the last one
    let pitch = w + 8;
    let mut pixels = vec![0xDEAD_BEEFu32; (pitch * (h + 2)) as usize];
    let format = FramebufferFormat::Bgr;
    paint(&Screen { addr: pixels.as_mut_ptr() as u64, width: w, height: h, pitch: pitch * 4, format });
    for (n, p) in pixels.iter().enumerate() {
        let (x, y) = (n as u32 % pitch, n as u32 / pitch);
        assert!(x < w && y < h || *p == 0xDEAD_BEEF, "outside at {x},{y}");
    }
    let rows: Vec<u32> = pixels.chunks(pitch as usize).take(h as usize)
        .flat_map(|row| row[..w as usize].to_vec()).collect();
    assert!(!rows.contains(&0xDEAD_BEEF));
    rows
}
fn keep(name: &str, w: u32, h: u32, pixels: &[u32]) {
    if let Ok(dir) = std::env::var("BOOT_SCREEN_DIR") {
        let mut out = format!("P6 {w} {h} 255\n").into_bytes();
        out.extend(pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
        std::fs::write(format!("{dir}/{name}.ppm"), out).unwrap();
    }
}

#[test]
fn stays_inside_every_screen() {
    for (w, h) in [(640, 480), (800, 600), (1024, 768), (1920, 1080), (3840, 2160)] {
        let splash = draw(w, h, |s| { s.splash(); s.advance(60) });
        let menu = draw(w, h, |s| s.menu(&TITLES, 2));
        keep(&format!("splash-{w}"), w, h, &splash);
        keep(&format!("menu-{w}"), w, h, &menu);
    }
}
#[test]
fn all_entries_fit_on_a_low_screen() {
    let code = include_str!("../bootloader/uefi/src/main.rs");
    let count = code.split_once("const BOOT_ENTRIES: [BootEntry; ").unwrap().1.split_once(']').unwrap().0.parse().unwrap();
    let titles = vec!["Normal start"; count];
    let pixels = draw(800, 600, |s| s.menu(&titles, count - 1));
    keep("menu-all", 800, 600, &pixels);
    // The advice below the entries is there, and an edge below it.
    let lit = |rows: std::ops::Range<usize>| pixels[rows.start * 800..rows.end * 800].iter().any(|p| *p != 0);
    assert!(lit(560..592) && !lit(596..600));
}
#[test]
fn moving_the_selection_equals_a_new_menu() {
    let moved = draw(1024, 768, |s| { s.menu(&TITLES, 2); s.select(&TITLES, 2, 11) });
    assert!(moved == draw(1024, 768, |s| s.menu(&TITLES, 11)));
}
#[test]
fn the_kernel_takes_over_the_same_logo() {
    let left = draw(1024, 768, |s| { s.splash(); s.advance(100); s.leave() });
    let lit: Vec<usize> = (0..left.len()).filter(|n| left[*n] != 0).collect();
    let (top, bottom) = (lit[0] / 1024, lit[lit.len() - 1] / 1024);
    // 46 rows in the middle of 768
    assert!(top >= 361 && bottom < 407, "{top} to {bottom}");
}
thread_local!(static GERMAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

fn german() -> Vec<(&'static str, &'static str)> {
    let table = include_str!("../bootloader/uefi/src/language.rs").split_once("match english {").unwrap().1;
    let texts: Vec<_> = table.split('"').skip(1).step_by(2).collect();
    texts.chunks_exact(2).map(|pair| (pair[0], pair[1])).collect()
}
#[test]
fn text_fits_the_smallest_screen() {
    let texts = german();
    assert!(texts.len() > 20);
    let loader = [include_str!("../bootloader/uefi/src/main.rs"), include_str!("../bootloader/uefi/src/screen.rs")];
    for (english, german) in texts {
        assert!(loader.iter().any(|code| code.contains(&format!("\"{english}\""))), "unused: {english}");
        for text in [english, german] {
            assert!(measure(text) < 640, "{text}");
            // Every character has a drawing
            assert!(text.chars().all(|c| measure(&c.to_string()) > 0), "{text}");
        }
    }
    assert!(measure("i") < measure("W"));
}
#[test]
fn german_stays_inside_every_screen() {
    GERMAN.set(true);
    let titles: Vec<_> = german().into_iter().map(|(_, to)| to).filter(|t| t.starts_with("anyOS (")).collect();
    for (w, h) in [(640, 480), (1024, 768), (3840, 2160)] {
        keep(&format!("menu-de-{w}"), w, h, &draw(w, h, |s| s.menu(&titles, 1)));
        keep(&format!("failure-de-{w}"), w, h, &draw(w, h, |s| s.failure(
            "The startup drive cannot be read", "Check the drive, then press Enter to try again or Esc to restart")));
    }
}
