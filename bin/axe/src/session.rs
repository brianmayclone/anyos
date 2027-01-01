//! The desktop window of one Android app. The app runs as an ordinary Linux
//! process in its own container and shares its picture through memory. All it
//! sends is untrusted: sizes are checked, texts are only shown.
use crate::folders::{self, Folders};
use crate::library::{self, Library};
use crate::camera::Camera;
use crate::microphone::Microphone;
use crate::nearby::{self, Nearby};
use crate::running::Running;
use libaxe::bundle::State as Unpacking;
use anyos_std::{audio::Asker, i18n::t};
use anyos_std::net::{LxeBuffer, LxeStream, LXE_MAX_FDS};
use anyos_std::{format, fs, println, process, sys, Box, String, Vec};
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use libanyui_client::{self as ui, dpi};

mod awake;
mod characters;
mod describe;
mod devices;
mod files;
mod input;
mod layout;
mod notice;
mod picture;
mod protocol;
mod texts;
mod web;

pub use describe::{describe, Accepted, Description};
pub use files::SHARE;

use describe::accepted;
use devices::{listen, look_around, watch};
use files::{offer, pick, reply, Document, Wish};
use input::connect_window;
use layout::{place, reshape, shape, work_area, PICTURE};
pub use notice::{badge, Notices, NOTICE, SHOWN_MS};
use picture::{receive_buffer, receive_frame, show};
pub(crate) use protocol::{event, message, text, word, MAX_MESSAGE};

pub static ARM64: AtomicBool = AtomicBool::new(false);

pub const ROOTFS: &str = "/System/var/lxe/rootfs";
pub const BASE: &str = "/opt/axe";
/// After this time a start is slow enough to say so.
const SLOW_MS: u32 = 12_000;
/// An app may really show one plain color. The icon stays this long at most.
const PLAIN_MS: u32 = 3_000;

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
    notices: Notices,
    package: String,
    /// How often the app changed which files it takes.
    changes: u32,
    /// Files from further starts of the app.
    requests: Vec<String>,
    running: Option<Running>,
    failure: String,
    scale: u32,
    frame: u32,
    /// When the first frame came, and whether the frames are visible.
    first: u32,
    shown: bool,
    pressed: bool,
    typing: bool,
    awake: awake::Awake,
    closing: bool,
    gone: bool,
    texts: texts::Texts,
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

