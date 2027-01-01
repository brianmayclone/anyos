//! Detail-page screenshots. One background worker reads a bounded cache or
//! contacts a known image source. Only the UI thread owns the visible list.
//! Leaving a page cancels queued work and discards any late response.

use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use anyos_std::{
    fs::{self, Read, Write},
    process::Thread,
    sys::uptime_ms,
};
use core::{
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, Ordering},
};
use libhttps::{Connection, Timeouts};
use libhttpwire::{
    request::Request,
    response::{head_end, Body, Head},
    url::Url,
};
use libimage_client as image;
use libtls::crypto::sha256::sha256;

const MAX_IMAGES: usize = 6;
const MAX_SIZE: usize = 3 * 1024 * 1024;
const MAX_HEAD: usize = 16 * 1024;
const TIME_LIMIT: u32 = 12_000;

struct Photo {
    host: String,
    bytes: Vec<u8>,
    thumbnail: Thumbnail,
}

struct Thumbnail {
    pixels: Vec<u32>,
    width: u32,
    height: u32,
}

// Source dimensions have already passed the image limits. Round the short
// side to the nearest pixel without enlarging small icons or cropping photos.
fn thumbnail_size(w: u32, h: u32) -> (u32, u32) {
    if w <= 224 && h <= 140 {
        (w, h)
    } else if w * 140 >= h * 224 {
        (224, ((h * 224 + w / 2) / w).max(1))
    } else {
        (((w * 140 + h / 2) / h).max(1), 140)
    }
}

impl Thumbnail {
    fn decode(bytes: &[u8], info: image::ImageInfo) -> Option<Self> {
        let (w, h) = (info.width, info.height);
        let mut pixels = Vec::new();
        pixels.try_reserve_exact((w * h) as usize).ok()?;
        pixels.resize((w * h) as usize, 0);
        let mut scratch = Vec::new();
        scratch
            .try_reserve_exact(info.scratch_needed as usize)
            .ok()?;
        scratch.resize(info.scratch_needed as usize, 0);
        image::decode(bytes, &mut pixels, &mut scratch).ok()?;
        drop(scratch);
        if !wanted() {
            return None;
        }
        let (width, height) = thumbnail_size(w, h);
        if (width, height) != (w, h) {
            let count = (width * height) as usize;
            let mut scaled = Vec::new();
            scaled.try_reserve_exact(count).ok()?;
            scaled.resize(count, 0);
            if !image::scale_image(&pixels, w, h, &mut scaled, width, height, image::MODE_SCALE) {
                return None;
            }
            pixels = scaled;
        }
        Some(Self {
            pixels,
            width,
            height,
        })
    }
}

#[derive(Default)]
pub struct Gallery {
    urls: Vec<String>,
    attempted: usize,
    thread: Option<Thread>,
    photos: Vec<Photo>,
    current: usize,
}

// The Store has one detail view. Thread::spawn takes a plain function pointer.
// A slot transfers ownership exactly once, never a reference into UI state.
static REQUEST: AtomicPtr<String> = AtomicPtr::new(ptr::null_mut());
static RESPONSE: AtomicPtr<Photo> = AtomicPtr::new(ptr::null_mut());
static WANTED: AtomicBool = AtomicBool::new(false);

fn wanted() -> bool {
    WANTED.load(Ordering::Acquire)
}

fn take<T>(slot: &AtomicPtr<T>) -> Option<T> {
    let p = slot.swap(ptr::null_mut(), Ordering::AcqRel);
    // SAFETY: only Box::into_raw pointers enter these slots. The swap grants
    // exclusive ownership to this caller.
    (!p.is_null()).then(|| unsafe { *Box::from_raw(p) })
}

impl Gallery {
    pub fn select(&mut self, urls: &[String]) {
        let mut selected = Vec::new();
        for url in urls.iter().take(24) {
            if allowed(url) && !selected.contains(url) {
                selected.push(url.clone());
                if selected.len() == MAX_IMAGES {
                    break;
                }
            }
        }
        if selected == self.urls {
            return;
        }
        self.clear();
        self.urls = selected;
        self.start();
    }

    pub fn clear(&mut self) {
        WANTED.store(false, Ordering::Release);
        self.urls.clear();
        self.attempted = 0;
        self.photos.clear();
        self.current = 0;
    }

    fn start(&mut self) {
        if self.thread.is_some() {
            return;
        }
        let Some(url) = self.urls.get(self.attempted) else {
            return;
        };
        self.attempted += 1;
        WANTED.store(true, Ordering::Release);
        REQUEST.store(Box::into_raw(Box::new(url.clone())), Ordering::Release);
        self.thread = Thread::spawn_with_stack(worker, 1024 * 1024, "store-photo").ok();
        if self.thread.is_none() {
            WANTED.store(false, Ordering::Release);
            drop(take(&REQUEST));
            self.attempted = self.urls.len();
        }
    }

