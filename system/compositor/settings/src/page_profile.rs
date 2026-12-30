//! User Profile settings page.
//!
//! The login picker and Settings share the user-scoped profiles/avatar key.

use libpixel::coverage;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use anyos_std::{env, fs, i18n, println, process, users};
use libanyui_client as ui;
use ui::Widget;

use crate::layout;

mod others;

pub fn read_avatar_path() -> Option<String> {
    let s = libconf_schema::profile("settings").read_string("avatar")?;
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

// ── Static state for the page (one preview canvas) ──────────────────────────

const PRESETS: [(&str, &str); 6] = [
    ("Fox", "/System/media/avatars/fox.png"),
    ("Owl", "/System/media/avatars/owl.png"),
    ("Cat", "/System/media/avatars/cat.png"),
    ("Frog", "/System/media/avatars/frog.png"),
    ("Penguin", "/System/media/avatars/penguin.png"),
    ("Panda", "/System/media/avatars/panda.png"),
];
static mut THUMBS: [Option<ui::Canvas>; 6] = [None; 6];
const THUMB: u32 = 56;
const AVATAR_SIZE: u32 = 96;
static mut AVATAR_CANVAS: Option<ui::Canvas> = None;
static mut CURRENT_USERNAME: Option<String> = None;
static mut CURRENT_DISPLAYNAME: Option<String> = None;

// ── Public entry point ──────────────────────────────────────────────────────

pub fn build(parent: &ui::ScrollView) -> u32 {
    let _ = libconf_schema::profile("settings").register();

    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());

    layout::build_page_header(
        &panel,
        i18n::t("Profile"),
        i18n::t("Avatar, account info and password"),
    );

    let (uid, username, displayname, home) = resolve_identity();
    unsafe {
        CURRENT_USERNAME = Some(username.clone());
        CURRENT_DISPLAYNAME = Some(displayname.clone());
    }

    build_avatar_card(&panel);
    build_info_card(&panel, uid, &username, &displayname, &home);
    if !process::is_directory_user(uid) {
        build_password_card(&panel);
    }
    others::build(&panel, uid);
    let card = layout::build_auto_card(&panel);
    let row = layout::build_setting_row(&card, i18n::either("Internet Accounts", "Internetaccounts"), true);
    let manage = ui::Button::new(i18n::either("Manage…", "Verwalten…"));
    manage.set_dock(ui::DOCK_RIGHT);
    manage.set_margin(8, 8, 0, 8);
    manage.set_size(130, 28);
    manage.on_click(|_| libaccounts::manage());
    row.add(&manage);
    layout::build_separator(&card);
    let row = layout::build_setting_row(&card, i18n::either("Directory accounts", "Domänenkonten"), false);
    let open = ui::Button::new("AD / LDAP…");
    open.set_dock(ui::DOCK_RIGHT);
    open.set_margin(8, 8, 0, 8);
    open.set_size(130, 28);
    open.on_click(|_| {
        let (program, args) = anyos_std::authorization::as_admin("/Applications/Settings.app/Settings", "settings --directory");
        let tid = process::spawn(&program, &args);
        if tid == 0 || tid == u32::MAX {
            let message = i18n::either("Could not open directory accounts.", "Domänenkonten konnten nicht geöffnet werden.");
            ui::MessageBox::show(ui::MessageBoxType::Alert, message, None);
        } else {
            process::detach(tid);
        }
    });
    row.add(&open);

    parent.add(&panel);
    panel.id()
}

// ── Avatar card ─────────────────────────────────────────────────────────────

