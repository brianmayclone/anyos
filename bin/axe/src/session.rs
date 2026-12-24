//! The desktop window of one Android app. The app runs as an ordinary Linux
//! process in its own container and shares its picture through memory. All it
//! sends is untrusted: sizes are checked, texts are only shown.
use crate::folders::{self, Folders};
use crate::library::{self, Library};
use crate::camera::{self, Camera};
use crate::microphone::{Microphone, News};
use crate::nearby::{self, Nearby};
use crate::running::Running;
use anyos_std::i18n::{t, tf};
use anyos_std::net::{LxeBuffer, LxeStream, LXE_MAX_FDS};
use anyos_std::{format, fs, println, process, sys, vec, String, Vec};
use core::sync::atomic::{AtomicBool, Ordering};
use libanyui_client::{self as ui, dpi, Widget};

pub static ARM64: AtomicBool = AtomicBool::new(false);

pub const ROOTFS: &str = "/System/var/lxe/rootfs";
pub const BASE: &str = "/opt/axe";
const MAX_EDGE: u32 = 8192;
const MAX_MESSAGE: usize = 1 << 20;
/// Notifications an app can show at once. It gets one more every few seconds.
const MAX_NOTICES: u32 = 5;
const NOTICE_MS: u32 = 4_000;
/// Edge of the icon while an app starts.
const PICTURE: u32 = 96;
/// After this time a start is slow enough to say so.
const SLOW_MS: u32 = 12_000;
/// An app may really show one plain color. The icon stays this long at most.
const PLAIN_MS: u32 = 3_000;

mod event {
    pub const POINTER: i32 = 1;
    pub const KEY: i32 = 2;
    pub const RESIZE: i32 = 3;
    pub const CLOSE: i32 = 4;
    pub const FOCUS: i32 = 5;
    pub const SCROLL: i32 = 6;
    pub const BACK: i32 = 7;
    pub const TEXT: i32 = 8;
    pub const CLIP: i32 = 9;
    pub const NETWORK: i32 = 10;
    pub const FILE: i32 = 11;
    pub const ANSWER: i32 = 12;
    pub const SOUND: i32 = 13;
    pub const NEARBY: i32 = 14;
    pub const PICTURE: i32 = 15;
    pub const OPEN: i32 = 16;
    pub const FRAME_DONE: i32 = 100;
}
mod message {
    pub const FRAME: u32 = 1;
    pub const TITLE: u32 = 2;
    pub const TOAST: u32 = 3;
    pub const OPEN_URL: u32 = 4;
    pub const CLIPBOARD: u32 = 5;
    pub const IME: u32 = 6;
    pub const FAILED: u32 = 8;
    pub const ICON: u32 = 9;
    pub const SHAPE: u32 = 10;
    pub const BUFFER: u32 = 11;
    pub const PICK: u32 = 12;
    pub const OPENS: u32 = 13;
    pub const FOLDER: u32 = 15;
    pub const RECORD: u32 = 16;
    pub const NEARBY: u32 = 17;
    pub const NOTIFY: u32 = 18;
    pub const SHARED: u32 = 19;
    pub const CAMERA: u32 = 20;
}

/// The app asks the user for files.
struct Wish {
    request: i32,
    save: bool,
    /// The app may change the files.
    change: bool,
    many: bool,
    folder: bool,
    kinds: String,
    name: String,
}

struct State {
    window: ui::Window,
    canvas: ui::Canvas,
    /// Shown until the app has drawn something.
    picture: ui::ImageView,
    label: ui::Label,
    stream: Option<LxeStream>,
    output: Vec<u8>,
    input: Vec<u8>,
    descriptors: Vec<u32>,
    buffer: Option<(LxeBuffer, u32, u32)>,
    icon: Option<crate::dock_icon::Published>,
    title: String,
    /// From the package. The app cannot change it.
    name: String,
    microphone: Microphone,
    camera: Camera,
    nearby: Nearby,
    library: Library,
    /// Small picture of the app for its notifications.
    badge: Option<[u32; 256]>,
    /// How many notifications the app may still show, and since when it waits for one more.
    notices: (u32, u32),
    package: String,
    /// How often the app changed which files it takes.
    changes: u32,
    /// Files from further starts of the app.
    requests: Vec<String>,
    running: Option<Running>,
    failure: String,
    clipboard: String,
    scale: u32,
    wheel: i32,
    frame: u32,
    /// When the first frame came, and whether the frames are visible.
    first: u32,
    shown: bool,
    pressed: bool,
    typing: bool,
    closing: bool,
    gone: bool,
    wishes: Vec<Wish>,
    folders: Folders,
}
anyos_std::global_app_state!(State);

fn send(kind: i32, a: i32, b: i32, c: i32, d: i32) {
    let output = &mut app().output;
    for value in [kind, a, b, c, d, 0, 0, 0] {
        output.extend_from_slice(&value.to_le_bytes());
    }
}