    pub fn poll(&mut self) -> bool {
        if self
            .thread
            .as_mut()
            .and_then(|job| job.try_join())
            .is_none()
        {
            return false;
        }
        self.thread = None;
        drop(take(&REQUEST));
        let photo = take(&RESPONSE).filter(|_| wanted());
        let ready = photo.is_some();
        if let Some(photo) = photo {
            self.photos.push(photo);
        }
        self.start();
        ready
    }

    pub fn image(&self) -> Option<&[u8]> {
        self.photos.get(self.current).map(|p| p.bytes.as_slice())
    }
    pub fn thumbnail(&self, index: usize) -> (&[u32], u32, u32) {
        let thumb = &self.photos[index].thumbnail;
        (&thumb.pixels, thumb.width, thumb.height)
    }
    pub fn choose(&mut self, index: usize) {
        if index < self.count() {
            self.current = index;
        }
    }
    pub fn source(&self) -> &str {
        self.photos
            .get(self.current)
            .map_or("", |p| p.host.as_str())
    }
    pub fn index(&self) -> usize {
        self.current
    }
    // Reserve fixed thumbnail slots even when a download fails or is pending.
    pub fn slots(&self) -> usize {
        self.urls.len()
    }
    pub fn count(&self) -> usize {
        self.photos.len()
    }
    pub fn next(&mut self, forward: bool) {
        let n = self.count();
        if n != 0 {
            self.current = (self.current + if forward { 1 } else { n - 1 }) % n;
        }
    }
}

fn allowed(text: &str) -> bool {
    if text.len() > 2048 || !text.bytes().all(|b| b.is_ascii_graphic()) {
        return false;
    }
    let Some((host, rest)) = text
        .strip_prefix("https://")
        .and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let microsoft = matches!(
        host,
        "store-images.s-microsoft.com" | "store-images.microsoft.com"
    );
    if !query.is_empty()
        && (!microsoft
            || !query
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"&=-_.".contains(&c)))
    {
        return false;
    }
    if !path
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"/._-+~".contains(&c))
        || path.split('/').any(|p| matches!(p, "" | "." | ".."))
    {
        return false;
    }
    match host {
        "appstream.debian.org" => path.starts_with("media/bookworm/"),
        "screenshots.debian.net" => path.starts_with("screenshot/"),
        "f-droid.org" => path.starts_with("repo/"),
        "raw.githubusercontent.com" => path.starts_with("brianmayclone/anyos/"),
        _ => microsoft && path.starts_with("image/apps."),
    }
}

fn checked_info(bytes: &[u8]) -> Option<image::ImageInfo> {
    if !(bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\xff\xd8\xff")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")))
    {
        return None;
    }
    image::probe(bytes).filter(|info| {
        matches!(
            info.format,
            image::FMT_JPEG | image::FMT_PNG | image::FMT_WEBP
        ) && (1..=4096).contains(&info.width)
            && (1..=4096).contains(&info.height)
            && info.width * info.height <= 5_000_000
            && info.scratch_needed <= 24 * 1024 * 1024
    })
}

// Direct-mapped cache. Each of 16 slots holds at most 3 MiB plus a URL hash
// and content hash. A collision replaces the old slot, never another path.
fn cache_path(key: &[u8; 32]) -> String {
    format!("{}/photo-{:x}.bin", crate::feed::store(), key[0] % 16)
}

