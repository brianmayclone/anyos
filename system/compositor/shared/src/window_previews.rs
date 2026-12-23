//! Titles and small pictures of application windows for the Dock. The Dock
//! owns the region and names the owners, the compositor fills it in once.
use anyos_std::ipc;
use core::sync::atomic::{AtomicU32, Ordering};

/// [command, dock_tid, region, owners, edge_w << 16 | edge_h] in device pixels.
pub const CMD_WINDOW_PREVIEWS: u32 = 0x1047;
pub const MAX_OWNERS: u32 = 64;
const MAX_EDGE: u32 = 512;
const TITLE_BYTES: usize = 128;
/// State, owner of the window in front.
const HEADER: usize = 2;
const ENTRY: usize = 3 + TITLE_BYTES / 4;

/// Words of a whole region, or None for dimensions out of range.
fn words(owners: u32, w: u32, h: u32) -> Option<usize> {
    ((1..=MAX_OWNERS).contains(&owners) && (1..=MAX_EDGE).contains(&w) && (1..=MAX_EDGE).contains(&h))
        .then(|| HEADER + owners as usize * stride(w, h))
}

/// One record: owner or title length, width, height, title, pixels.
fn stride(w: u32, h: u32) -> usize { ENTRY + (w * h) as usize }

fn title_end(title: &str) -> usize {
    let mut end = title.len().min(TITLE_BYTES);
    while !title.is_char_boundary(end) { end -= 1; }
    end
}

/// Size of a picture inside the card, never larger than the window itself.
#[allow(dead_code)]
pub fn fit(sw: u32, sh: u32, w: u32, h: u32) -> (u32, u32) {
    if sw == 0 || sh == 0 { return (0, 0); }
    if sw <= w && sh <= h { return (sw, sh); }
    let (sw, sh, wide, high) = (sw as u64, sh as u64, w as u64, h as u64);
    if sw * high >= sh * wide {
        (w, ((sh * wide / sw) as u32).max(1))
    } else {
        (((sw * high / sh) as u32).max(1), h)
    }
}

/// Average at most 4 x 4 samples per pixel. The cost depends on the picture
/// and not on the window, as the desktop is locked meanwhile.
#[allow(dead_code)]
pub fn shrink(src: &[u32], sw: u32, sh: u32, dst: &mut [u32], w: u32, h: u32) {
    if (sw as usize).checked_mul(sh as usize).is_none_or(|n| src.len() < n) { return; }
    for y in 0..h {
        for x in 0..w {
            let (mut a, mut r, mut g, mut b) = (0, 0, 0, 0);
            for i in 0..16u32 {
                let sx = ((x * 4 + i % 4) as u64 * 2 + 1) * sw as u64 / (w as u64 * 8);
                let sy = ((y * 4 + i / 4) as u64 * 2 + 1) * sh as u64 / (h as u64 * 8);
                let p = src[(sy * sw as u64 + sx) as usize];
                let alpha = p >> 24;
                a += alpha;
                r += (p >> 16 & 255) * alpha;
                g += (p >> 8 & 255) * alpha;
                b += (p & 255) * alpha;
            }
            let mix = |v: u32| if a == 0 { 0 } else { (v + a / 2) / a };
            dst[(y * w + x) as usize] = (a + 8) / 16 << 24 | mix(r) << 16 | mix(g) << 8 | mix(b);
        }
    }
}

#[allow(dead_code)]
pub struct Preview {
    pub title: alloc::string::String,
    pub width: u32,
    pub height: u32,
    pub pixels: alloc::vec::Vec<u32>,
}

/// A request in flight. Dropping it releases the region.
#[allow(dead_code)]
pub struct Request { shm: u32, map: *mut u32, owners: u32, w: u32, h: u32 }

#[allow(dead_code)]
impl Request {
    pub fn send(channel: u32, owners: &[u32], w: u32, h: u32) -> Option<Request> {
        let owners = &owners[..owners.len().min(MAX_OWNERS as usize)];
        let count = owners.len() as u32;
        let shm = ipc::shm_create(words(count, w, h)? as u32 * 4);
        if shm == 0 || shm == u32::MAX { return None; }
        let map = ipc::shm_map(shm);
        if map == 0 || map == u32::MAX {
            ipc::shm_destroy(shm);
            return None;
        }
        let map = map as *mut u32;
        for (i, tid) in owners.iter().enumerate() {
            unsafe { map.add(HEADER + i * stride(w, h)).write(*tid) };
        }
        ipc::evt_chan_emit(channel, &[CMD_WINDOW_PREVIEWS, anyos_std::process::getpid(), shm, count, w << 16 | h]);
        Some(Request { shm, map, owners: count, w, h })
    }