fn pointer(action: i32, x: i32, y: i32) {
    let scale = app().scale as i32;
    send(event::POINTER, action, x * scale / 100, y * scale / 100, 0);
}

/// Android key code for keys that do not produce text.
fn special(code: u32) -> Option<i32> {
    Some(match code {
        ui::KEY_ENTER => 66,
        ui::KEY_BACKSPACE => 67,
        ui::KEY_TAB => 61,
        ui::KEY_UP => 19,
        ui::KEY_DOWN => 20,
        ui::KEY_LEFT => 21,
        ui::KEY_RIGHT => 22,
        ui::KEY_DELETE => 112,
        ui::KEY_HOME => 122,
        ui::KEY_END => 123,
        ui::KEY_PAGE_UP => 92,
        ui::KEY_PAGE_DOWN => 93,
        ui::KEY_F1..=ui::KEY_F12 => 131 + (code - ui::KEY_F1) as i32,
        _ => return None,
    })
}

/// Android key code of a character on the main block.
fn plain(key: &ui::KeyEvent) -> Option<i32> {
    let c = match (char::from_u32(key.char_code), key.keycode) {
        // With Ctrl held the character can be a control code.
        (Some(c), _) if c > ' ' => c,
        (_, ui::KEY_SPACE) => ' ',
        (_, code) => char::from_u32(code).filter(|c| c.is_ascii())?,
    };
    Some(match c.to_ascii_lowercase() {
        c @ 'a'..='z' => 29 + c as i32 - 'a' as i32,
        c @ '0'..='9' => 7 + c as i32 - '0' as i32,
        ' ' => 62,
        _ => return None,
    })
}

fn key(key: &ui::KeyEvent, action: i32) {
    if key.keycode == ui::KEY_ESCAPE {
        if action == 0 {
            send(event::BACK, 0, 0, 0, 0);
        }
        return;
    }
    let mut meta = 0;
    for (held, bits) in [(key.shift(), 0x41), (key.alt(), 0x12), (key.ctrl(), 0x3000)] {
        if held {
            meta |= bits;
        }
    }
    let shortcut = key.ctrl() && !key.alt();
    let code = special(key.keycode).or_else(|| (shortcut || !app().typing).then(|| plain(key)).flatten());
    if let Some(code) = code {
        if shortcut && action == 0 {
            offer_clipboard();
        }
        send(event::KEY, action, code, meta, 0);
    } else if let Some(c) = char::from_u32(key.char_code).filter(|c| action == 0 && !c.is_control()) {
        send(event::TEXT, c as i32, 0, 0, 0);
    }
}

/// Text copied elsewhere becomes available to the app that has the focus.
fn offer_clipboard() {
    let mut bytes = vec![0; 65536];
    let length = (ui::clipboard_get(&mut bytes) as usize).min(bytes.len());
    let Ok(text) = core::str::from_utf8(&bytes[..length]) else { return };
    if text != app().clipboard {
        app().clipboard = String::from(text);
        send(event::CLIP, length as i32, 0, 0, 0);
        app().output.extend_from_slice(text.as_bytes());
    }
}

fn flush() {
    let a = app();
    while !a.output.is_empty() {
        let Some(stream) = &a.stream else { return };
        let written = stream.write(&a.output);
        if written <= 0 {
            return; // Busy. A closed connection shows up while reading.
        }
        a.output.drain(..written as usize);
    }
}

/// Pass on what the microphone hears. An app that does not read loses it.
fn listen() {
    let mut sound = [0; 4096];
    while app().output.len() < 65536 {
        let a = app();
        match a.microphone.poll(&a.name, &mut sound) {
            Some(News::Sound(n)) => {
                send(event::SOUND, n as i32, 0, 0, 0);
                a.output.extend_from_slice(&sound[..n]);
            }
            Some(News::Ended(unavailable)) => {
                send(event::SOUND, 0, 0, 0, 0);
                if unavailable {
                    anyos_std::ui::window::show_notification(&a.name, t("There is no free microphone for this app."), 3000);
                }
            }
            None => return,
        }
    }
}

/// Pass on what the camera sees. An app that does not read misses pictures.
fn watch() {
    let a = app();
    if a.output.len() >= 65536 {
        return;
    }
    a.camera.poll(&a.name, |news| match news {
        camera::News::Picture { data, format, width, height } => {
            send(event::PICTURE, data.len() as i32, format as i32, width as i32, height as i32);
            app().output.extend_from_slice(data);
        }
        camera::News::Ended(why) => {
            send(event::PICTURE, 0, 0, why as i32, 0);
            if why == camera::UNAVAILABLE {
                anyos_std::ui::window::show_notification(&app().name, t("There is no free camera for this app."), 3000);
            }
        }
    });
}