fn cached(path: &str, key: &[u8; 32]) -> Option<(Vec<u8>, image::ImageInfo)> {
    let mut st = [0; 7];
    if fs::lstat(path, &mut st) != 0 || st[0] != 0 || st[2] & 1 != 0 {
        return None;
    }
    let size = st[1] as usize;
    if !(65..=MAX_SIZE + 64).contains(&size) {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut header = [0; 64];
    if file.read(&mut header).ok()? != header.len() || &header[..32] != key {
        return None;
    }
    let mut data = vec![0; size - 64];
    let mut rest = data.as_mut_slice();
    while !rest.is_empty() {
        let n = file.read(rest).ok()?;
        if n == 0 || !wanted() {
            return None;
        }
        rest = rest.get_mut(n..)?;
    }
    if sha256(&data) != header[32..] {
        return None;
    }
    let info = checked_info(&data)?;
    Some((data, info))
}

fn save(path: &str, key: &[u8; 32], data: &[u8]) {
    let mut st = [0; 7];
    if fs::lstat(path, &mut st) == 0 && (st[0] != 0 || st[2] & 1 != 0) {
        return;
    }
    let folder = crate::feed::store();
    if let Some((parent, _)) = folder.rsplit_once('/') {
        fs::mkdir(parent);
    }
    fs::mkdir(&folder);
    // An interruption leaves a cache miss because the stored digest won't match.
    if let Ok(mut file) = fs::File::create(path) {
        let _ = file
            .write_all(key)
            .and_then(|_| file.write_all(&sha256(data)))
            .and_then(|_| file.write_all(data));
    }
}

fn worker() {
    let Some(text) = take(&REQUEST) else { return };
    if !wanted() || !allowed(&text) {
        return;
    }
    let Ok(url) = Url::parse(&text) else { return };
    let key = sha256(text.as_bytes());
    let path = cache_path(&key);
    let cached = cached(&path, &key);
    let downloaded = cached.is_none();
    let input = cached.or_else(|| {
        let data = fetch(&url)?;
        let info = checked_info(&data)?;
        Some((data, info))
    });
    if let Some((bytes, info)) = input.filter(|_| wanted()) {
        let Some(thumbnail) = Thumbnail::decode(&bytes, info) else {
            return;
        };
        if downloaded && wanted() {
            save(&path, &key, &bytes);
        }
        let photo = Photo {
            host: url.host,
            bytes,
            thumbnail,
        };
        RESPONSE.store(Box::into_raw(Box::new(photo)), Ordering::Release);
    }
}

fn fetch(url: &Url) -> Option<Vec<u8>> {
    let start = uptime_ms();
    let active = || wanted() && uptime_ms().wrapping_sub(start) < TIME_LIMIT;
    if !active() {
        return None;
    }
    let limits = Timeouts {
        resolve: 3500,
        connect: 4000,
        send: 3000,
        receive: 5000,
        total: TIME_LIMIT,
    };
    let mut conn = Connection::open(&url.host, 443, true, limits, wanted).ok()?;
    #[cfg(target_os = "none")]
    conn.enable_interruptible_reads();
    if !active() {
        return None;
    }
    let request = Request {
        method: "GET",
        url,
        headers: &[],
        foreign: false,
        defaults: vec![
            ("User-Agent", "anyOS Store/0.6".into()),
            ("Accept", "image/png,image/jpeg,image/webp".into()),
            ("Accept-Encoding", "identity".into()),
            ("Connection", "close".into()),
        ],
    };
    conn.send(request.head().as_bytes()).ok()?;
    let mut read = |buf: &mut [u8]| {
        if !active() || buf.is_empty() {
            return None;
        }
        let n = conn.read(buf);
        (active() && n > 0).then_some(n as usize)
    };
    let mut buf = vec![0; MAX_HEAD];
    let mut used = 0usize;
    let end = loop {
        let start = used.saturating_sub(4usize);
        used += read(&mut buf[used..])?;
        if let Some(n) = head_end(&buf[start..used]) {
            break start + n;
        }
    };
    let head = Head::parse(&buf[..end])?;
    // Never follow a redirect outside the image URL supplied by the catalog.
    if head.status != 200
        || head
            .values("content-encoding")
            .any(|v| !v.eq_ignore_ascii_case("identity"))
        || head.values("transfer-encoding").count() > 1
        || head.value("transfer-encoding").is_some_and(|v| {
            !v.eq_ignore_ascii_case("chunked") || head.value("content-length").is_some()
        })
    {
        return None;
    }
    let mut body = head.body("GET")?;
    let mut data = Vec::new();
    match &body {
        Body::Length(n) if (1..=MAX_SIZE as u64).contains(n) => {
            data.try_reserve_exact(*n as usize).ok()?
        }
        Body::Chunks(_) => (),
        _ => return None,
    }
    let mut input = &buf[end..used];
    let mut decoded = Vec::with_capacity(MAX_HEAD);
    let mut wire = 0;
    loop {
        wire += input.len();
        if wire > MAX_SIZE + 256 * 1024 {
            return None;
        }
        decoded.clear();
        body.feed(input, &mut decoded)?;
        if decoded.len() > MAX_SIZE - data.len() {
            return None;
        }
        data.try_reserve(decoded.len()).ok()?;
        data.extend_from_slice(&decoded);
        if body.done() {
            return Some(data);
        }
        let n = read(&mut buf)?;
        input = &buf[..n];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previews_fit_landscape_and_portrait() {
        assert_eq!(thumbnail_size(1920, 1080), (224, 126));
        assert_eq!(thumbnail_size(1080, 1920), (79, 140));
        assert_eq!(thumbnail_size(1600, 1000), (224, 140));
        assert_eq!(thumbnail_size(400, 400), (140, 140));
        assert_eq!(thumbnail_size(32, 24), (32, 24));
        assert_eq!(thumbnail_size(1, 4096), (1, 140));
        assert_eq!(thumbnail_size(4096, 1), (224, 1));
    }

    #[test]
    fn restrict_sources_and_paths() {
        assert!(allowed(
            "https://appstream.debian.org/media/bookworm/main/f/foo/screenshot.png"
        ));
        assert!(allowed(
            "https://store-images.s-microsoft.com/image/apps.123?mode=scale&w=800"
        ));
        for bad in [
            "http://f-droid.org/repo/a.png",
            "https://f-droid.org@evil.example/repo/a.png",
            "https://f-droid.org/repo/../foo",
            "https://f-droid.org/repo/%2e%2e/foo",
            "https://raw.githubusercontent.com/other/anyos/file",
            "https://screenshots.debian.net/screenshot/foo\r\nX: y",
        ] {
            assert!(!allowed(bad));
        }
    }
}
