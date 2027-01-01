//! notifyd — Notification daemon for anyOS.
//!
//! Each banner has its own transparent, non-activating compositor layer.
//! The layer moves during animation. Only a content or theme change
//! requires rendering the text again.

#![no_std]
#![no_main]

use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::println;

use libanyui_client::{self as anyui, dpi};

anyos_std::entry!(main);

mod framebuffer;
use libpixel::panel;
mod program;
mod render;
mod drivers;
mod settings;
mod usb;

use framebuffer::Framebuffer;
use render::{BANNER_H, BANNER_W, MARGIN_RIGHT, MARGIN_TOP, MAX_VISIBLE, STACK_GAP};

// ── Notification History Persistence ──────────────────────────────────────

const MAX_HISTORY: usize = 200;

/// Only the account itself can read it, see `private_temp`.
fn history_file() -> Option<String> {
    Some(anyos_std::format!("{}/notifications.json", anyos_std::user_dirs::private_temp()?))
}

/// Append a notification to the persistent JSON history file.
fn persist_notification(title: &str, msg: &str, sender_tid: u32) {
    let mut entries = load_history();
    let time_str = now_string();

    let mut obj = anyos_std::json::Value::new_object();
    obj.set("title", title.into());
    obj.set("message", msg.into());
    obj.set("time", time_str.as_str().into());
    obj.set("sender", (sender_tid as i64).into());

    entries.insert(0, obj);

    while entries.len() > MAX_HISTORY {
        entries.pop();
    }

    let mut root = anyos_std::json::Value::new_object();
    let mut arr = anyos_std::json::Value::new_array();
    for e in entries {
        arr.push(e);
    }
    root.set("notifications", arr);
    let json = root.to_json_string_pretty();
    if let Some(file) = history_file() {
        let _ = anyos_std::fs::write_bytes(&file, json.as_bytes());
    }
}

fn load_history() -> Vec<anyos_std::json::Value> {
    let Some(file) = history_file() else { return Vec::new() };
    let fd = anyos_std::fs::open(&file, 0);
    if fd == u32::MAX {
        return Vec::new();
    }
    let mut content = Vec::new();
    let mut buf = [0u8; 512];
    loop {
        let n = anyos_std::fs::read(fd, &mut buf);
        if n == 0 || n == u32::MAX {
            break;
        }
        content.extend_from_slice(&buf[..n as usize]);
    }
    anyos_std::fs::close(fd);

    let text = match core::str::from_utf8(&content) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let json = match anyos_std::json::Value::parse(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };

    let mut result = Vec::new();
    if let Some(arr) = json["notifications"].as_array() {
        for item in arr {
            result.push(item.clone());
        }
    }
    result
}

fn now_string() -> String {
    let mut buf = [0u8; 8];
    anyos_std::timezone::local_time(&mut buf);
    let year = buf[0] as u16 | ((buf[1] as u16) << 8);
    let month = buf[2];
    let day = buf[3];
    let hour = buf[4];
    let min = buf[5];
    let sec = buf[6];
    anyos_std::format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        year,
        month,
        day,
        hour,
        min,
        sec
    )
}

// ── IPC Constants ───────────────────────────────────────────────────────────

/// CMD_SHOW_NOTIFICATION from compositor IPC protocol.
const CMD_SHOW_NOTIFICATION: u32 = 0x1020;
/// CMD_DISMISS_NOTIFICATION from compositor IPC protocol.
const CMD_DISMISS_NOTIFICATION: u32 = 0x1021;
const EVT_NOTIFICATION_CLICK: u32 = 0x3010;

// ── Timer Constants ─────────────────────────────────────────────────────────

/// Fast timer for animations (~60 Hz).
const TIMER_FAST_MS: u32 = 16;
/// Idle timer for polling (5 Hz).
const TIMER_IDLE_MS: u32 = 200;

// ── Animation Constants ─────────────────────────────────────────────────────

/// Duration of slide-in animation (milliseconds).
const SLIDE_IN_MS: u32 = 250;
/// Duration of slide-out animation (milliseconds).
const SLIDE_OUT_MS: u32 = 200;
/// Default auto-dismiss timeout (milliseconds).
const DEFAULT_TIMEOUT_MS: u32 = 5000;

// ── Window Size ─────────────────────────────────────────────────────────────

/// Window creation packs unsigned coordinates. Subsequent move_to uses
/// signed coordinates and can park the banner above the desktop.
const PARK: i32 = 10_000;
/// Gap between menubar bottom and first notification.
const MENUBAR_GAP: i32 = 4;

