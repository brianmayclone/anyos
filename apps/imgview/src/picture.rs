//! Reading pictures, turning them, and finding the others in their folder.
use anyos_std::{vec, String, Vec};

pub struct Picture {
    pub pixels: Vec<u32>,
    pub w: usize,
    pub h: usize,
    pub format: &'static str,
    /// Some part lets the background through.
    pub clear: bool,
}

const ENDINGS: [&str; 9] = ["png", "jpg", "jpeg", "gif", "bmp", "ico", "webp", "tif", "tiff"];

pub fn load(path: &str) -> Result<Picture, &'static str> {
    let data = anyos_std::fs::read_to_vec(path).map_err(|_| "This file could not be read.")?;
    let unsupported = "This file is not a supported picture.";
    let info = libimage_client::probe(&data).ok_or(unsupported)?;
    let (w, h) = (info.width as usize, info.height as usize);
    let len = w.checked_mul(h).filter(|n| *n > 0).ok_or(unsupported)?;
    let mut pixels = vec![0u32; len];
    let mut scratch = vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(&data, &mut pixels, &mut scratch).map_err(|_| "This picture is damaged.")?;
    let clear = pixels.iter().any(|p| p >> 24 != 0xff);
    Ok(Picture { pixels, w, h, format: libimage_client::format_name(info.format), clear })
}

impl Picture {
    /// Turn by a quarter. The file stays as it is.
    pub fn turn(&mut self, clockwise: bool) {
        let (w, h) = (self.w, self.h);
        let mut turned = Vec::with_capacity(w * h);
        for y in 0..w {
            for x in 0..h {
                let (sx, sy) = if clockwise { (y, h - 1 - x) } else { (w - 1 - y, x) };
                turned.push(self.pixels[sy * w + sx]);
            }
        }
        (self.pixels, self.w, self.h) = (turned, h, w);
    }
}

/// The pictures in the folder of `path`, in the order of the Finder, and the
/// place of `path` among them.
pub fn neighbours(path: &str) -> (Vec<String>, usize) {
    let folder = path.rfind('/').map_or("", |at| &path[..at]);
    let mut all: Vec<String> = anyos_std::fs::read_dir(if folder.is_empty() { "/" } else { folder })
        .into_iter().flatten()
        .filter(|e| !e.is_dir() && !e.name.starts_with('.'))
        .filter(|e| e.name.rsplit_once('.').is_some_and(|(_, end)| ENDINGS.iter().any(|x| x.eq_ignore_ascii_case(end))))
        .map(|e| anyos_std::format!("{folder}/{}", e.name))
        .collect();
    all.sort_by_key(|p| p.to_lowercase());
    match all.iter().position(|p| p == path) {
        Some(at) => (all, at),
        None => (vec![path.into()], 0),
    }
}