/// Tell the app about wireless networks, as far as the user allows it.
fn look_around() {
    while let Some((request, list)) = app().library.poll() {
        reply(request, list, None);
    }
    while let Some((state, list)) = app().nearby.poll() {
        send(event::NEARBY, list.len() as i32, state, 0, 0);
        app().output.extend_from_slice(&list);
    }
}

fn word(data: &[u8], index: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(index * 4..index * 4 + 4)?.try_into().ok()?))
}

fn receive_buffer(data: &[u8]) -> Option<()> {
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

/// Icon of a notification from one with 128 x 128 pixels.
fn badge(data: &[u8]) -> [u32; 256] {
    core::array::from_fn(|i| {
        let (x, y) = (i % 16 * 8, i / 16 * 8);
        let mut sum = [0u32; 4];
        for at in (0..64).map(|p| ((y + p / 8) * 128 + x + p % 8) * 4) {
            let alpha = data[at + 3] as u32;
            for c in 0..3 {
                sum[c] += data[at + c] as u32 * alpha;
            }
            sum[3] += alpha;
        }
        let color = |c: usize| sum[c] / sum[3].max(1);
        (sum[3] / 64) << 24 | color(2) << 16 | color(1) << 8 | color(0)
    })
}

/// The beginning of a text in at most `limit` bytes.
fn short(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return String::from(text);
    }
    let end = (0..=limit - 3).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    format!("{}…", text[..end].trim_end())
}

/// A notification of the app. The title is always its verified name, so that
/// it cannot pretend to be another one or the system.
fn notify(text: &str) {
    let a = app();
    let now = sys::uptime_ms();
    if a.notices.0 == MAX_NOTICES {
        a.notices.1 = now;
    }
    let more = now.wrapping_sub(a.notices.1) / NOTICE_MS;
    a.notices.0 = (a.notices.0 + more).min(MAX_NOTICES);
    a.notices.1 = a.notices.1.wrapping_add(more * NOTICE_MS);
    if a.notices.0 == 0 || text.trim().is_empty() {
        return;
    }
    a.notices.0 -= 1;
    ui::show_notification(&short(&a.name, 64), &short(text.trim(), 128), a.badge.as_ref(), 5000);
}

/// The app takes the place of its icon.
fn show() {
    let a = app();
    a.shown = true;
    a.label.set_visible(false);
    a.picture.set_visible(false);
    a.canvas.set_visible(true);
}

fn receive_frame(data: &[u8]) -> Option<()> {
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

/// One line without control characters.
fn text(data: &[u8], limit: usize) -> String {
    String::from_utf8_lossy(data).chars().map(|c| if c.is_control() { ' ' } else { c }).take(limit).collect()
}

fn handle(kind: u32, data: &[u8]) -> Option<()> {
    let a = app();
    match kind {
        message::BUFFER => receive_buffer(data)?,
        message::FRAME => receive_frame(data)?,
        message::TITLE => {
            let title = text(data, 80);
            if !title.trim().is_empty() {
                a.window.set_title(&title);
                if a.title.is_empty() || a.frame == 0 {
                    a.title = title;
                }
            }
        }
        message::TOAST => anyos_std::ui::window::show_notification(&a.title, &text(data, 200), 3000),
        message::OPEN_URL => {
            let url = text(data, 200);
            if (url.starts_with("https://") || url.starts_with("http://")) && !url.contains(' ') {
                process::launch_app_async("/Applications/Surf.app", &format!("Surf {}", url));
            }
        }
        message::CLIPBOARD => {
            if let Ok(text) = core::str::from_utf8(data) {
                a.clipboard = String::from(text);
                ui::clipboard_set(text);
            }
        }
        message::RECORD => a.microphone.want(data == b"1"),
        message::CAMERA => a.camera.want(data == b"1"),
        message::NEARBY if data == b"ask" => {
            if a.nearby.ask() {
                nearby::question(&a.name, |yes| app().nearby.answer(yes));
            }
        }
        message::NOTIFY => notify(&text(data, 200)),
        message::OPENS if a.changes < 20 => {
            a.changes += 1;
            if let Some(store) = libaxe::store_dir() {
                let (opens, shares) = accepted(data);
                crate::store::desktop::accept(&store, &a.package, &opens, &shares);
            }
        }
        message::NEARBY => a.nearby.search(),
        message::SHARED => {
            let news = if data == b"text" { "The text is in the clipboard." } else { "The file could not be shared." };
            anyos_std::ui::window::show_notification(&a.title, t(news), 3000);
        }
        message::IME => a.typing = data == b"1",
        message::FAILED => a.failure = text(data, 300),
        message::ICON if data.len() == 128 * 128 * 4 => {
            a.icon = crate::dock_icon::publish(128, 128, data);
            a.badge = Some(badge(data));
            if !a.shown && !a.closing {
                let pixels: Vec<u32> = data.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]])).collect();
                a.picture.set_pixels(&pixels, 128, 128);
            }
        }
        message::SHAPE => reshape(data == b"wide"),
        message::PICK if a.wishes.len() < 4 => {
            let flags = word(data, 1)?;
            let (kinds, name) = core::str::from_utf8(&data[8..]).ok()?.split_once('\x1f')?;
            let plain = |c: char| c.is_ascii_alphanumeric() || ",-_+".contains(c);
            a.wishes.push(Wish {
                request: word(data, 0)? as i32,
                save: flags & 1 != 0,
                many: flags & 2 != 0,
                change: flags & 8 != 0,
                folder: flags & 4 != 0,
                kinds: kinds.chars().filter(|c| plain(*c)).take(4096).collect(),
                name: name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).take(120).collect(),
            });
        }
        message::FOLDER => {
            let asked = folders::Request::from(data)?;
            match asked.operation {
                folders::LIBRARY => {
                    if let Some(kind) = a.library.want(asked.request, asked.argument) {
                        library::question(kind, &a.name, move |yes| app().library.answer(kind, yes));
                    }
                }
                folders::READ => {
                    let file = a.library.open(asked.below);
                    reply(asked.request, file.map(|_| String::new()), file);
                }
                _ => {
                    let answer = a.folders.answer(&asked);
                    reply(answer.request, answer.ok.then_some(answer.text), answer.file);
                }
            }
        }
        _ => {}
    }
    Some(())
}