// ── Notification Data ───────────────────────────────────────────────────────

/// A queued notification with its display state.
pub struct Notification {
    /// Unique notification ID.
    pub id: u32,
    /// Title text (max 64 bytes).
    pub title: [u8; 64],
    pub title_len: usize,
    /// Message text (max 128 bytes).
    pub msg: [u8; 128],
    pub msg_len: usize,
    /// Optional 16×16 ARGB icon.
    pub icon: Option<[u32; 256]>,
    /// Icon of the sending program or of the device, used if none was sent.
    pub program: Option<Vec<u32>>,
    /// Auto-dismiss timeout in ticks (from sys::uptime).
    pub dismiss_at: u32,
    /// Current X offset in the canvas (animated, 0 = fully visible, BANNER_W = off-screen right).
    pub x_offset: i32,
    /// Target X offset (0 when visible, BANNER_W when sliding out).
    pub target_x: i32,

    /// Animation start time (uptime ticks).
    pub anim_start: u32,
    /// Animation start X position.
    pub anim_start_x: i32,
    /// Animation duration in milliseconds.
    pub anim_duration_ms: u32,
    /// Whether this notification is currently visible.
    pub visible: bool,
    /// Whether this notification is sliding out (being dismissed).
    pub dismissing: bool,
    /// TID of the sender app.
    pub sender_tid: u32,
    /// What the sender calls it. 0 if it does not want to know about a click.
    pub number: u32,
}

struct Banner {
    win: anyui::Window,
    canvas: anyui::Canvas,
    position: Option<(i32, i32, u32)>,
    rendered: Option<(u32, bool, bool, u32)>,
}

impl Banner {
    fn new(slot: usize) -> Self {
        let flags = anyui::WIN_FLAG_BORDERLESS
            | anyui::WIN_FLAG_NOT_RESIZABLE
            | anyui::WIN_FLAG_ALWAYS_ON_TOP
            | anyui::WIN_FLAG_ALPHA_HIT_TEST
            | anyui::WIN_FLAG_NO_ACTIVATE
            | anyui::WIN_FLAG_NO_FOCUS_ON_CLICK;
        let win = anyui::Window::new_with_flags("notifyd", PARK, PARK, BANNER_W, BANNER_H, flags);
        win.set_color(0);
        win.move_to(-PARK, -PARK);
        let canvas = anyui::Canvas::new(BANNER_W, BANNER_H);
        canvas.set_dock(anyui::DOCK_FILL);
        canvas.set_interactive(true);
        canvas.clear(0);
        win.add(&canvas);
        canvas.on_mouse_down(move |x, y, _| {
            let id = app()
                .notifications
                .get(slot)
                .filter(|n| !n.dismissing)
                .map(|n| (n.id, n.number, n.sender_tid));
            if let Some((id, number, sender)) = id {
                if number != 0 && !render::on_close(x, y) {
                    anyos_std::ipc::evt_chan_emit(app().comp_chan, &[EVT_NOTIFICATION_CLICK, number, sender, 0, 0]);
                }
                dismiss_notification(id);
            }
        });
        Self {
            win,
            canvas,
            position: None,
            rendered: None,
        }
    }

    fn hide(&mut self) {
        if self.position.take().is_some() {
            self.win.move_to(-PARK, -PARK);
            self.rendered = None;
        }
    }
}

struct NotifyApp {
    banners: Vec<Banner>,
    fb: Framebuffer,
    notifications: Vec<Notification>,
    icons: program::Icons,
    next_id: u32,
    /// Compositor event channel and subscription.
    comp_chan: u32,
    comp_sub: u32,
    dismiss_sub: u32,
}

anyos_std::global_app_state!(NotifyApp);

// ── Entry Point ─────────────────────────────────────────────────────────────

