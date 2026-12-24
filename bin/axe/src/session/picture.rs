//! The picture of the app: shared memory and what changed in it.
use super::protocol::{event, word};
use super::{app, send};
use anyos_std::net::LxeBuffer;
use anyos_std::{fs, println, sys};
use core::sync::atomic::Ordering;
use libanyui_client::dpi;

pub(super) const MAX_EDGE: u32 = 8192;

pub(super) fn receive_buffer(data: &[u8]) -> Option<()> {
    let a = app();
    let (w, h) = (word(data, 0)?, word(data, 1)?);
    if a.descriptors.is_empty() {
        return None;
    }
    let fd = a.descriptors.remove(0);
    if !(1..=MAX_EDGE).contains(&w) || !(1..=MAX_EDGE).contains(&h) {
        fs::close(fd);
        return None;
    }
    a.buffer = Some((LxeBuffer::memory(fd, w as usize * h as usize * 4).ok()?, w, h));
    if a.closing {
        return Some(()); // No window any more.
    }
    if !a.canvas.set_pixel_size(w, h) {
        return None;
    }
    a.canvas.set_size(dpi::logical_size(w, a.scale), dpi::logical_size(h, a.scale));
    Some(())
}

/// The app takes the place of its icon.
pub(super) fn show() {
    let a = app();
    a.shown = true;
    a.label.set_visible(false);
    a.picture.set_visible(false);
    a.canvas.set_visible(true);
}

pub(super) fn receive_frame(data: &[u8]) -> Option<()> {
    let a = app();
    let (buffer, w, h) = a.buffer.as_ref()?;
    let [x, y, width, height] = [word(data, 2)?, word(data, 3)?, word(data, 4)?, word(data, 5)?];
    if x.checked_add(width)? > *w || y.checked_add(height)? > *h {
        return None;
    }
    if a.closing {
        return Some(());
    }
    let (target, stride) = (a.canvas.get_buffer(), a.canvas.get_stride() as usize);
    if target.is_null() || stride != *w as usize || a.canvas.get_height() != *h {
        return None;
    }
    for row in y as usize..(y + height) as usize {
        let start = row * stride + x as usize;
        // SAFETY: both have w * h pixels, the rectangle lies inside.
        let line = unsafe { core::slice::from_raw_parts_mut(target.add(start), width as usize) };
        for (pixel, source) in line.iter_mut().zip(&buffer.words()[start..]) {
            *pixel = source.load(Ordering::Relaxed);
        }
    }
    if a.frame == 0 {
        println!("AXE_WINDOW_READY {}x{}", w, h);
        a.first = sys::uptime_ms();
    }
    if !a.shown {
        // Most apps begin with an empty picture.
        let words = buffer.words();
        let color = words[0].load(Ordering::Relaxed);
        if words[..*w as usize * *h as usize].iter().any(|p| p.load(Ordering::Relaxed) != color) {
            show();
        }
    }
    a.frame = a.frame.wrapping_add(1).max(1);
    a.canvas.set_state(a.frame);
    send(event::FRAME_DONE, 0, 0, 0, 0);
    Some(())
}
