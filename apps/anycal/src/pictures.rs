//! Pictures: reads those of the shown sheet, one after the other, so that the window stays
//! quick. Inserts, moves, sizes, copies and deletes them.
use crate::{app, changed, moved, pointer::Drag, question, ui::{self, Widget}};
use alloc::{sync::Arc, vec, vec::Vec};
use anyos_std::i18n::{t, tf};
use libsheet::{chart::Corner, picture::{kind, Picture, Stays}, Area};
use libsheetview::{Bitmap, Box2, Grip};

/// Larger ones are shown as an empty frame. The file keeps them.
const MOST_PIXELS: u64 = 40_000_000;
/// More different ones are not read.
const MOST: usize = 256;

pub type Shown = Arc<Vec<Option<Arc<Bitmap>>>>;

/// The files of the pictures that were read, and what came of it.
#[derive(Default)]
pub struct Pictures {
    known: Vec<(Arc<[u8]>, Option<Arc<Bitmap>>)>,
    /// Some are still to be read
    open: bool,
}

/// What is known of the shown sheet. What others had is forgotten.
pub fn read() -> Shown {
    let all = &app().sheet().pictures;
    let store = &mut app().board.store;
    store.known.retain(|(data, _)| all.iter().any(|one| Arc::ptr_eq(&one.data, data)));
    let mut open = false;
    let shown = all.iter().map(|one| match store.known.iter().find(|(data, _)| Arc::ptr_eq(&one.data, data)) {
        Some((_, bitmap)) => bitmap.clone(),
        None => {
            open = true;
            None
        }
    }).collect();
    store.open = open;
    Arc::new(shown)
}

/// Reads the next one. `false` if there is none.
pub fn step() -> bool {
    let a = app();
    if !a.board.store.open {
        return false;
    }
    let all = &app().sheet().pictures;
    let known = &mut a.board.store.known;
    if let Some(next) = all.iter().find(|one| !known.iter().any(|(data, _)| Arc::ptr_eq(&one.data, data))) {
        // Many pictures are kept smaller
        let side = match all.len() {
            0..=8 => 2048,
            9..=32 => 1024,
            _ => 512,
        };
        let bitmap = if known.len() < MOST { decode(&next.data).map(|b| Arc::new(b.reduced(side))) } else { None };
        known.push((next.data.clone(), bitmap));
    }
    a.board.pictures = read();
    a.board.dirty = true;
    true
}

fn decode(data: &[u8]) -> Option<Bitmap> {
    let info = libimage_client::probe(data)?;
    let count = info.width as u64 * info.height as u64;
    if count == 0 || count > MOST_PIXELS {
        return None;
    }
    let mut pixels = vec![0u32; count as usize];
    let mut scratch = vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(data, &mut pixels, &mut scratch).ok()?;
    Some(Bitmap { width: info.width as usize, height: info.height as usize, pixels })
}

/// Larger files are not inserted, and not given to other programs.
const LARGEST: usize = 32 << 20;
/// A new picture is not larger than this, in points.
const FIRST: (u32, u32) = (480, 360);
/// Smaller than this, in points, a picture cannot be caught again.
const LEAST: i32 = 16;
/// EMU of a pixel of the file, as other programs take it
const PIXEL: u64 = 9525;

fn chosen() -> Option<(usize, &'static Picture)> {
    let n = app().board.picture?;
    Some((n, app().sheet().pictures.get(n)?))
}

pub fn choose(picture: Option<usize>) {
    let a = app();
    if a.board.picture != picture {
        if picture.is_some() {
            crate::charts::choose(None);
        }
        a.board.picture = picture;
        moved();
    }
}

pub fn insert() {
    let a = app();
    let panel = ui::FilePanel { owner: a.win.id(), files: true, types: &[(t("Pictures"), "png,jpg,jpeg,gif,bmp,tif,tiff")], first_type: 1, ..Default::default() };
    let chosen = panel.run().pop();
    a.board.canvas.focus();
    let Some(path) = chosen else { return };
    let name = anyos_std::path::basename(&path);
    let mut about = [0u32; 7];
    let fits = anyos_std::fs::stat(&path, &mut about) == 0 && about[1] as usize <= LARGEST;
    let data = if fits { anyos_std::fs::read_to_vec(&path).unwrap_or_default() } else { Vec::new() };
    let info = kind(&data).and_then(|_| libimage_client::probe(&data)).filter(|i| i.width > 0 && i.height > 0 && i.width as u64 * i.height as u64 <= MOST_PIXELS);
    let Some(info) = info else {
        return question::complain(&tf("{} is no picture that can be inserted.", &[&name]));
    };
    let (width, height) = (info.width as u64, info.height as u64);
    // As large as it is, or smaller with the same sides
    let (most, high) = (FIRST.0 as u64, FIRST.1 as u64);
    let (wide, tall) = if width <= most && height <= high { (width, height) } else if width * high >= height * most { (most, (height * most / width).max(1)) } else { ((width * high / height).max(1), high) };
    let first = Corner { at: a.active(), ..Corner::default() };
    let last = a.sheet().moved(&first, ((wide * PIXEL) as u32, (tall * PIXEL) as u32));
    let stem = name.rsplit_once('.').map_or(name, |n| n.0);
    add(Picture { name: stem.into(), first, last, stays: Stays::Size, crop: [0; 4], data: data.into(), kept: None });
}

fn add(one: Picture) {
    let a = app();
    let count = a.sheet().pictures.len();
    a.doc.change_sheet(a.sheet, Area::cell(one.first.at), &mut |s| s.pictures.push(one.clone()));
    changed();
    choose(Some(count));
    a.board.canvas.focus();
}