fn main() {
    println!("notifyd: starting...");

    if !anyui::init() {
        println!("notifyd: FAILED to init anyui");
        return;
    }

    let (screen_width, screen_height) = anyui::screen_size();
    if screen_width == 0 || screen_height == 0 {
        println!("notifyd: FAILED — screen size is zero");
        return;
    }

    let mut banners = Vec::with_capacity(MAX_VISIBLE);
    banners.push(Banner::new(0));

    // Subscribe to compositor channel to receive CMD_SHOW_NOTIFICATION events
    let comp_chan = anyos_std::ipc::evt_chan_create("compositor");
    let comp_sub = anyos_std::ipc::evt_chan_subscribe(comp_chan, CMD_SHOW_NOTIFICATION);
    let dismiss_sub = anyos_std::ipc::evt_chan_subscribe(comp_chan, CMD_DISMISS_NOTIFICATION);

    let fb = Framebuffer::new(BANNER_W, BANNER_H);

    unsafe {
        APP = Some(NotifyApp {
            banners,
            fb,
            notifications: Vec::with_capacity(8),
            icons: program::Icons::default(),
            next_id: 1,
            comp_chan,
            comp_sub,
            dismiss_sub,
        });
    }

    println!("notifyd: ready (screen {}x{})", screen_width, screen_height);
    // Wait on the notification subscription itself. The UI loop only
    // receives window replies and cannot wake on another app's request.
    anyos_std::i18n::init();
    let mut usb = usb::Monitor::default();
    let mut drivers = drivers::Watch::new();
    let mut notices: Vec<_> = settings::restored().into_iter().chain(settings::old_kernel()).collect();
    let mut last_scan = None;
    let mut revision = None;
    let interval = anyos_std::sys::tick_hz().max(1);
    let started = anyos_std::sys::uptime();
    let language = anyos_std::i18n::Changes::subscribe();
    loop {
        language.apply();
        let now = anyos_std::sys::uptime();
        if last_scan.map_or(true, |last| now.wrapping_sub(last) >= interval) {
            last_scan = Some(now);
            let de = anyos_std::i18n::lang().starts_with("de");
            // Let the desktop appear first after a login.
            let ready = now.wrapping_sub(started) >= 4 * interval;
            let installed = ready.then(|| drivers.poll()).unwrap_or_default();
            let notices = if ready { core::mem::take(&mut notices) } else { Vec::new() };
            let messages = installed.into_iter().map(|(head, text)| (drivers::duration(head), program::device(drivers::picture(head)), head, text))
                .chain(notices.into_iter().map(|(app, head, text)| (20_000, program::app(app), head, text)));
            for (duration, icon, head, text) in messages {
                let head = anyos_std::i18n::t(head);
                let (mut title, mut msg) = ([0; 64], [0; 128]);
                title[..head.len()].copy_from_slice(head.as_bytes());
                let mut n = text.len().min(msg.len());
                while !text.is_char_boundary(n) {
                    n -= 1;
                }
                msg[..n].copy_from_slice(&text.as_bytes()[..n]);
                let own = anyos_std::process::getpid();
                enqueue(own, 0, duration, title, head.len(), msg, n, None, icon);
            }
            // On older kernels poll the small inventory directly. Otherwise
            // read it only after a change and once more to settle the group.
            let seq = anyos_std::sys::sysinfo(20, &mut []);
            if seq == u32::MAX || revision != Some(seq) || usb.pending() {
                revision = Some(seq);
                let mut rows = [0; 64 * 32];
                let count = anyos_std::sys::sysinfo(13, &mut rows) as usize;
                let de = anyos_std::i18n::lang().starts_with("de");
                let text = if count == 64 && seq != u32::MAX {
                    let mut large = alloc::vec![0; 256 * 32];
                    let count = anyos_std::sys::sysinfo(13, &mut large) as usize;
                    usb.sample(&large, count, de)
                } else {
                    usb.sample(&rows, count, de)
                };
                if let Some(text) = text {
                    let text = anyos_std::i18n::t(text);
                    let mut title = [0; 64];
                    title[..text.len()].copy_from_slice(text.as_bytes());
                    enqueue(anyos_std::process::getpid(), 0, 4000, title, text.len(), [0; 128], 0, None, program::device(usb.icon));
                }
            }
        }
        tick();
        if !anyui::run_once() {
            break;
        }
        let wait = if app().notifications.is_empty() {
            TIMER_IDLE_MS
        } else {
            TIMER_FAST_MS
        };
        anyos_std::ipc::evt_chan_wait(comp_chan, comp_sub, wait);
    }
}

// ── Tick (Timer Callback) ───────────────────────────────────────────────────