fn build_avatar_card(panel: &ui::View) {
    let card = layout::build_auto_card(panel);

    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(552, 124);
    row.set_auto_size(true);
    row.set_margin(24, 12, 24, 12);

    // Avatar preview
    let canvas = ui::Canvas::new(AVATAR_SIZE, AVATAR_SIZE);
    canvas.set_position(0, 12);
    canvas.set_size(AVATAR_SIZE, AVATAR_SIZE);
    row.add(&canvas);
    unsafe {
        AVATAR_CANVAS = Some(canvas);
    }
    // Description
    let title = ui::Label::new(i18n::t("Avatar"));
    title.set_dock(ui::DOCK_TOP);
    title.set_margin(120, 12, 0, 2);
    title.set_size(300, 22);
    title.set_font_size(15);
    title.set_text_color(layout::text());
    row.add(&title);

    let hint = ui::Label::new(i18n::t("Shown when you sign in."));
    hint.set_dock(ui::DOCK_TOP);
    hint.set_margin(120, 0, 0, 14);
    hint.set_size(420, 20);
    hint.set_auto_size(true);
    hint.set_font_size(12);
    hint.set_text_color(layout::text_dim());
    row.add(&hint);

    // The buttons stand below each other when the window is narrow.
    let buttons = ui::FlowPanel::new();
    buttons.set_dock(ui::DOCK_TOP);
    buttons.set_margin(120, 0, 0, 0);
    buttons.set_size(420, 36);
    let choose = ui::Button::new(i18n::t("Choose Image..."));
    choose.set_size(150, 28);
    choose.set_margin(0, 0, 8, 8);
    choose.on_click(|_| pick_avatar());
    buttons.add(&choose);

    let reset = ui::Button::new(i18n::t("Reset"));
    reset.set_size(110, 28);
    reset.set_margin(0, 0, 0, 8);
    reset.on_click(|_| clear_avatar());
    buttons.add(&reset);
    row.add(&buttons);

    card.add(&row);

    let gallery = ui::View::new();
    gallery.set_dock(ui::DOCK_TOP);
    gallery.set_size(400, THUMB);
    gallery.set_margin(24, 0, 24, 18);
    for (i, &(label, path)) in PRESETS.iter().enumerate() {
        let thumb = ui::Canvas::new(THUMB, THUMB);
        thumb.set_position(i as i32 * 64, 0);
        thumb.set_tooltip(i18n::t(label));
        thumb.set_interactive(true);
        thumb.on_click(move |_| select_avatar(path));
        gallery.add(&thumb);
        unsafe {
            THUMBS[i] = Some(thumb);
        }
    }
    card.add(&gallery);
    refresh_avatar();
}

fn pick_avatar() {
    let path = match ui::FileDialog::open_file() {
        Some(p) => p,
        None => return,
    };
    if !is_supported_image(&path) {
        ui::MessageBox::show(
            ui::MessageBoxType::Alert,
            i18n::t("Please pick a PNG, JPEG or BMP image."),
            Some(i18n::t("OK")),
        );
        return;
    }
    select_avatar(&path);
}

fn select_avatar(path: &str) {
    if !path.is_empty() && load_image(path, AVATAR_SIZE).is_none() {
        ui::MessageBox::show(
            ui::MessageBoxType::Alert,
            i18n::t("The image could not be opened."),
            Some(i18n::t("OK")),
        );
        return;
    }
    if libconf_schema::profile("settings")
        .write_string("avatar", path)
        .is_err()
    {
        ui::MessageBox::show(
            ui::MessageBoxType::Alert,
            i18n::t("Could not save avatar setting."),
            Some(i18n::t("OK")),
        );
        return;
    }
    refresh_avatar();
}

fn clear_avatar() {
    select_avatar("");
}

fn is_supported_image(path: &str) -> bool {
    let lower: String = path.chars().map(|c| c.to_ascii_lowercase()).collect();
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".bmp")
}

// ── Info card ───────────────────────────────────────────────────────────────

fn build_info_card(panel: &ui::View, uid: u16, username: &str, displayname: &str, home: &str) {
    let card = layout::build_auto_card(panel);
    layout::build_info_row(&card, i18n::t("Display Name"), displayname, true);
    layout::build_separator(&card);
    layout::build_info_row(&card, i18n::t("Username"), username, false);
    layout::build_separator(&card);
    layout::build_info_row(&card, i18n::t("UID"), &format!("{}", uid), false);
    layout::build_separator(&card);
    layout::build_info_row(&card, i18n::t("Home"), home, false);
}

// ── Password card ───────────────────────────────────────────────────────────