/// Logical position and size of the usable part of the screen.
fn work_area(scale: u32) -> (u32, u32, u32, u32) {
    let (mut w, mut h) = (0, 0);
    libsyscall::screen_size(&mut w, &mut h);
    let (w, h) = (dpi::logical_size(w, scale), dpi::logical_size(h, scale));
    anyos_std::display::primary_work_area(w, h).unwrap_or((0, 0, w, h))
}

/// Size of the window for an upright app or for one in landscape.
fn shape(wide: bool, (_, _, w, h): (u32, u32, u32, u32)) -> (u32, u32) {
    let h = h.saturating_sub(40).max(320);
    if !wide {
        return (420.min(w), 800.min(h));
    }
    let w = 1120.min(w.saturating_sub(40)).min(h * 16 / 9).max(320);
    (w, w * 9 / 16)
}

/// The language of the system as Android names it. The time zone tells the country.
fn locale() -> &'static str {
    let zone = anyos_std::timezone::system_id();
    match (anyos_std::i18n::lang(), zone.as_str()) {
        ("de", "Europe/Vienna") => "de-AT",
        ("de", "Europe/Zurich") | ("gsw", _) => "de-CH",  // Hardly an app speaks Swiss German.
        ("de", _) => "de-DE",
        ("fr", "Europe/Zurich") => "fr-CH",
        ("fr", _) => "fr-FR",
        ("it", "Europe/Zurich") => "it-CH",
        ("it", _) => "it-IT",
        (_, "Europe/London") => "en-GB",
        _ => "en-US",
    }
}

/// The app asks for the other orientation. The middle of the window stays.
fn reshape(wide: bool) {
    let a = app();
    if a.closing {
        return;
    }
    let (w, h) = a.window.get_size();
    if wide == (w > h) {
        return;
    }
    let area = work_area(a.scale);
    let (nw, nh) = shape(wide, area);
    let (x, y) = a.window.get_position();
    let inside = |at: i32, old: u32, new: u32, start: u32, room: u32| {
        (at + (old as i32 - new as i32) / 2).min((start + room) as i32 - new as i32).max(start as i32)
    };
    a.window.move_to(inside(x, w, nw, area.0, area.2), inside(y, h, nh, area.1, area.3.saturating_sub(40)));
    a.window.resize(nw, nh);
    resized();
}

/// Handle everything the app has sent. None after it has gone.
fn receive() -> Option<bool> {
    let a = app();
    let stream = a.stream.as_ref()?;
    let mut busy = false;
    let mut chunk = [0; 16384];
    while stream.available()? > 0 {
        let mut fds = [0; LXE_MAX_FDS];
        let (n, count) = stream.receive(&mut chunk, &mut fds).ok()?;
        if n == 0 {
            break;
        }
        a.descriptors.extend_from_slice(&fds[..count]);
        a.input.extend_from_slice(&chunk[..n]);
        busy = true;
    }
    let input = core::mem::take(&mut a.input);
    let mut rest = &input[..];
    while let (Some(kind), Some(length)) = (word(rest, 0), word(rest, 1)) {
        let length = length as usize;
        if length > MAX_MESSAGE {
            return None;
        }
        let Some(data) = rest.get(8..8 + length) else { break };
        handle(kind, data)?;
        rest = &rest[8 + length..];
    }
    a.input = rest.to_vec();
    Some(busy)
}

