// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Small pictures of the sites on the start page. They are taken from front
//! pages on this computer and only kept for the tiles that are shown.

use alloc::{string::String, vec, vec::Vec};
use anyos_std::fs;
use libanyui_client as ui;
use ui::TilePicture;

/// Twice the size of a tile, for dense screens.
const WIDTH: u32 = 336;
const HEIGHT: u32 = 210;
const MARK: &[u8; 4] = b"SPV1";
const HEAD: usize = 12;
/// Pictures and fonts that arrive last should be in it.
const SETTLE_MS: u32 = 1200;

pub(super) struct Picture {
    pub pixels: Vec<u32>,
    pub w: u32,
    pub h: u32,
}

pub(super) fn folder() -> String {
    let mut path = libwebview::js::storage_folder();
    let end = path.trim_end_matches('/').len();
    path.truncate(end);
    path.push_str("-start");
    path
}

pub(super) fn make_folder() {
    fs::mkdir(&folder());
}

/// File names say nothing about the address, only the list does.
fn name(url: &str) -> String {
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    alloc::format!("{hash:016x}")
}

fn path(url: &str, kind: TilePicture) -> String {
    alloc::format!("{}/{}.{}", folder(), name(url), if kind == TilePicture::View { "view" } else { "icon" })
}

fn store(url: &str, kind: TilePicture, picture: &Picture) {
    let mut data = Vec::with_capacity(HEAD + picture.pixels.len() * 4);
    data.extend_from_slice(MARK);
    data.extend_from_slice(&picture.w.to_le_bytes());
    data.extend_from_slice(&picture.h.to_le_bytes());
    data.extend(picture.pixels.iter().flat_map(|pixel| pixel.to_le_bytes()));
    make_folder();
    let _ = fs::write_bytes(&path(url, kind), &data);
}

fn read(path: &str) -> Option<Picture> {
    let data = fs::read_to_vec(path).ok()?;
    let number = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let (w, h) = (number(4)?, number(8)?);
    if data[..4] != MARK[..] || w == 0 || w > WIDTH || h == 0 || h > WIDTH || data.len() != HEAD + (w * h * 4) as usize {
        return None;
    }
    let pixels = data[HEAD..].chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    Some(Picture { pixels, w, h })
}

/// The view of a site, else its symbol.
pub(super) fn load(url: &str) -> Option<(Picture, TilePicture)> {
    [TilePicture::View, TilePicture::Symbol].into_iter()
        .find_map(|kind| Some((read(&path(url, kind))?, kind)))
}

pub(super) fn delete(url: &str) {
    for kind in [TilePicture::View, TilePicture::Symbol] {
        fs::unlink(&path(url, kind));
    }
}

fn delete_where(gone: impl Fn(&str) -> bool) {
    let folder = folder();
    for file in fs::read_dir(&folder).into_iter().flatten() {
        if file.name.contains('.') && gone(&file.name) {
            fs::unlink(&alloc::format!("{folder}/{}", file.name));
        }
    }
}

pub(super) fn delete_all() {
    delete_where(|_| true);
}

/// Tiles that are no longer shown need no pictures.
pub(super) fn keep_only(urls: &[&str]) {
    let names: Vec<String> = urls.iter().map(|url| name(url)).collect();
    delete_where(|file| !names.iter().any(|name| file.starts_with(name.as_str())));
}

/// Take a picture of the page in a moment, if it is still there then.
pub(super) fn take_soon(index: usize) {
    let generation = crate::state().tabs[index].load_state.generation;
    let timer = alloc::rc::Rc::new(core::cell::Cell::new(0));
    let own = timer.clone();
    timer.set(ui::set_timer(SETTLE_MS, move || {
        crate::defer_kill_timer(own.replace(0));
        take(generation);
    }));
}

fn take(generation: u32) {
    let st = crate::state();
    // Closing an earlier tab may have shifted this one.
    let Some(index) = st.tabs.iter().position(|tab| tab.load_state.generation == generation
        && tab.preview_of.is_some()) else { return };
    let tab = &mut st.tabs[index];
    if tab.js_worker_busy {
        // The script owns the document. The password check needs it.
        return take_soon(index);
    }
    let (Some(url), Some(dom)) = (tab.preview_of.take(), tab.webview.dom()) else { return };
    // Scripts can replace the title after parsing. Keep the last good picture.
    if super::sites::waiting(&tab.page_title) || dom.find_title().as_deref().is_some_and(super::sites::waiting) {
        return;
    }
    // A script may have led on, to a page that is not for a picture.
    let shown = tab.current_url.as_ref().map(crate::ui::format_url);
    let front = shown.is_some_and(|url| super::sites::is_front(&url) && !libwebview::url_privacy::sign_in(&url));
    if !front || has_password(dom) {
        return delete(&url);
    }
    if tab.favicon_w > 0 && tab.favicon_w <= 64 && tab.favicon_h <= 64 {
        store(&url, TilePicture::Symbol, &Picture { pixels: tab.favicon_pixels.clone(), w: tab.favicon_w, h: tab.favicon_h });
    }
    // Only the visible tab is painted, and only its top is the front page.
    if index != st.active_tab || tab.not_opened.is_some() || tab.media.is_some() || tab.webview.scroll_view().scroll_offsets().1 != 0 {
        return;
    }
    let (w, h) = st.content_view.get_size();
    let scale = ui::theme::get_scale_factor();
    let (w, h) = (ui::dpi::scale_size(w, scale), ui::dpi::scale_size(h, scale));
    if w < WIDTH || h < HEIGHT {
        return;
    }
    let mut screen = vec![0xffff_ffff; w as usize * h as usize];
    tab.webview.snapshot_viewport_pixels(&mut screen, w as usize, h as usize, 0);
    // The top of the page in the shape of a tile.
    let used = (w * HEIGHT / WIDTH).min(h);
    let pixels = shrink(&screen, w as usize, used as usize);
    store(&url, TilePicture::View, &Picture { pixels, w: WIDTH, h: HEIGHT });
}

/// The average of all pixels behind each new one, so that text stays calm.
fn shrink(screen: &[u32], w: usize, h: usize) -> Vec<u32> {
    let (to_w, to_h) = (WIDTH as usize, HEIGHT as usize);
    let mut pixels = Vec::with_capacity(to_w * to_h);
    for y in 0..to_h {
        let rows = y * h / to_h..((y + 1) * h).div_ceil(to_h);
        for x in 0..to_w {
            let columns = x * w / to_w..((x + 1) * w).div_ceil(to_w);
            let count = (rows.len() * columns.len()) as u32;
            let mut sums = [0u32; 3];
            for row in rows.clone() {
                for &pixel in &screen[row * w + columns.start..row * w + columns.end] {
                    for (sum, shift) in sums.iter_mut().zip([16, 8, 0]) {
                        *sum += pixel >> shift & 255;
                    }
                }
            }
            pixels.push(0xff00_0000 | (sums[0] / count) << 16 | (sums[1] / count) << 8 | sums[2] / count);
        }
    }
    pixels
}

fn has_password(dom: &libwebview::dom::Dom) -> bool {
    (0..dom.nodes.len()).any(|node| dom.tag(node) == Some(libwebview::dom::Tag::Input)
        && dom.attr(node, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("password")))
}