fn build_password_card(panel: &ui::View) {
    let card = layout::build_auto_card(panel);
    let row = layout::build_setting_row(&card, i18n::t("Password"), true);
    let val = ui::Label::new("••••••••");
    val.set_position(196, 12);
    val.set_size(200, 20);
    val.set_text_color(layout::text_dim());
    val.set_font_size(13);
    row.add(&val);

    let btn = ui::Button::new(i18n::t("Change..."));
    btn.set_dock(ui::DOCK_RIGHT);
    btn.set_margin(8, 8, 0, 8);
    btn.set_size(110, 28);
    btn.on_click(|_| open_password_dialog(None));
    row.add(&btn);
}

/// For another account the rescue account needs no old password.
fn open_password_dialog(other: Option<others::Account>) {
    let title = match &other {
        Some(account) => i18n::tf("New password for {}", &[&account.shown]),
        None => i18n::t("Change Password").to_string(),
    };
    let shift = if other.is_some() { 58 } else { 0 };
    let win = ui::Window::new(&title, -1, -1, 380, 240 - shift as u32);

    let root = ui::View::new();
    root.set_dock(ui::DOCK_FILL);
    root.set_color(layout::bg());

    let pad: i32 = 20;
    let field_w: u32 = 340;
    let field_h: u32 = 28;
    let mut y: i32 = 16;

    let mk_label = |text: &str, top: i32| {
        let l = ui::Label::new(text);
        l.set_position(pad, top);
        l.set_size(field_w, 18);
        l.set_font_size(12);
        l.set_text_color(layout::text());
        l
    };

    let f_old = ui::TextField::new();
    f_old.set_password_mode(true);
    if other.is_none() {
        let l_old = mk_label(i18n::t("Current Password"), y);
        root.add(&l_old);
        y += 20;
        f_old.set_position(pad, y);
        f_old.set_size(field_w, field_h);
        y += field_h as i32 + 10;
    } else {
        f_old.set_visible(false);
    }
    root.add(&f_old);

    let l_new = mk_label(i18n::t("New Password"), y);
    root.add(&l_new);
    y += 20;
    let f_new = ui::TextField::new();
    f_new.set_password_mode(true);
    f_new.set_position(pad, y);
    f_new.set_size(field_w, field_h);
    root.add(&f_new);
    y += field_h as i32 + 10;

    let l_confirm = mk_label(i18n::t("Confirm New Password"), y);
    root.add(&l_confirm);
    y += 20;
    let f_confirm = ui::TextField::new();
    f_confirm.set_password_mode(true);
    f_confirm.set_position(pad, y);
    f_confirm.set_size(field_w, field_h);
    root.add(&f_confirm);

    let cancel = ui::Button::new(i18n::t("Cancel"));
    cancel.set_position(pad, 200 - shift);
    cancel.set_size(90, 28);
    let win_id_c = win.id();
    cancel.on_click(move |_| {
        ui::Control::from_id(win_id_c).remove();
    });
    root.add(&cancel);

    let ok = ui::Button::new(i18n::t("Change"));
    ok.set_position(380 - pad - 110, 200 - shift);
    ok.set_size(110, 28);
    let old_id = f_old.id();
    let new_id = f_new.id();
    let first = if other.is_some() { f_new } else { f_old };
    confirm_id_setup(&ok, old_id, new_id, f_confirm.id(), win.id(), other);
    root.add(&ok);

    win.add(&root);
    first.focus();
}

fn confirm_id_setup(ok: &ui::Button, old_id: u32, new_id: u32, confirm_id: u32, win_id: u32, other: Option<others::Account>) {
    ok.on_click(move |_| {
        let mut typed = [[0u8; 128]; 3];
        let ids = [old_id, new_id, confirm_id];
        let lens = [0, 1, 2].map(|i| (ui::Control::from_id(ids[i]).get_text(&mut typed[i]) as usize).min(128));
        let text = |i: usize| core::str::from_utf8(&typed[i][..lens[i]]).unwrap_or("");
        let result = change_password(text(0), text(1), text(2), other.as_ref());
        for byte in typed.as_flattened_mut() {
            unsafe { core::ptr::write_volatile(byte, 0) };
        }
        let (kind, message) = match result {
            Ok(()) => (ui::MessageBoxType::Info, "Password changed."),
            Err(why) => (ui::MessageBoxType::Alert, why),
        };
        ui::MessageBox::show(kind, i18n::t(message), Some(i18n::t("OK")));
        if result.is_ok() {
            ui::Control::from_id(win_id).remove();
        }
    });
}