/// The icon in the middle of the window, the hint below it.
fn place(picture: &ui::ImageView, label: &ui::Label, w: u32, h: u32) {
    let top = (h as i32 - PICTURE as i32) / 2;
    picture.set_position((w as i32 - PICTURE as i32) / 2, top);
    label.set_position(0, top + PICTURE as i32 + 20);
    label.set_size(w, 24);
}

fn resized() {
    let a = app();
    let (w, h) = a.window.get_size();
    place(&a.picture, &a.label, w, h);
    if w > 0 && h > 0 {
        send(event::RESIZE, dpi::scale_size(w, a.scale) as i32, dpi::scale_size(h, a.scale) as i32, 0, 0);
    }
}

/// The file an app is opened with.
/// In front of files that are shared with an app instead of opened.
pub const SHARE: &str = "--share ";

struct Document {
    fd: u32,
    path: String,
    writable: bool,
}

impl Document {
    /// The files of a start: one to open, or several that are shared.
    fn all(file: Option<&str>) -> Result<Vec<Self>, String> {
        match (file, file.and_then(|file| file.strip_prefix(SHARE))) {
            (_, Some(files)) => files.split('\u{1f}').map(|path| Self::open(path, false)).collect(),
            (Some(file), None) => Ok(vec![Self::open(file, true)?]),
            _ => Ok(Vec::new()),
        }
    }

    /// A shared file is only read.
    fn open(path: &str, change: bool) -> Result<Self, String> {
        // Longer arguments do not reach this program.
        if path.is_empty() {
            return Err("The file path is too long. Move the file to a shorter path.".into());
        }
        let mut stat = [0; 7];
        if !path.starts_with('/') || fs::stat(path, &mut stat) != 0 || stat[0] != 0 {
            return Err("The file could not be opened.".into());
        }
        for (flags, writable) in [(fs::O_WRITE, true), (0, false)].into_iter().skip(!change as usize) {
            let fd = fs::open(path, flags);
            if fd != u32::MAX {
                return Ok(Self { fd, path: path.into(), writable });
            }
        }
        Err("The file could not be opened.".into())
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        fs::close(self.fd);
    }
}

/// Pass one chosen file, or the end of the choice.
fn offer(request: i32, file: Option<(u32, &str)>, writable: bool) {
    // The app learns the name and a number, never the place.
    let name = file.map_or(String::new(), |(_, path)| {
        format!("{}\x1f{}", app().folders.add_file(path, writable), path.rsplit('/').next().unwrap_or("file"))
    });
    pass([event::FILE, name.len() as i32, request, writable as i32], &name, file.map(|f| f.0));
}

/// Answer a request about files. No text means that it was refused.
fn reply(request: i32, text: Option<String>, file: Option<u32>) {
    let (ok, text) = (text.is_some(), text.unwrap_or_default());
    pass([event::ANSWER, text.len() as i32, request, ok as i32], &text, file);
    if let Some(fd) = file {
        fs::close(fd);
    }
}

