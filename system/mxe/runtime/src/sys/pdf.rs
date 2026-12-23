//! PDF files for CoreGraphics, read by `libpdf` of anyOS. A page goes to
//! CoreGraphics as a list of numbers: for each command its code, how many
//! numbers follow, and these. `graphics/pdf.c` draws it.
use libpdf::{Command, Document, Path, Picture, Segment};
use std::ffi::c_int;

pub unsafe extern "C" fn mxe_pdf_open(data: *const u8, len: usize) -> *mut Document {
    if data.is_null() {
        return std::ptr::null_mut();
    }
    let document = Document::open(std::slice::from_raw_parts(data, len).to_vec());
    document.map_or(std::ptr::null_mut(), |d| Box::into_raw(Box::new(d)))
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
