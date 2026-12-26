//! The picture behind all windows.
//!
//! Reading, decoding and scaling take long on a slow disk or a large screen.
//! `prepare` does that without the desktop, so that nothing has to wait for
//! it. `show` only exchanges the finished picture.

use anyos_std::{vec, Vec};

use super::{minipng, read_file_bounded, Desktop};
use crate::render::{acquire_lock, desktop_ref, release_lock, signal_render};

pub(crate) const DEFAULT: &str = "/media/wallpapers/bridge.png";
const MAX_FILE: usize = 8 * 1024 * 1024;
const MAX_PIXELS: usize = 4 * 1024 * 1024;

/// A picture in the size of the screen
pub(crate) struct Picture {
    width: u32,
    height: u32,
    pixels: Vec<u32>,
}

fn decode(data: &[u8]) -> Option<Picture> {
    if cfg!(target_arch = "aarch64") && data.starts_with(b"\x89PNG\r\n\x1a\n") {
        if let Some((pixels, width, height)) = minipng::decode_png_argb32(data) {
            return Some(Picture { width, height, pixels });
        }
    }
    let info = libimage_client::probe(data)?;
    let count = info.width as usize * info.height as usize;
    if count > MAX_PIXELS {
        return None;
    }
    let mut pixels = vec![0u32; count];
    let mut scratch = vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(data, &mut pixels, &mut scratch).ok()?;
    Some(Picture { width: info.width, height: info.height, pixels })
}

/// Read a picture and fit it to a screen of this size. Do not hold the lock
/// of the desktop meanwhile.
pub(crate) fn prepare(path: &str, width: u32, height: u32) -> Option<Picture> {
    if !path.starts_with('/') {
        return None;
    }
    let picture = decode(&read_file_bounded(path, MAX_FILE)?)?;
    if (picture.width, picture.height) == (width, height) {
        return Some(picture);
    }
    let mut pixels = vec![0u32; width as usize * height as usize];
    libimage_client::scale_image(
        &picture.pixels, picture.width, picture.height,
        &mut pixels, width, height, libimage_client::MODE_COVER,
    ).then_some(Picture { width, height, pixels })
}

impl Desktop {
    /// The path of the current picture
    fn wallpaper_name(&self) -> alloc::string::String {
        core::str::from_utf8(&self.wallpaper_path[..self.wallpaper_path_len])
            .ok().filter(|path| !path.is_empty()).unwrap_or(DEFAULT).into()
    }

    /// Show a prepared picture. If the screen has another size by now, it is
    /// asked for again.
    fn show_wallpaper(&mut self, path: &str, picture: Picture) {
        if path.len() < self.wallpaper_path.len() {
            self.wallpaper_path[..path.len()].copy_from_slice(path.as_bytes());
            self.wallpaper_path_len = path.len();
        }
        if (picture.width, picture.height) != (self.screen_width, self.screen_height) {
            self.wallpaper_pending = true;
            return;
        }
        if let Some(layer) = self.compositor.layer_pixels(self.bg_layer_id) {
            let n = layer.len().min(picture.pixels.len());
            layer[..n].copy_from_slice(&picture.pixels[..n]);
        }
        self.wallpaper_pixel_cache = picture.pixels;
        if self.soft_wallpaper {
            self.soften_wallpaper();
        }
        self.compositor.damage_all();
        anyos_std::println!("compositor: wallpaper loaded ('{}')", path);
    }

    /// Load the default picture at once. Only for the start of the desktop,
    /// when nobody can use it yet.
    pub(super) fn load_first_wallpaper(&mut self) {
        match prepare(DEFAULT, self.screen_width, self.screen_height) {
            Some(picture) => self.show_wallpaper(DEFAULT, picture),
            None => {
                self.draw_gradient_background();
                self.compositor.damage_all();
            }
        }
    }
}

/// Which picture to load
pub(crate) enum Choice<'a> {
    /// The current one again, for a new size of the screen
    Current,
    /// The one from the settings of the user. The default replaces a bad one.
    Saved(&'a str),
    /// A new one, which is saved if it can be shown
    New(&'a str),
}

/// Load a picture and show it. The desktop goes on meanwhile. Only the thread
/// for the disk calls this, so an older picture never replaces a newer one.
/// One of a user is dropped if their session ended meanwhile.
pub(crate) fn load(choice: Choice, session: u32) {
    acquire_lock();
    let desktop = unsafe { desktop_ref() };
    let (width, height) = (desktop.screen_width, desktop.screen_height);
    let limit = desktop.wallpaper_path.len();
    let current = desktop.wallpaper_name();
    release_lock();
    let path = match choice {
        Choice::Current => current.as_str(),
        Choice::Saved(path) if path == current => return,
        Choice::Saved(path) | Choice::New(path) => path,
    };
    let mut shown = path;
    let mut picture = if path.len() < limit { prepare(path, width, height) } else { None };
    if picture.is_none() && matches!(choice, Choice::Saved(_)) {
        shown = DEFAULT;
        picture = prepare(DEFAULT, width, height);
    }
    let Some(picture) = picture else { return };
    acquire_lock();
    if !matches!(choice, Choice::Current) && !crate::app::disk::is_current(session) {
        release_lock();
        return;
    }
    let desktop = unsafe { desktop_ref() };
    desktop.show_wallpaper(shown, picture);
    if matches!(choice, Choice::New(_)) {
        desktop.wallpaper_to_save = Some(path.into());
    }
    release_lock();
    signal_render();
}