fn change_password(old: &str, new: &str, again: &str, other: Option<&others::Account>) -> Result<(), &'static str> {
    if new.is_empty() {
        return Err("New password cannot be empty.");
    }
    if new != again {
        return Err("New password and confirmation do not match.");
    }
    // The kernel would cut it off without a word.
    if new.len() > 64 {
        return Err("The password is too long.");
    }
    // The same as for a new account
    if other.is_some() && new.chars().count() < 4 {
        return Err("The password has at least 4 characters.");
    }
    if other.is_some_and(|account| !others::same(account)) {
        return Err("Could not change password.");
    }
    let own = unsafe { CURRENT_USERNAME.clone() }.unwrap_or_default();
    match users::chpasswd(other.map_or(&own, |account| &account.name), old, new) {
        0 => {}
        users::NOT_SAVED => return Err("The new password could not be saved.\nYour current password still works."),
        _ if other.is_some() => return Err("Could not change password."),
        _ => return Err("Could not change password.\nCheck the current password and try again."),
    }
    // The hint belonged to the old password.
    match other {
        Some(account) => others::forget_hint(account),
        None => {
            let _ = libconf_schema::profile("settings").write_string("password_hint", "");
        }
    }
    Ok(())
}

// ── Avatar rendering ────────────────────────────────────────────────────────

const AVATAR_PALETTE: [u32; 8] = [
    0xFF4E79A7, 0xFFF28E2B, 0xFFE15759, 0xFF76B7B2, 0xFF59A14F, 0xFFB07AA1, 0xFF9C755F, 0xFF5470C6,
];

fn avatar_color(seed: &str) -> u32 {
    let mut h: u32 = 0x811C9DC5;
    for b in seed.bytes() {
        h = h.wrapping_mul(0x01000193) ^ b as u32;
    }
    AVATAR_PALETTE[(h as usize) % AVATAR_PALETTE.len()]
}

fn compute_initials(display: &str, fallback: &str) -> String {
    let src = if display.trim().is_empty() {
        fallback
    } else {
        display
    };
    let mut out = String::new();
    let mut prev_space = true;
    for c in src.chars() {
        if c.is_whitespace() {
            prev_space = true;
            continue;
        }
        if prev_space {
            for u in c.to_uppercase() {
                out.push(u);
            }
            if out.chars().count() >= 2 {
                break;
            }
            prev_space = false;
        }
    }
    if out.is_empty() {
        out.push('?');
    }
    out
}

fn refresh_avatar() {
    let Some(canvas) = (unsafe { AVATAR_CANVAS }) else {
        return;
    };
    let path = read_avatar_path();
    let scale = ui::theme::get_scale_factor();
    for (i, &(_, preset)) in PRESETS.iter().enumerate() {
        if let Some(thumb) = unsafe { THUMBS[i] } {
            render_portrait(
                &thumb,
                THUMB,
                scale,
                Some(preset),
                path.as_deref() == Some(preset),
            );
        }
    }
    render_portrait(&canvas, AVATAR_SIZE, scale, path.as_deref(), false);
}

