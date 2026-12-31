//! PDF files for CoreGraphics, read and written by `libpdf` of anyOS. A page goes to
//! CoreGraphics as a list of numbers: for each command its code, how many
//! numbers follow, and these. `graphics/pdf.c` draws it.
use libpdf::{Command, Document, Path, Picture, Segment};
use std::ffi::c_int;

pub unsafe extern "C" fn mxe_pdf_open(data: *const u8, len: usize) -> *mut Document {
    if data.is_null() {
        return std::ptr::null_mut();
    }
    let document = Document::open(std::slice::from_raw_parts(data, len).to_vec());
    document.map_or(std::ptr::null_mut(), |mut d| {
        d.file_mut().jpeg = Some(jpeg);
        Box::into_raw(Box::new(d))
    })
}
fn jpeg(data: &[u8], width: usize, height: usize) -> Option<Vec<u32>> {
    let found = libimage::jpeg::probe(data).filter(|f| (f.width as usize, f.height as usize) == (width, height))?;
    let mut colours = vec![0; width * height];
    let done = libimage::jpeg::decode(data, &mut colours, &mut vec![0; found.scratch_needed as usize]) == 0;
    done.then_some(colours)
}
pub unsafe extern "C" fn mxe_pdf_close(document: *mut Document) {
    if !document.is_null() {
        drop(Box::from_raw(document));
    }
}
/// Writes the number of pages, whether a password is needed, and the version.
pub unsafe extern "C" fn mxe_pdf_about(document: *const Document, out: *mut u64) {
    let d = &*document;
    let about = [d.pages().len() as u64, d.is_locked() as u64, d.version.0 as u64, d.version.1 as u64];
    std::ptr::copy_nonoverlapping(about.as_ptr(), out, 4);
}
/// Writes media, crop, bleed, trim and art box and then the rotation.
pub unsafe extern "C" fn mxe_pdf_page(document: *const Document, page: usize, out: *mut f64) -> c_int {
    let Some(p) = (*document).pages().get(page) else { return 0 };
    let all: Vec<f64> = [p.media, p.crop, p.bleed, p.trim, p.art].concat();
    std::ptr::copy_nonoverlapping(all.as_ptr(), out, 20);
    *out.add(20) = p.rotation as f64;
    1
}