fn handle(kind: u32, data: &[u8]) -> Option<()> {
    let a = app();
    match kind {
        message::BUFFER => receive_buffer(data)?,
        message::FILES if !a.descriptors.is_empty() => crate::own::connect(a.descriptors.remove(0)),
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
        message::NOTIFY => a.notices.show(&a.name, a.badge.as_ref(), data),
        message::OPENS if a.changes < 20 => {
            a.changes += 1;
            if let Some(store) = libaxe::store_dir() {
                crate::store::desktop::accept(&store, &a.package, &accepted(data));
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
        message::AWAKE => {
            a.awake.want(core::str::from_utf8(data).ok()?.parse().ok()?);
            awake::tick();
        }
        message::WEB_TEXT => a.texts.want(),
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
        ("es", _) => "es-ES",
        ("pl", _) => "pl-PL",
        (_, "Europe/London") => "en-GB",
        _ => "en-US",
    }
}

/// Handle everything the app has sent. None after it has gone.
fn receive() -> Option<bool> {
    let a = app();
    let stream = a.stream.as_ref()?;
    let mut busy = false;
    let mut chunk = [0; 16384];
    // Parse after at most one maximum message plus its header, even if
    // the peer keeps the socket readable. Leave later bytes for the next pass.
    while a.input.len() < MAX_MESSAGE + 8 && stream.available()? > 0 {
        let mut fds = [0; LXE_MAX_FDS];
        let room = (MAX_MESSAGE + 8 - a.input.len()).min(chunk.len());
        let (n, count) = stream.receive(&mut chunk[..room], &mut fds).ok()?;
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

/// The name server while there is a connection, 0 without one.
pub fn network() -> i32 {
    let mut config = [0; 24];
    if anyos_std::net::get_config(&mut config) != 0 || config[..4] == [0; 4] || config[22] == 0 {
        return 0;
    }
    i32::from_le_bytes([config[12], config[13], config[14], config[15]])
}

/// What every app learns about the system.
pub fn system(online: i32) -> String {
    format!(
        "+NETWORK={online} +WIFI={} +LOCALE={} +TIMEZONE={}",
        anyos_std::net::wifi_available() as u32,
        locale(),
        anyos_std::timezone::system_id()
    )
}

/// The number behind `--notice `.
fn notice_of(file: &str) -> Option<u32> {
    file.strip_prefix(NOTICE)?.parse().ok()
}

/// Name and package of the only app of this process. It is written once, before
/// the app starts, and stays until the end.
static ASKER: AtomicPtr<String> = AtomicPtr::new(core::ptr::null_mut());

/// Whom the user is asked about when the app wants to record something.
pub fn asker() -> Asker<'static> {
    // SAFETY: null, or from the leaked box in `run`, which nobody changes.
    unsafe { ASKER.load(Ordering::Acquire).as_ref() }.map_or(Asker::Myself, |text| Asker::Named(text))
}

/// Show an app until it ends. Verify installed apps after acquiring the session lock. `icon`
/// is an .ico file for the time until the app shows its own picture. The app
/// starts with the document `file`, if there is one, or with the files after
/// `--share `, which a character 31 separates, or with one of its notifications.
pub fn run(package: &str, title: &str, apk: &str, icon: Option<&str>, file: Option<&str>) -> Result<(), String> {
    let _ = anyos_std::ui::window::compositor_channel();
    if !ui::init() {
        return Err("Display unavailable".into());
    }
    let shared = file.is_some_and(|file| file.starts_with(SHARE));
    let notice = file.and_then(notice_of).map_or(String::new(), |n| format!(" +NOTICE={n}"));
    let mut documents = Document::all(file)?;
    let Some(running) = Running::enter(package, file.unwrap_or(""))? else {
        println!("AXE_HANDED_OVER {}", package);
        return Ok(());
    };
    let installed = (apk == "installed").then(|| running.installed()).transpose()?;
    let title = installed.as_ref().map_or(title, |app| app.title.as_str());
    let source = installed.as_ref().map(|app| format!("installed:{}", app.parts));
    let apk = source.as_deref().unwrap_or(apk);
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

    let ready = crate::apps::wait_until_ready(|state| {
        label.set_text(&match state {
            Unpacking::Unpacking(percent) => format!("{} {percent} %", t("Preparing Android apps")),
            _ => t("Close the other Android apps to finish the update.").into(),
        });
        label.set_visible(true);
        ui::run_once()
    })?;
    if !ready {
        return Ok(()); // The user closed the window.
    }
    label.set_visible(false);
    label.set_text(t("This is taking longer than usual."));

    let socket = format!("/tmp/axe-{}", process::getpid());
    let endpoint = format!("{ROOTFS}{socket}");
    fs::unlink(&endpoint);
    let listener = LxeStream::listen(&socket).map_err(|code| format!("Window connection failed ({code})"))?;
    crate::apps::prepare_start()?;
    let data = format!("/home/axe-{}", process::getuid());
    let mut online = network();
    let mut args = format!(
        "{BASE}/tree {data}/{package} {apk} {socket} {} {} {} +WIDE={}x{} {}{}{}{}{}{}{}",
        dpi::scale_size(w, scale),
        dpi::scale_size(h, scale),
        160 * scale / 100,
        dpi::scale_size(wide.0, scale),
        dpi::scale_size(wide.1, scale),
        system(online),
        if shared { " +OPEN=share" } else if !documents.is_empty() { " +OPEN=1" } else { "" },
        notice,
        if ARM64.load(Ordering::Relaxed) { " +ARM64=1" } else { "" },
        if crate::services::provides(package) { " +SHOW=1" } else { "" },
        if libaxe::messages() == Some(true) { " +MESSAGES=1" } else { "" },
        anyos_std::camera::available().map_or(String::new(), |m| format!(" +CAMERA={}x{}", m.width, m.height))
    );
    let texts = texts::Texts::new(&mut args);
    let _web = web::Service::start(&mut args, online, installed.as_ref());
    crate::own::prepare(package);
    let tid = process::lxe_spawn(&format!("{ROOTFS}{BASE}/enter"), &args);
    if tid == 0 || tid == u32::MAX {
        return Err(crate::apps::NO_RUNTIME.into());
    }
    ASKER.store(Box::into_raw(Box::new(format!("{title}\n{package}"))), Ordering::Release);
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
            notices: Notices::new(),
            package: String::from(package),
            changes: 0,
            requests: Vec::new(),
            running: Some(running),
            failure: String::new(),
            scale,
            frame: 0,
            first: 0,
            shown: false,
            pressed: false,
            typing: false,
            awake: awake::Awake::new(),
            closing: false,
            gone: false,
            texts,
            wishes: Vec::new(),
            folders: Folders::of(package),
        });
    }
    connect_window();
    ui::set_timer(awake::EVERY_MS, awake::tick);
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
        if status == process::STILL_RUNNING {
            // The app comes first. After that only its launcher can call, for the shared services.
            if let Some(stream) = listener.accept().ok().flatten() {
                if a.stream.is_none() {
                    a.stream = Some(stream);
                } else {
                    crate::services::answer(&stream, true);
                }
            }
        }
        let gone = a.gone || a.stream.is_some() && receive().map(|busy| if busy { last = sys::uptime_ms() }).is_none();
        listen();
        watch();
        look_around();
        flush();
        if !gone && !a.closing && a.stream.is_some() {
            if let Some(number) = a.notices.clicked() {
                ui::focus_by_tid(process::getpid());
                send(event::NOTICE, number as i32, 0, 0, 0);
            }
            if documents.is_empty() && !a.requests.is_empty() {
                // Checked by the start that asked for it.
                let request = a.requests.remove(0);
                if let Some(number) = notice_of(&request) {
                    send(event::NOTICE, number as i32, 0, 0, 0);
                    continue;
                }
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
    Err(if a.failure == message::NO_WEB_VIEW {
        "This app needs to show web pages. anyOS cannot do that in Android apps yet."
    } else {
        "The app ended because of an error."
    }.into())
}
