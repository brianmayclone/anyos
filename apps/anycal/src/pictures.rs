//! Reads the pictures of the shown sheet, one after the other, so that the window stays quick.
use crate::app;
use alloc::{sync::Arc, vec, vec::Vec};
use libsheetview::Bitmap;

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