fn render_portrait(
    canvas: &ui::Canvas,
    logical: u32,
    scale: u32,
    path: Option<&str>,
    selected: bool,
) {
    let size = ui::dpi::scale_size(logical, scale);
    let size = if canvas.set_pixel_size(size, size) {
        size
    } else {
        logical
    };
    let pad = if logical == THUMB {
        ui::dpi::scale_size(4, scale)
    } else {
        0
    };
    let d = size.saturating_sub(2 * pad);
    let ink = layout::accent();
    let username = unsafe { CURRENT_USERNAME.clone() }.unwrap_or_default();
    let image = path.and_then(|p| load_image(p, d));
    let color = avatar_color(&username);
    let mut buf = vec![0; (size * size) as usize];
    // Keep the outside transparent so the card's hover colour is visible.
    let masked = |c: u32, q: u32| (c & 0x00ff_ffff) | ((((c >> 24) * q + 32) / 64) << 24);
    let ring = ui::dpi::scale_size(2, scale);
    for y in 0..size {
        for x in 0..size {
            let px = &mut buf[(y * size + x) as usize];
            if selected {
                let outer = coverage::disc_samples(x as i32, y as i32, size as i32);
                let inner = if (ring..size - ring).contains(&x) && (ring..size - ring).contains(&y)
                {
                    coverage::disc_samples(
                        (x - ring) as i32,
                        (y - ring) as i32,
                        (size - 2 * ring) as i32,
                    )
                } else {
                    0
                };
                *px = masked(ink, outer - inner);
            }
            if (pad..size - pad).contains(&x) && (pad..size - pad).contains(&y) {
                let q = coverage::disc_samples((x - pad) as i32, (y - pad) as i32, d as i32);
                let c = image
                    .as_ref()
                    .map_or(color, |im| im[((y - pad) * d + x - pad) as usize]);
                if q != 0 {
                    *px = masked(c, q);
                }
            }
        }
    }
    canvas.copy_pixels_from(&buf);
    if image.is_none() {
        let display = unsafe { CURRENT_DISPLAYNAME.clone() }.unwrap_or_default();
        let initials = compute_initials(&display, &username);
        let font = (size * 5 / 12) as u16;
        let (w, h) = ui::measure_text(&initials, 1, font);
        canvas.draw_text(
            (size.saturating_sub(w) / 2) as i32,
            (size.saturating_sub(h) / 2) as i32,
            0xffffffff,
            1,
            font,
            &initials,
        );
    }
}

fn load_image(path: &str, size: u32) -> Option<Vec<u32>> {
    let mut st = [0; 7];
    if fs::stat(path, &mut st) == u32::MAX || st[1] > 16 * 1024 * 1024 {
        return None;
    }
    let data = fs::read_to_vec(path).ok()?;
    let info = libimage_client::probe(&data)?;
    let (w, h) = (info.width, info.height);
    if w == 0
        || h == 0
        || w.checked_mul(h)? > 16 * 1024 * 1024
        || info.scratch_needed > 64 * 1024 * 1024
    {
        return None;
    }
    let mut pixels = vec![0u32; (w * h) as usize];
    let mut scratch = vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(&data, &mut pixels, &mut scratch).ok()?;
    let side = w.min(h);
    let offset = ((h - side) / 2) * w + (w - side) / 2;
    for y in 0..side {
        let start = (offset + y * w) as usize;
        pixels.copy_within(start..start + side as usize, (y * side) as usize);
    }
    let mut scaled = vec![0u32; (size * size) as usize];
    libimage_client::scale_image(
        &pixels[..(side * side) as usize],
        side,
        side,
        &mut scaled,
        size,
        size,
        libimage_client::MODE_SCALE,
    )
    .then_some(scaled)
}

// ── User identity resolution (uid, username, displayname, home) ─────────────

fn resolve_identity() -> (u16, String, String, String) {
    let uid = process::getuid();

    let mut name_buf = [0u8; 64];
    let nlen = process::getusername(uid, &mut name_buf);
    let username = if nlen != u32::MAX && nlen > 0 {
        core::str::from_utf8(&name_buf[..nlen as usize])
            .unwrap_or("root")
            .to_string()
    } else {
        String::from("root")
    };

    // Look up the fullname via listusers().
    let mut displayname = username.clone();
    let mut ubuf = [0u8; 1024];
    let n = users::listusers(&mut ubuf);
    if n > 0 {
        if let Ok(s) = core::str::from_utf8(&ubuf[..n as usize]) {
            for line in s.split('\n') {
                let mut parts = line.splitn(3, ':');
                let _uid_str = parts.next().unwrap_or("");
                let name = parts.next().unwrap_or("");
                let full = parts.next().unwrap_or("");
                if name == username && !full.is_empty() {
                    displayname = full.to_string();
                    break;
                }
            }
        }
    }

    let mut home_buf = [0u8; 256];
    let hlen = env::get("HOME", &mut home_buf);
    let home = if hlen != u32::MAX && hlen > 0 {
        core::str::from_utf8(&home_buf[..hlen as usize])
            .unwrap_or("/tmp")
            .to_string()
    } else {
        format!("/Users/{}", username)
    };

    (uid, username, displayname, home)
}