pub struct Drawing {
    words: Vec<f64>,
    pictures: Vec<Picture>,
}
fn outline(path: Path) -> impl Iterator<Item = f64> {
    path.into_iter().flat_map(|s| match s {
        Segment::Move(p) => [&[0.][..], &p].concat(),
        Segment::Line(p) => [&[1.][..], &p].concat(),
        Segment::Curve(p) => [&[2.][..], &p.concat()].concat(),
        Segment::Close => vec![3.],
    })
}
/// The caller gives the result back with `mxe_pdf_drawn`.
pub unsafe extern "C" fn mxe_pdf_draw(document: *const Document, page: usize, words: *mut *const f64, count: *mut usize) -> *mut Drawing {
    let mut d = Drawing { words: Vec::new(), pictures: Vec::new() };
    for command in (*document).draw(page) {
        let gradient = |points: Vec<f64>, extend: [bool; 2], colours: Vec<[f64; 3]>| {
            [points, extend.map(|e| e as u8 as f64).to_vec(), colours.concat()].concat()
        };
        let shape = |path: Path, even_odd: bool| [even_odd as u8 as f64].into_iter().chain(outline(path)).collect();
        let (code, values): (u32, Vec<f64>) = match command {
            Command::Save => (0, vec![]),
            Command::Restore => (1, vec![]),
            Command::Transform(m) => (2, m.to_vec()),
            Command::LineWidth(v) => (3, vec![v]),
            Command::LineCap(v) => (4, vec![v as f64]),
            Command::LineJoin(v) => (5, vec![v as f64]),
            Command::MiterLimit(v) => (6, vec![v]),
            Command::Dash(phase, lengths) => (7, [vec![phase], lengths].concat()),
            Command::FillColour(c) => (8, c.to_vec()),
            Command::StrokeColour(c) => (9, c.to_vec()),
            Command::FillAlpha(v) => (10, vec![v]),
            Command::StrokeAlpha(v) => (11, vec![v]),
            Command::Blend(v) => (12, vec![v as f64]),
            Command::Fill { path, even_odd } => (13, shape(path, even_odd)),
            Command::Stroke(path) => (14, shape(path, false)),
            Command::FillStroke { path, even_odd } => (15, shape(path, even_odd)),
            Command::Clip { path, even_odd } => (16, shape(path, even_odd)),
            Command::Linear { points, extend, colours } => (17, gradient(points.concat(), extend, colours)),
            Command::Radial { circles, extend, colours } => (18, gradient(circles.concat(), extend, colours)),
            Command::Picture(p) => {
                d.pictures.push(p);
                (19, vec![(d.pictures.len() - 1) as f64])
            }
            Command::BeginGroup => (20, vec![]),
            Command::EndGroup => (21, vec![]),
            // The other side has no soft masks: everything is seen.
            Command::Mask(_) => continue,
        };
        d.words.extend([code as f64, values.len() as f64]);
        d.words.extend(values);
    }
    let d = Box::new(d);
    (*words, *count) = (d.words.as_ptr(), d.words.len());
    Box::into_raw(d)
}
/// Writes width, height and whether it is a stencil. The pixels last as long as the drawing.
pub unsafe extern "C" fn mxe_pdf_picture(drawing: *const Drawing, n: usize, out: *mut usize) -> *const u8 {
    let drawing = &*drawing;
    let Some(p) = drawing.pictures.get(n) else { return std::ptr::null() };
    for (i, v) in [p.width, p.height, p.stencil as usize].into_iter().enumerate() {
        *out.add(i) = v;
    }
    p.pixels.as_ptr()
}
pub unsafe extern "C" fn mxe_pdf_drawn(drawing: *mut Drawing) {
    drop(Box::from_raw(drawing));
}

// ---- Writing. The codes and values are those of `mxe_pdf_draw`.