fn tick() {
    let now = anyos_std::sys::uptime();
    let hz = anyos_std::sys::tick_hz().max(1);

    // Poll events
    poll_compositor_channel();

    // Update slide animations (horizontal)
    update_animations(now, hz);

    // Auto-dismiss expired notifications
    check_timeouts(now);

    // Remove fully dismissed notifications
    let a = app();
    a.notifications.retain(|n| n.visible || !n.dismissing);

    // A departing card keeps its slot until the animation completes.
    // No single transparent parent can cover the gaps between cards.
    if a.notifications.is_empty() {
        for banner in &mut a.banners {
            banner.hide();
        }
    } else {
        let (x, y, w, _) = anyui::work_area();
        let scale = anyui::theme::get_scale_factor();
        let light = anyui::theme::is_light();
        let glass = anyui::theme::glassy_active();
        while a.banners.len() < a.notifications.len().min(MAX_VISIBLE) {
            a.banners.push(Banner::new(a.banners.len()));
        }
        for (i, banner) in a.banners.iter_mut().enumerate() {
            let Some(n) = a.notifications.get(i) else {
                banner.hide();
                continue;
            };
            let key = (n.id, light, glass, scale);
            if banner.rendered != Some(key) {
                let mut side = (dpi::scale_size(BANNER_W, scale), dpi::scale_size(BANNER_H, scale));
                let mut drawn = scale;
                if !banner.canvas.set_pixel_size(side.0, side.1) {
                    (side, drawn) = ((BANNER_W, BANNER_H), 100);
                }
                a.fb.reset(side.0, side.1);
                render::render_banner(&mut a.fb, n, light, glass, drawn);
                banner.canvas.copy_pixels_from(&a.fb.pixels);
                anyui::set_blur_behind(&banner.win, if glass { 0 } else { 14 });
                anyui::set_glass(&banner.win, 0, 0, BANNER_W, BANNER_H, render::BANNER_RADIUS);
                banner.rendered = Some(key);
            }
            let wx = (x + w.saturating_sub(BANNER_W + MARGIN_RIGHT)) as i32 + n.x_offset;
            let wy = (y + MARGIN_TOP + i as u32 * (BANNER_H + STACK_GAP)) as i32 + MENUBAR_GAP;
            if banner.position != Some((wx, wy, scale)) {
                banner.win.move_to(wx, wy);
                banner.position = Some((wx, wy, scale));
            }
        }
    }
}

fn poll_compositor_channel() {
    let (chan, sub, dismiss) = (app().comp_chan, app().comp_sub, app().dismiss_sub);
    let mut buf = [0; 5];
    while anyos_std::ipc::evt_chan_poll(chan, sub, &mut buf) {
        handle_show_notification(buf[1], buf[2], buf[3], buf[4]);
    }
    while anyos_std::ipc::evt_chan_poll(chan, dismiss, &mut buf) {
        dismiss_notification(buf[1]);
    }
}

// ── Notification Handling ───────────────────────────────────────────────────

/// Process a CMD_SHOW_NOTIFICATION event: map SHM, parse data, create notification.
fn handle_show_notification(sender_tid: u32, shm_id: u32, timeout_ms: u32, reply: u32) {
    if shm_id == 0 {
        return;
    }

    let shm_addr = anyos_std::ipc::shm_map_transfer(shm_id, sender_tid, 4096);
    if shm_addr == 0 {
        return;
    }

    // Parse SHM layout: [title_len:u16, msg_len:u16, has_icon:u8, number:3, title..., msg..., icon...]
    let data = unsafe { core::slice::from_raw_parts(shm_addr as *const u8, 4096) };

    let title_len = (data[0] as u16 | ((data[1] as u16) << 8)).min(64) as usize;
    let msg_len = (data[2] as u16 | ((data[3] as u16) << 8)).min(128) as usize;
    let has_icon = data[4] != 0;
    let number = u32::from_le_bytes([data[5], data[6], data[7], 0]);

    let title_start = 8;
    let title_end = title_start + title_len;
    let msg_start = title_end;
    let msg_end = msg_start + msg_len;

    // Copy data into notification struct before unmapping
    let mut title = [0u8; 64];
    let mut tlen = title_len;
    if tlen > 0 && title_end <= 4096 {
        title[..tlen].copy_from_slice(&data[title_start..title_start + tlen]);
    }

    let mut msg = [0u8; 128];
    let mut mlen = msg_len;
    if mlen > 0 && msg_end <= 4096 {
        msg[..mlen].copy_from_slice(&data[msg_start..msg_start + mlen]);
    }

    let icon = if has_icon {
        let icon_start = (msg_end + 3) & !3;
        if icon_start + 1024 <= 4096 {
            let icon_slice = unsafe {
                core::slice::from_raw_parts((shm_addr as usize + icon_start) as *const u32, 256)
            };
            let mut icon_buf = [0u32; 256];
            icon_buf.copy_from_slice(icon_slice);
            Some(icon_buf)
        } else {
            None
        }
    } else {
        None
    };

    // Unmap SHM immediately — we copied everything we need
    anyos_std::ipc::shm_unmap(shm_id);
    if reply != 0 {
        anyos_std::ipc::evt_chan_emit(reply, &[0x2008, sender_tid, shm_id, 0, 0]);
    }

    // Older senders truncate to the wire byte limit even mid-codepoint.
    if let Err(e) = core::str::from_utf8(&title[..tlen]) {
        tlen = e.valid_up_to();
    }
    if let Err(e) = core::str::from_utf8(&msg[..mlen]) {
        mlen = e.valid_up_to();
    }
    if tlen == 0 {
        return;
    }

    let program = if icon.is_none() { app().icons.of(sender_tid) } else { None };
    enqueue(sender_tid, number, timeout_ms, title, tlen, msg, mlen, icon, program);
}

