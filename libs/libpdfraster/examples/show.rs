//! Draws pages of a file on the development machine:
//! `cargo +stable run --release --features host --example show -- FILE OUT [DPI] [PAGE]`
//! Writes `OUT-1.ppm` and so on, and says what is missing and how long it took.
use libpdf::{font, Document, Substitutes};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let data = std::fs::read(&args[1]).expect("file");
    let number = |i: usize, other: f64| args.get(i).and_then(|v| v.parse().ok()).unwrap_or(other);
    let (scale, only) = (number(3, 96.) / 72., number(4, 0.) as usize);
    let start = Instant::now();
    let mut d = Document::open(data).expect("no PDF file");
    let fonts = concat!(env!("CARGO_MANIFEST_DIR"), "/../../sysroot/System/fonts/");
    let load = |name: &str| std::fs::read(format!("{fonts}{name}.ttf")).ok().and_then(font::load);
    d.substitutes = Substitutes {
        sans: [load("inter-regular"), load("inter-bold"), load("inter-italic"), None],
        serif: [load("eb-garamond"), None, None, None],
        mono: [load("jetbrains-mono"), None, None, None],
        symbols: load("dejavu-sans"),
    };
    println!("{} pages, locked {}, signed {}, opened in {:?}", d.pages().len(), d.is_locked(), d.is_signed(), start.elapsed());
    for (i, page) in d.pages().iter().enumerate() {
        if only != 0 && i + 1 != only {
            continue;
        }
        let start = Instant::now();
        let (w, h) = (page.crop[2] - page.crop[0], page.crop[3] - page.crop[1]);
        let (w, h) = if page.rotation % 180 == 90 { (h, w) } else { (w, h) };
        let (width, height) = ((w * scale).round() as usize, (h * scale).round() as usize);
        let mut pixels = vec![0xffff_ffffu32; width * height];
        let view = libpdfraster::view(page, page.rotation, width as f64, height as f64);
        let shown = d.show(i);
        let read = start.elapsed();
        let mut surface = libpdfraster::Surface { pixels: &mut pixels, width, height };
        libpdfraster::paint(&shown.commands, view, &mut surface);
        for note in d.annotations(i) {
            libpdfraster::paint(&d.show_annotation(note).commands, view, &mut surface);
        }
        let text: String = shown.letters.iter().map(|l| l.text.as_str()).collect();
        println!("page {}: {}x{} read {:?}, all {:?}, {} commands, {} letters, lacks {:?}", i + 1, width, height, read, start.elapsed(), shown.commands.len(), shown.letters.len(), shown.lacks);
        if args.get(5).is_some() {
            println!("{text}");
        }
        let mut out = format!("P6 {width} {height} 255\n").into_bytes();
        out.extend(pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
        std::fs::write(format!("{}-{}.ppm", args[2], i + 1), out).expect("out");
    }
}