/// Send an event with a text and perhaps an open file.
fn pass(head: [i32; 4], text: &str, file: Option<u32>) {
    // Everything before has to be on its way, a descriptor belongs to its event.
    for _ in 0..400 {
        flush();
        if app().output.is_empty() {
            break;
        }
        process::sleep(5);
    }
    let a = app();
    let Some(stream) = a.stream.as_ref().filter(|_| a.output.is_empty()) else { return };
    let mut bytes = Vec::new();
    for value in head.into_iter().chain([0; 4]) {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(text.as_bytes());
    for _ in 0..400 {
        // The rest of a long text goes out with the next events.
        let part = &bytes[..bytes.len().min(16384)];
        match stream.send(part, file.as_slice()) {
            n if n > 0 => {
                a.output.extend_from_slice(&bytes[(n as usize).min(bytes.len())..]);
                return;
            }
            -11 => process::sleep(5),
            code => {
                println!("AXE_FILE_NOT_SENT {}", code);
                return;
            }
        }
    }
}

/// Let the user choose. The app only ever sees the chosen files.
fn pick(wish: Wish) {
    // The app goes on meanwhile, and can end.
    let timer = ui::set_timer(10, || {
        if !app().gone && receive().is_none() {
            app().gone = true;
        }
        listen();
        flush();
        if app().gone || app().closing {
            ui::FilePanel::cancel();
        }
    });
    let what = if wish.folder { "Open a Folder for {}" } else if wish.save { "Save a File for {}" } else { "Open a File for {}" };
    let title = tf(what, &[&app().title]);
    let paths = ui::FilePanel {
        owner: app().window.id(),
        files: !wish.folder,
        folders: wish.folder,
        save: wish.save,
        many: wish.many,
        name: &wish.name,
        title: &title,
        kinds: &wish.kinds,
        ..Default::default()
    }.run();
    ui::kill_timer(timer);
    for path in paths.iter().take(if wish.many { 256 } else { 1 }) {
        if wish.folder {
            // The app may change everything in there.
            if path.trim_end_matches('/').is_empty() || path == "/System" || path.starts_with("/System/") {
                ui::MessageBox::show(ui::MessageBoxType::Alert, t("This folder belongs to anyOS. Choose another one for the app."), None);
                break;
            }
            let id = app().folders.add(path);
            let text = format!("{}\x1f{}", id, path.trim_end_matches('/').rsplit('/').next().unwrap_or("Folder"));
            pass([event::FILE, text.len() as i32, wish.request, 1], &text, None);
            break;
        }
        let flags = if wish.save { fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC } else { 0 };
        // Some apps want to work on the file, not only to read it.
        let write = if wish.change { fs::open(path, fs::O_WRITE) } else { u32::MAX };
        let fd = if write != u32::MAX { write } else { fs::open(path, flags) };
        if fd == u32::MAX {
            println!("AXE_FILE_NOT_OPENED");
            continue;
        }
        offer(wish.request, Some((fd, path)), wish.save || write != u32::MAX);
        fs::close(fd);
    }
    offer(wish.request, None, false);
}

fn connect_window() {
    let a = app();
    a.canvas.set_interactive(true);
    a.canvas.on_wheel(|delta| app().wheel = delta);
    a.canvas.on_mouse_down(|x, y, button| {
        let a = app();
        let scale = a.scale as i32;
        let delta = core::mem::take(&mut a.wheel);
        if delta != 0 {
            send(event::SCROLL, x * scale / 100, y * scale / 100, delta, 0);
        } else if button & 2 != 0 {
            send(event::BACK, 0, 0, 0, 0);
        } else if !a.pressed {
            a.pressed = true;
            pointer(0, x, y);
        }
    });
    a.canvas.on_mouse_up(|x, y, _| {
        if core::mem::take(&mut app().pressed) {
            pointer(1, x, y);
        }
    });
    a.canvas.on_mouse_move(|x, y| {
        if app().pressed {
            pointer(2, x, y);
        }
    });
    a.window.on_key_down(|event| key(event, 0));
    a.window.on_key_up(|event| key(event, 1));
    a.window.on_focus(|_| {
        offer_clipboard();
        send(event::FOCUS, 1, 0, 0, 0);
    });
    a.window.on_blur(|_| send(event::FOCUS, 0, 0, 0, 0));
    a.window.on_resize(|_| resized());
    a.window.on_close_request(|_| app().closing = true);
}

/// What the installer wants to know about a package.
pub struct Description {
    pub title: String,
    pub icon: Option<Vec<u8>>,
    /// Extensions of the files it can show, separated by commas, or `*`.
    pub opens: String,
    /// The same for files that are shared with it: one file, and several at once.
    pub shares: [String; 2],
}

/// Extensions of the files an app opens, and takes when they are shared with it.
fn accepted(data: &[u8]) -> (String, [String; 2]) {
    let mut lists = data.split(|b| *b == b'\n').map(|list| {
        list.iter().take(8192).map(|b| *b as char)
            .filter(|c| c.is_ascii_alphanumeric() || "*,-_+".contains(*c)).collect::<String>()
    });
    let mut next = || lists.next().unwrap_or_default();
    (next(), [next(), next()])
}

/// Read name, icon and file types of a package. Its own code does not run.
pub fn describe(package: &str, apk: &str) -> Result<Description, String> {
    let socket = format!("/tmp/axe-{}", process::getpid());
    let endpoint = format!("{ROOTFS}{socket}");
    fs::unlink(&endpoint);
    let listener = LxeStream::listen(&socket).map_err(|code| format!("The Android runtime is not reachable ({code})."))?;
    let args = format!(
        "{BASE}/tree /home/axe-{}/{package} {apk} {socket} 420 800 320 AXE_DESCRIBE=1",
        process::getuid()
    );
    let tid = process::lxe_spawn(&format!("{ROOTFS}{BASE}/enter"), &args);
    if tid == 0 || tid == u32::MAX {
        fs::unlink(&endpoint);
        return Err("The Android runtime is not installed.".into());
    }
    let (mut input, mut chunk) = (Vec::new(), [0; 16384]);
    let (mut stream, mut status) = (None::<LxeStream>, process::STILL_RUNNING);
    let start = sys::uptime_ms();
    loop {
        let ended = status != process::STILL_RUNNING;
        if stream.is_none() {
            stream = listener.accept().ok().flatten();
        }
        if let Some(stream) = &stream {
            while stream.available().is_some_and(|n| n > 0) && input.len() < MAX_MESSAGE {
                let mut fds = [0; LXE_MAX_FDS];
                let Ok((n, count)) = stream.receive(&mut chunk, &mut fds) else { break };
                fds[..count].iter().for_each(|fd| {
                    fs::close(*fd);
                });
                if n == 0 {
                    break;
                }
                input.extend_from_slice(&chunk[..n]);
            }
        }
        // Read once more after the end: the last message may still wait.
        if ended {
            break;
        }
        if sys::uptime_ms().wrapping_sub(start) > 60_000 {
            process::kill(tid);
        }
        process::sleep(5);
        status = process::try_waitpid(tid);
    }
    fs::unlink(&endpoint);
    let (mut title, mut icon, mut opens, mut shares, mut failure) = (String::new(), None, String::new(), <[String; 2]>::default(), String::new());
    let mut rest = &input[..];
    while let (Some(kind), Some(length)) = (word(rest, 0), word(rest, 1)) {
        let Some(data) = rest.get(8..).and_then(|r| r.get(..length as usize)) else { break };
        match kind {
            message::TITLE => title = String::from(text(data, 60).trim()),
            message::ICON if data.len() == 128 * 128 * 4 => icon = Some(data.to_vec()),
            message::OPENS => {
                (opens, shares) = accepted(data);
            }
            message::FAILED => failure = text(data, 300),
            _ => {}
        }
        rest = &rest[8 + length as usize..];
    }
    if status != 0 {
        println!("AXE_DESCRIBE {} {}", status, failure);
        return Err("Android cannot read this app.".into());
    }
    Ok(Description { title, icon, opens, shares })
}

/// The name server while there is a connection, 0 without one.
fn network() -> i32 {
    let mut config = [0; 24];
    if anyos_std::net::get_config(&mut config) != 0 || config[..4] == [0; 4] || config[22] == 0 {
        return 0;
    }
    i32::from_le_bytes([config[12], config[13], config[14], config[15]])
}

/// Show an app until it ends. The package was verified by the caller. `icon`
/// is an .ico file for the time until the app shows its own picture. The app
/// starts with the document `file`, if there is one, or with the files after
/// `--share `, which a character 31 separates.
pub fn run(package: &str, title: &str, apk: &str, icon: Option<&str>, file: Option<&str>) -> Result<(), String> {
    let _ = anyos_std::ui::window::compositor_channel();
    if !ui::init() {
        return Err("Display unavailable".into());
    }
    let shared = file.is_some_and(|file| file.starts_with(SHARE));
    let mut documents = Document::all(file)?;
    let Some(running) = Running::enter(package, file.unwrap_or(""))? else {
        println!("AXE_HANDED_OVER {}", package);
        return Ok(());
    };
    let scale = ui::theme::get_scale_factor();
    let area = work_area(scale);
    let ((w, h), wide) = (shape(false, area), shape(true, area));
    let window = ui::Window::new(title, -1, -1, w, h);
    window.set_min_size(280, 320);
    let canvas = ui::Canvas::new(w, h);
    canvas.set_visible(false);
    let picture = ui::ImageView::new(PICTURE, PICTURE);
    picture.set_scale_mode(ui::SCALE_FIT);
    let mut dock = None;
    if let Some(icon) = icon.and_then(|path| ui::Icon::from_ico_bytes(&fs::read_to_vec(path).ok()?, 128)) {
        picture.set_pixels(&icon.pixels, icon.width, icon.height);
        let bytes: Vec<u8> = icon.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        dock = crate::dock_icon::publish(icon.width, icon.height, &bytes);
    }
    let label = ui::Label::new(t("This is taking longer than usual."));
    label.set_text_align(ui::TEXT_ALIGN_CENTER);
    label.set_text_color(ui::theme::colors().text_secondary);
    label.set_visible(false);
    place(&picture, &label, w, h);
    window.add(&canvas);
    window.add(&picture);
    window.add(&label);

    let socket = format!("/tmp/axe-{}", process::getpid());
    let endpoint = format!("{ROOTFS}{socket}");
    fs::unlink(&endpoint);
    let listener = LxeStream::listen(&socket).map_err(|code| format!("Window connection failed ({code})"))?;
    let data = format!("/home/axe-{}", process::getuid());
    let mut online = network();
    let args = format!(
        "{BASE}/tree {data}/{package} {apk} {socket} {} {} {} +WIDE={}x{} +NETWORK={} +WIFI={} +LOCALE={} +TIMEZONE={}{}{}{}",
        dpi::scale_size(w, scale),
        dpi::scale_size(h, scale),
        160 * scale / 100,
        dpi::scale_size(wide.0, scale),
        dpi::scale_size(wide.1, scale),
        online,
        anyos_std::net::wifi_available() as u32,
        locale(),
        anyos_std::timezone::system_id(),
        if shared { " +OPEN=share" } else if !documents.is_empty() { " +OPEN=1" } else { "" },
        if ARM64.load(Ordering::Relaxed) { " +ARM64=1" } else { "" },
        anyos_std::camera::available().map_or(String::new(), |m| format!(" +CAMERA={}x{}", m.width, m.height))
    );
    let tid = process::lxe_spawn(&format!("{ROOTFS}{BASE}/enter"), &args);
    if tid == 0 || tid == u32::MAX {
        return Err("The Android runtime is not installed.".into());
    }
    unsafe {
        APP = Some(State {
            window,
            canvas,
            picture,
            label,
            stream: None,
            output: Vec::new(),
            input: Vec::new(),
            descriptors: Vec::new(),
            buffer: None,
            icon: dock,
            title: String::from(title),
            name: String::from(title),
            microphone: Microphone::default(),
            camera: Camera::default(),
            nearby: Nearby::default(),
            library: Library::default(),
            badge: None,
            notices: (MAX_NOTICES, 0),
            package: String::from(package),
            changes: 0,
            requests: Vec::new(),
            running: Some(running),
            failure: String::new(),
            clipboard: String::new(),
            scale,
            wheel: 0,
            frame: 0,
            first: 0,
            shown: false,
            pressed: false,
            typing: false,
            closing: false,
            gone: false,
            wishes: Vec::new(),
            folders: Folders::of(package),
        });
    }
    connect_window();
    // A timer, so that an open dialog does not hold up a second start.
    ui::set_timer(250, || {
        let a = app();
        if a.closing || a.gone {
            return;
        }
        for request in a.running.as_ref().map(Running::requests).unwrap_or_default() {
            ui::focus_by_tid(process::getpid());
            if !request.is_empty() && a.requests.len() < 8 {
                a.requests.push(request);
            }
        }
    });

    let mut status = process::STILL_RUNNING;
    let mut last = sys::uptime_ms();
    let (start, mut slow) = (last, false);
    let mut asked = None;
    let mut checked = last;
    loop {
        let open = ui::run_once();
        let a = app();
        if a.stream.is_none() && status == process::STILL_RUNNING {
            a.stream = listener.accept().ok().flatten();
        }
        let gone = a.gone || a.stream.is_some() && receive().map(|busy| if busy { last = sys::uptime_ms() }).is_none();
        listen();
        watch();
        look_around();
        flush();
        if !gone && !a.closing && a.stream.is_some() {
            if documents.is_empty() && !a.requests.is_empty() {
                // Checked by the start that asked for it.
                let request = a.requests.remove(0);
                documents = Document::all(Some(&request)).unwrap_or_default();
                if !documents.is_empty() {
                    send(event::OPEN, 1 + request.starts_with(SHARE) as i32, 0, 0, 0);
                }
            }
            if !documents.is_empty() {
                for document in documents.drain(..) {
                    offer(0, Some((document.fd, &document.path)), document.writable);
                }
                offer(0, None, false);
            }
        }
        if !gone && !a.closing && !a.wishes.is_empty() {
            pick(app().wishes.remove(0));
        }
        if status == process::STILL_RUNNING {
            status = process::try_waitpid(tid);
        }
        if gone || status != process::STILL_RUNNING {
            break;
        }
        let now = sys::uptime_ms();
        if !a.shown && !a.closing {
            if a.frame != 0 && now.wrapping_sub(a.first) > PLAIN_MS {
                show();
            } else if !slow && now.wrapping_sub(start) > SLOW_MS {
                slow = true;
                a.label.set_visible(true);
            }
        }
        if a.stream.is_some() && now.wrapping_sub(checked) > 2000 {
            checked = now;
            let server = network();
            if server != online {
                online = server;
                send(event::NETWORK, server, 0, 0, 0);
            }
        }
        if (a.closing || !open) && asked.is_none() {
            // The app saves its state before it ends by itself.
            send(event::CLOSE, 0, 0, 0, 0);
            flush();
            asked = Some(now);
            // Gone at once for the user, whatever the app still has to save.
            a.closing = true;
            a.window.destroy();
            if a.stream.is_none() {
                break;
            }
        }
        if asked.is_some_and(|since| now.wrapping_sub(since) > 6000) {
            break;
        }
        process::sleep(if now.wrapping_sub(last) < 500 { 2 } else { 8 });
    }
    app().stream = None;
    app().microphone.want(false);
    app().camera.want(false);
    for _ in 0..200 {
        if status != process::STILL_RUNNING {
            break;
        }
        process::sleep(5);
        status = process::try_waitpid(tid);
    }
    if status == process::STILL_RUNNING {
        process::kill(tid);
        process::waitpid(tid);
    }
    fs::unlink(&endpoint);
    let a = app();
    // The next start may begin while a message is still open here.
    a.running = None;
    for fd in a.descriptors.drain(..) {
        fs::close(fd);
    }
    println!("AXE_WINDOW_CLOSED {}", status);
    if asked.is_some() || status == 0 {
        return Ok(());
    }
    // The message takes the place of the app.
    a.window.destroy();
    // Its own words are for developers.
    if !a.failure.is_empty() {
        println!("AXE_FAILURE {}", a.failure);
    }
    Err("The app ended because of an error.".into())
}