fn enqueue(sender_tid: u32, number: u32, timeout_ms: u32, title: [u8; 64], tlen: usize,
           msg: [u8; 128], mlen: usize, icon: Option<[u32; 256]>, program: Option<Vec<u32>>) {
    let a = app();
    let id = a.next_id;
    a.next_id = a.next_id.wrapping_add(1);

    let now = anyos_std::sys::uptime();
    let hz = anyos_std::sys::tick_hz().max(1);
    let timeout = if timeout_ms == 0 {
        DEFAULT_TIMEOUT_MS
    } else {
        timeout_ms
    };
    let timeout_ticks = ((timeout as u64 * hz as u64 / 1000).clamp(1, i32::MAX as u64)) as u32;

    if a.notifications.len() == MAX_VISIBLE {
        a.notifications.remove(0);
    }

    a.notifications.push(Notification {
        id,
        title,
        title_len: tlen,
        msg,
        msg_len: mlen,
        icon,
        program,
        dismiss_at: now.wrapping_add(timeout_ticks),
        x_offset: (BANNER_W + MARGIN_RIGHT) as i32, // start off-screen right
        target_x: 0,                                // slide to visible position
        anim_start: now,
        anim_start_x: (BANNER_W + MARGIN_RIGHT) as i32,
        anim_duration_ms: SLIDE_IN_MS,
        visible: true,
        dismissing: false,
        sender_tid,
        number,
    });

    // Persist to history file
    let title_str = core::str::from_utf8(&title[..tlen]).unwrap_or("");
    let msg_str = core::str::from_utf8(&msg[..mlen]).unwrap_or("");
    persist_notification(title_str, msg_str, sender_tid);

    println!("notifyd: show notification #{} from tid={}", id, sender_tid);
}

/// Start dismissing a notification by ID (slide out to the right).
fn dismiss_notification(notif_id: u32) {
    let a = app();
    let now = anyos_std::sys::uptime();

    if let Some(notif) = a
        .notifications
        .iter_mut()
        .find(|n| n.id == notif_id && n.visible)
    {
        notif.dismissing = true;
        notif.anim_start = now;
        notif.anim_start_x = notif.x_offset;
        notif.target_x = (BANNER_W + MARGIN_RIGHT) as i32; // slide out to the right
        notif.anim_duration_ms = SLIDE_OUT_MS;
    }
}

// ── Animation ───────────────────────────────────────────────────────────────

/// Update horizontal slide animations for all active notifications.
fn update_animations(now: u32, hz: u32) {
    let a = app();

    for notif in a.notifications.iter_mut() {
        if !notif.visible {
            continue;
        }
        if notif.x_offset == notif.target_x && !notif.dismissing {
            continue;
        }

        let elapsed_ticks = now.wrapping_sub(notif.anim_start);
        let elapsed_ms = elapsed_ticks * 1000 / hz;

        if elapsed_ms >= notif.anim_duration_ms {
            notif.x_offset = notif.target_x;
            if notif.dismissing {
                notif.visible = false;
            }
        } else {
            let t = (elapsed_ms * 1000 / notif.anim_duration_ms) as i32;

            // EaseOut for slide-in, EaseIn for slide-out
            let eased = if notif.dismissing {
                // EaseIn: t^2
                t * t / 1000
            } else {
                // EaseOut: t * (2 - t)
                t * (2000 - t) / 1000
            };

            let diff = notif.target_x - notif.anim_start_x;
            notif.x_offset = notif.anim_start_x + diff * eased / 1000;
        }
    }
}

/// Check for expired notifications and start dismissing them.
fn check_timeouts(now: u32) {
    let a = app();

    let mut to_dismiss = [0u32; 8];
    let mut count = 0;

    for notif in a.notifications.iter() {
        if notif.visible && !notif.dismissing && now.wrapping_sub(notif.dismiss_at) < 0x8000_0000 {
            if count < 8 {
                to_dismiss[count] = notif.id;
                count += 1;
            }
        }
    }

    for i in 0..count {
        dismiss_notification(to_dismiss[i]);
    }
}