pub fn delete() {
    let Some((n, one)) = chosen() else { return };
    let a = app();
    a.doc.change_sheet(a.sheet, Area::cell(one.first.at), &mut |s| {
        s.pictures.remove(n);
    });
    choose(None);
    changed();
}

/// `true` if a picture was under the pointer.
pub fn down(x: i32, y: i32, button: u32) -> bool {
    let a = app();
    let found = a.board.view.picture_at(a.sheet(), x, y, a.board.picture);
    choose(found.map(|f| f.0));
    if let Some((_, grip, b)) = found.filter(|_| button == 1) {
        a.drag = Drag::Picture(grip, (x, y), b);
    }
    found.is_some()
}

/// A corner keeps the relation of the sides.
fn pulled(grip: Grip, (dx, dy): (i32, i32), b: Box2) -> Box2 {
    let Grip::Corner { right, bottom } = grip else { return Box2::new(b.left + dx, b.top + dy, b.right + dx, b.bottom + dy) };
    let (width, height) = (b.width().max(1) as f64, b.height().max(1) as f64);
    let (wide, tall) = (width + if right { dx } else { -dx } as f64, height + if bottom { dy } else { -dy } as f64);
    let least = app().board.pixels(LEAST) as f64;
    let part = (wide / width).max(tall / height).max(least / width.min(height)).min(30_000.0 / width.max(height));
    let (wide, tall) = ((width * part + 0.5) as i32, (height * part + 0.5) as i32);
    let (left, right) = if right { (b.left, b.left + wide) } else { (b.right - wide, b.right) };
    let (top, bottom) = if bottom { (b.top, b.top + tall) } else { (b.bottom - tall, b.bottom) };
    Box2::new(left, top, right, bottom)
}

pub fn follow(grip: Grip, from: (i32, i32), b: Box2, x: i32, y: i32) {
    let a = app();
    a.board.pulled = Some(pulled(grip, (x - from.0, y - from.1), b));
    a.board.dirty = true;
}

pub fn up(grip: Grip, from: (i32, i32), b: Box2, x: i32, y: i32) {
    let a = app();
    a.board.pulled = None;
    a.board.dirty = true;
    // A click with an unsteady hand moves nothing
    if (x - from.0).abs().max((y - from.1).abs()) < 3 {
        return;
    }
    let to = pulled(grip, (x - from.0, y - from.1), b);
    let Some((n, one)) = chosen() else { return };
    let (first, last) = a.board.view.pulled_picture(one, [to.left - b.left, to.top - b.top, to.right - b.right, to.bottom - b.bottom]);
    a.doc.change_sheet(a.sheet, Area::cell(first.at), &mut |s| if let Some(one) = s.pictures.get_mut(n) {
        (one.first, one.last) = (first, last);
    });
    changed();
}

/// Copies the selected picture, for other programs as well.
pub fn take(cut: bool) {
    let a = app();
    let Some((n, one)) = chosen() else { return };
    let one = one.clone();
    ui::clipboard_set(if one.name.is_empty() { t("Picture") } else { &one.name });
    if let Some((kind, _)) = kind(&one.data).filter(|_| one.data.len() <= LARGEST) {
        let (width, height) = a.sheet().distance(&one.first, &one.last);
        // What was cut off is not given away
        let bitmap = a.board.pictures.get(n).and_then(Option::as_ref).filter(|_| one.crop != [0; 4]).map(|b| b.cut(one.crop));
        let uri = match bitmap {
            Some(b) => {
                let pixels: Vec<u32> = b.pixels.iter().map(|p| libsheetview::frame::mix(0xffff_ffff, *p, p >> 24)).collect();
                crate::picture::data_uri(b.width as u32, b.height as u32, &pixels)
            }
            None if one.crop != [0; 4] => Default::default(),
            None => crate::picture::file_uri(kind, &one.data),
        };
        if !uri.is_empty() {
            ui::clipboard_set_html(&alloc::format!("<img width=\"{}\" height=\"{}\" src=\"{}\">", width as u64 / PIXEL, height as u64 / PIXEL, uri));
        }
    }
    (a.clip, a.board.copied, a.chart_clip) = (None, None, None);
    a.picture_clip = Some((one, ui::clipboard_sequence()));
    if cut {
        delete();
    }
}

/// Puts the copied picture at the selected cell. `false` if none was copied.
pub fn paste() -> bool {
    let a = app();
    let Some((one, _)) = a.picture_clip.as_ref().filter(|c| c.1.is_some() && c.1 == ui::clipboard_sequence()) else { return false };
    let mut one = one.clone();
    let Some(part) = a.board.view.parts().pop() else { return true };
    let from = a.board.view.picture(&one, &part);
    // Over itself nobody would see it
    let to = a.board.view.place(Area::cell(a.active()));
    let (x, y) = if a.board.picture.is_some() { (from.left + from.width() / 12, from.top + from.height() / 12) } else { (to.left, to.top) };
    let (dx, dy) = (x - from.left, y - from.top);
    (one.first, one.last) = a.board.view.pulled_picture(&one, [dx, dy, dx, dy]);
    add(one);
    true
}

pub fn key(k: &ui::KeyEvent) -> bool {
    if app().board.picture.is_none() {
        return false;
    }
    match k.keycode {
        ui::KEY_DELETE | ui::KEY_BACKSPACE => delete(),
        ui::KEY_ESCAPE => choose(None),
        _ => {
            if !k.ctrl() && !k.shift() && !k.alt() {
                choose(None);
            }
            return false;
        }
    }
    true
}