    /// The previews and the owner of the front window, 0 if there is none.
    /// None until the compositor has answered.
    pub fn poll(&self) -> Option<(alloc::vec::Vec<Preview>, u32)> {
        if unsafe { AtomicU32::from_ptr(self.map) }.load(Ordering::Acquire) == 0 { return None; }
        let len = words(self.owners, self.w, self.h)?;
        let all = unsafe { core::slice::from_raw_parts(self.map, len) };
        let previews = all[HEADER..].chunks_exact(stride(self.w, self.h)).map(|e| {
            let (w, h) = (e[1].min(self.w), e[2].min(self.h));
            let bytes = unsafe { core::slice::from_raw_parts(e[3..].as_ptr().cast::<u8>(), TITLE_BYTES) };
            let title = core::str::from_utf8(&bytes[..(e[0] as usize).min(TITLE_BYTES)]).unwrap_or("");
            Preview { title: title.into(), width: w, height: h, pixels: e[ENTRY..ENTRY + (w * h) as usize].to_vec() }
        }).collect();
        Some((previews, all[1]))
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        ipc::shm_unmap(self.shm);
        ipc::shm_destroy(self.shm);
    }
}

/// A window as the compositor sees it: title, width, height and pixels.
#[allow(dead_code)]
pub type Source<'a> = (&'a str, u32, u32, &'a [u32]);

/// Fill a region of the Dock. The dimensions come from the command alone,
/// so nothing the region holds can move a write out of it.
#[allow(dead_code)]
pub fn answer<'a>([_, dock, shm, owners, size]: [u32; 5], front: u32, window: impl Fn(u32) -> Option<Source<'a>>) {
    let (w, h) = (size >> 16, size & 0xffff);
    let Some(len) = words(owners, w, h) else { return };
    let addr = ipc::shm_map_transfer(shm, dock, len as u32 * 4);
    if addr == 0 { return; }
    let all = unsafe { core::slice::from_raw_parts_mut(addr as *mut u32, len) };
    let (state, entries) = all.split_at_mut(HEADER);
    for e in entries.chunks_exact_mut(stride(w, h)) {
        let source = window(e[0]);
        e[..3].fill(0);
        let Some((title, sw, sh, pixels)) = source else { continue };
        let end = title_end(title);
        unsafe { core::ptr::copy_nonoverlapping(title.as_ptr(), e[3..].as_mut_ptr().cast::<u8>(), end) };
        e[0] = end as u32;
        let (pw, ph) = fit(sw, sh, w, h);
        if pw > 0 && pixels.len() >= sw as usize * sh as usize {
            shrink(pixels, sw, sh, &mut e[ENTRY..], pw, ph);
            (e[1], e[2]) = (pw, ph);
        }
    }
    state[1] = front;
    unsafe { AtomicU32::from_ptr(state.as_mut_ptr()) }.store(1, Ordering::Release);
    ipc::shm_unmap(shm);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pictures_keep_their_shape_and_stay_inside_the_card() {
        for (sw, sh) in [(800, 600), (3840, 2160), (300, 1200), (1, 4000), (4000, 1), (60, 40)] {
            let (w, h) = fit(sw, sh, 144, 90);
            assert!((1..=144).contains(&w) && (1..=90).contains(&h));
            if sw > 200 && sh > 200 {
                assert!((w * sh).abs_diff(h * sw) <= sw.max(sh));
            }
        }
        assert_eq!(fit(60, 40, 144, 90), (60, 40));
        assert_eq!(fit(0, 40, 144, 90), (0, 0));
    }
    #[test]
    fn shrinking_averages_and_ignores_the_colour_of_clear_pixels() {
        let mut out = [0; 4];
        shrink(&[0xff204060; 64 * 64], 64, 64, &mut out, 2, 2);
        assert_eq!(out, [0xff204060; 4]);
        let half: Vec<u32> = (0..64).map(|i| if i % 8 < 4 { 0xff000000 } else { 0xffffffff }).collect();
        shrink(&half, 8, 8, &mut out[..1], 1, 1);
        assert!((0x78..=0x88).contains(&(out[0] & 255)));
        let clear: Vec<u32> = (0..64).map(|i| if i % 8 < 4 { 0x00ff0000 } else { 0xff0000ff }).collect();
        shrink(&clear, 8, 8, &mut out[..1], 1, 1);
        assert_eq!(out[0], 0x800000ff);
        shrink(&[1, 2], 8, 8, &mut out[..1], 1, 1);
        assert_eq!(out[0], 0x800000ff);
    }
    #[test]
    fn titles_end_between_characters_and_sizes_are_bounded() {
        assert_eq!(title_end("Terminal"), 8);
        let long = "ä".repeat(100);
        assert_eq!(title_end(&long), 128);
        assert_eq!(title_end(&("x".to_owned() + &long)), 127);
        assert!(words(0, 10, 10).is_none() && words(65, 10, 10).is_none());
        assert!(words(3, 0, 10).is_none() && words(3, 10, 513).is_none());
    }
}