pub struct Output {
    writer: libpdf::Writer,
    /// Letters that are in the file, by font and number.
    letters: std::collections::HashMap<(usize, u32), usize>,
}
unsafe fn values<'a>(v: *const f64, n: usize) -> &'a [f64] {
    if n == 0 { &[] } else { std::slice::from_raw_parts(v, n) }
}
fn path(mut v: &[f64]) -> Path {
    let mut out = Path::new();
    while let Some((kind, rest)) = v.split_first() {
        let (segment, used) = match (*kind as u8, rest) {
            (0, [x, y, ..]) => (Segment::Move([*x, *y]), 2),
            (1, [x, y, ..]) => (Segment::Line([*x, *y]), 2),
            (2, [a, b, c, d, e, f, ..]) => (Segment::Curve([[*a, *b], [*c, *d], [*e, *f]]), 6),
            (3, _) => (Segment::Close, 0),
            _ => break,
        };
        out.push(segment);
        v = &rest[used..];
    }
    out
}
fn command(code: c_int, v: &[f64]) -> Option<Command> {
    let one = || v.first().copied();
    let three = || v.try_into().ok();
    let shape = || Some((path(v.get(1..)?), v[0] != 0.));
    let colours = |from: usize| v.get(from..).map(|c| c.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>());
    Some(match code {
        0 => Command::Save,
        1 => Command::Restore,
        2 => Command::Transform(v.try_into().ok()?),
        3 => Command::LineWidth(one()?),
        4 => Command::LineCap(one()? as u8),
        5 => Command::LineJoin(one()? as u8),
        6 => Command::MiterLimit(one()?),
        7 => Command::Dash(one()?, v[1..].to_vec()),
        8 => Command::FillColour(three()?),
        9 => Command::StrokeColour(three()?),
        10 => Command::FillAlpha(one()?),
        11 => Command::StrokeAlpha(one()?),
        12 => Command::Blend(one()? as u8),
        13 => shape().map(|(path, even_odd)| Command::Fill { path, even_odd })?,
        14 => Command::Stroke(shape()?.0),
        15 => shape().map(|(path, even_odd)| Command::FillStroke { path, even_odd })?,
        16 => shape().map(|(path, even_odd)| Command::Clip { path, even_odd })?,
        17 => Command::Linear { colours: colours(6)?, points: [[v[0], v[1]], [v[2], v[3]]], extend: [v[4] != 0., v[5] != 0.] },
        18 => Command::Radial { colours: colours(8)?, circles: [[v[0], v[1], v[2]], [v[3], v[4], v[5]]], extend: [v[6] != 0., v[7] != 0.] },
        20 => Command::BeginGroup,
        21 => Command::EndGroup,
        _ => return None,
    })
}
pub unsafe extern "C" fn mxe_pdf_new() -> *mut Output {
    Box::into_raw(Box::new(Output { writer: libpdf::Writer::new(), letters: Default::default() }))
}
/// Left, bottom, right and top.
pub unsafe extern "C" fn mxe_pdf_new_page(out: *mut Output, media: *const f64) {
    (*out).writer.begin_page(*(media as *const [f64; 4]));
}
pub unsafe extern "C" fn mxe_pdf_put(out: *mut Output, code: c_int, v: *const f64, n: usize) {
    if let Some(command) = command(code, values(v, n)) {
        (*out).writer.draw(&command);
    }
}
/// Pixels are 0xAARRGGBB with multiplied colours.
pub unsafe extern "C" fn mxe_pdf_put_picture(out: *mut Output, width: usize, height: usize, pixels: *const u32, stencil: c_int) {
    let pixels = std::slice::from_raw_parts(pixels, width * height).iter().flat_map(|p| {
        let a = p >> 24;
        let part = |by: u32| if a == 0 { 0 } else { (((p >> by & 255) * 255 + a / 2) / a).min(255) as u8 };
        [part(16), part(8), part(0), a as u8]
    });
    (*out).writer.draw(&Command::Picture(Picture { width, height, pixels: pixels.collect::<Vec<u8>>().into(), stencil: stencil != 0 }));
}
/// 0 if the letter is not there yet.
pub unsafe extern "C" fn mxe_pdf_letter(out: *mut Output, font: usize, glyph: u32) -> usize {
    (*out).letters.get(&(font, glyph)).copied().unwrap_or(0)
}
pub unsafe extern "C" fn mxe_pdf_new_letter(out: *mut Output, font: usize, glyph: u32, v: *const f64, n: usize) -> usize {
    let shape = (*out).writer.shape(&path(values(v, n)), false);
    (*out).letters.insert((font, glyph), shape);
    shape
}
pub unsafe extern "C" fn mxe_pdf_place(out: *mut Output, letter: usize, matrix: *const f64) {
    (*out).writer.place(letter, *(matrix as *const [f64; 6]));
}
/// Ends the output. The file lasts until `mxe_pdf_finished`.
pub unsafe extern "C" fn mxe_pdf_finish(out: *mut Output, title: *const u8, len: usize, file: *mut *const u8, size: *mut usize) -> *mut Vec<u8> {
    let title = if len == 0 { Default::default() } else { String::from_utf8_lossy(std::slice::from_raw_parts(title, len)) };
    let all = Box::new(Box::from_raw(out).writer.finish(&title));
    (*file, *size) = (all.as_ptr(), all.len());
    Box::into_raw(all)
}
pub unsafe extern "C" fn mxe_pdf_finished(file: *mut Vec<u8>) {
    drop(Box::from_raw(file));
}
