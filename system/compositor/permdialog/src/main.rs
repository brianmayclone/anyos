#![no_std]
#![no_main]

anyos_std::entry!(main);

use alloc::boxed::Box;
use anyos_std::ipc;
use anyos_std::permissions;
use anyos_std::process;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use libanyui_client as ui;
use ui::Widget;

mod perms;
mod render;

use perms::{parse_hex, PERM_GROUPS};
use render::*;

/// Named pipe used as a singleton lock.
const LOCK_PIPE: &str = "_permdialog_lock";
/// How long the question takes no answer after it appeared.
const UNANSWERED_MS: u32 = 500;
static ANSWERS: AtomicBool = AtomicBool::new(false);

fn main() {
    anyos_std::println!("[permdialog] start");

    // ── Singleton check: only one PermissionDialog at a time ──
    let existing = ipc::pipe_open(LOCK_PIPE);
    if existing != 0 {
        process::exit(1);
    }
    let lock_pipe = ipc::pipe_create(LOCK_PIPE);
    if lock_pipe == 0 || lock_pipe == u32::MAX {
        process::exit(1);
    }

    // ── Parse args: "app_id\x1Fapp_name\x1Fcaps_hex\x1Fbundle_path" ──
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args_len = process::getargs(&mut args_buf);
    let args_str = if args_len > 0 {
        core::str::from_utf8(&args_buf[..args_len]).unwrap_or("")
    } else {
        ""
    };

    anyos_std::println!("[permdialog] args_len={}, args='{}'", args_len, args_str);

    if args_str.is_empty() {
        anyos_std::println!("[permdialog] empty args, exiting");
        cleanup(lock_pipe, 1);
    }

    let (app_id, app_name, declared_caps, earlier, bundle) = match parse_args(args_str) {
        Some(parsed) => parsed,
        None => cleanup(lock_pipe, 1),
    };

    // ── Determine which permission groups the app actually requests ──
    let mut active_groups = [0usize; PERM_GROUPS.len()];
    let mut num_active = 0usize;
    for (i, group) in PERM_GROUPS.iter().enumerate() {
        if declared_caps & group.mask != 0 {
            active_groups[num_active] = i;
            num_active += 1;
        }
    }

    anyos_std::println!(
        "[permdialog] app_id='{}' app_name='{}' caps=0x{:x} num_active={}",
        app_id,
        app_name,
        declared_caps,
        num_active
    );

    if num_active == 0 {
        permissions::perm_decide(app_id, 0, declared_caps, 0);
        cleanup(lock_pipe, 0);
    }

    // ── Initialize libanyui ──
    anyos_std::println!("[permdialog] init libanyui");
    if !ui::init() {
        anyos_std::println!("[permdialog] libanyui init failed");
        cleanup(lock_pipe, 1);
    }
    anyos_std::i18n::init();

    let t = anyos_std::i18n::t;
    let tc = ui::theme::colors();
    let list_h = num_active as u32 * ROW_H;
    let title = anyos_std::i18n::tf("Allow access for {}?", &[&t(app_name)]);
    // A long name continues on a second line and moves the rest down.
    let extra = if ui::measure_text(&title, 1, 17).0 > CARD_W { 22 } else { 0 };
    let wide = |text: &str| ui::measure_text(text, 0, 12).0;
    let origin = origin(bundle, anyos_std::user_dirs::home().as_deref(), CARD_W - 8, wide);
    let origin_h = origin.as_ref().map_or(0, |text| if text.contains('\n') { 40 } else { 24 });
    let header_h = HEADER_H + extra + origin_h;
    let content_h = header_h + list_h;
    // On a small screen the list scrolls and the buttons stay in sight.
    let dialog_h = (content_h + FOOTER_H).min(ui::work_area().3).max(FOOTER_H + ROW_H);
    let scrolls = dialog_h < content_h + FOOTER_H;
    let flags = ui::WIN_FLAG_BORDERLESS
        | ui::WIN_FLAG_NOT_RESIZABLE
        | ui::WIN_FLAG_ALWAYS_ON_TOP
        | ui::WIN_FLAG_SKIP_TASKBAR
        | ui::WIN_FLAG_SHADOW;
    let win = ui::Window::new_with_flags(t("Permissions"), -1, -1, DIALOG_W, dialog_h, flags);

    anyos_std::println!("[permdialog] dialog win={}", win.id());
    if win.id() == u32::MAX {
        cleanup(lock_pipe, 1);
    }
    win.set_color(tc.window_bg);

    // ── Buttons below, everything else above ──
    let footer = ui::View::new();
    footer.set_dock(ui::DOCK_BOTTOM);
    footer.set_size(DIALOG_W, FOOTER_H);
    footer.set_color(tc.window_bg);
    win.add(&footer);
    let scroll = ui::ScrollView::new();
    scroll.set_dock(ui::DOCK_FILL);
    scroll.set_color(tc.window_bg);
    win.add(&scroll);
    let page = ui::View::new();
    page.set_dock(ui::DOCK_TOP);
    page.set_size(DIALOG_W, content_h);
    page.set_color(tc.window_bg);
    scroll.add(&page);
    if scrolls {
        let edge = ui::Divider::new();
        edge.set_size(DIALOG_W, 1);
        footer.add(&edge);
    }

    // ── Icon and name of the app ──
    let icon = ui::ImageView::new(ICON, ICON);
    icon.set_position((DIALOG_W - ICON) as i32 / 2, 26);
    let pixels = ui::dpi::scale_size(ICON, ui::theme::get_scale_factor());
    let image = ui::Icon::load_scaled(&icon_path(bundle), pixels)
        .or_else(|| ui::Icon::load_scaled(DEFAULT_ICON, pixels));
    if let Some(image) = image {
        icon.set_pixels(&image.pixels, image.width, image.height);
    }
    page.add(&icon);

    let note = t("You can change this later in Settings.");
    for (text, y, h, size, bold, color) in [
        (title.as_str(), 102, 24 + extra, 17, true, tc.text),
        (note, 130 + extra as i32, 24, 12, false, tc.text_secondary),
    ] {
        let label = ui::Label::new(text);
        label.set_position(PAD, y);
        label.set_size(CARD_W, h);
        label.set_font_size(size);
        if bold {
            label.set_font(1);
        }
        label.set_text_color(color);
        label.set_text_align(ui::TEXT_ALIGN_CENTER);
        page.add(&label);
    }

    if let Some(origin) = &origin {
        let label = ui::Label::new(origin);
        label.set_position(PAD, 154 + extra as i32);
        label.set_size(CARD_W, origin_h - 4);
        label.set_font_size(12);
        label.set_text_color(tc.text);
        label.set_text_align(ui::TEXT_ALIGN_CENTER);
        page.add(&label);
    }

    // ── One switch per group. What is new is on, the rest as decided before ──
    // Without a record of the question, a missing right may have been refused.
    let on = |mask: u32| match earlier {
        Some((granted, asked)) => (granted | !asked.unwrap_or(u32::MAX)) & mask != 0,
        None => true,
    };
    let card = ui::Card::new();
    card.set_position(PAD, header_h as i32);
    card.set_size(CARD_W, list_h);
    page.add(&card);
    let mut switch_ids = [0u32; PERM_GROUPS.len()];
    for i in 0..num_active {
        let group = &PERM_GROUPS[active_groups[i]];
        let y = i as i32 * ROW_H as i32;
        for (text, dy, size, color) in [
            (group.name, 8, 13, tc.text),
            (group.desc, 27, 11, tc.text_secondary),
        ] {
            let label = ui::Label::new(t(text));
            label.set_position(16, y + dy);
            label.set_size(CARD_W - 84, 18);
            label.set_font_size(size);
            label.set_text_color(color);
            card.add(&label);
        }
        let switch = ui::Toggle::new(on(group.mask & declared_caps));
        switch.set_position(CARD_W as i32 - 56, y + 13);
        switch.set_size(40, 24);
        switch_ids[i] = switch.id();
        card.add(&switch);
        if i + 1 < num_active {
            let rule = ui::Divider::new();
            rule.set_position(16, y + ROW_H as i32 - 1);
            rule.set_size(CARD_W - 32, 1);
            card.add(&rule);
        }
    }

    // ── "Don't Allow" and "Allow" share the width ──
    let button_w = (CARD_W - GAP) / 2;
    let button_y = (FOOTER_H - BTN_H) as i32 - PAD;
    let button = |text, x| {
        let button = ui::Button::new(t(text));
        button.set_position(x, button_y);
        button.set_size(button_w, BTN_H);
        footer.add(&button);
        button
    };
    let deny = button("Don't Allow", PAD);
    let allow = button("Allow", PAD + (button_w + GAP) as i32);
    ui::form::primary(&deny);

    // ── Callbacks ──

    // Leak app_id into a 'static str so it can be captured by the Allow closure.
    // Safe: permdialog is a short-lived process; the allocation lives until process exit.
    let app_id_bytes: &'static [u8] = Box::leak(app_id.as_bytes().to_vec().into_boxed_slice());
    let app_id_static: &'static str = core::str::from_utf8(app_id_bytes).unwrap_or("");

    // Somebody may be typing when the question appears. What they did not mean
    // for it is no answer.
    let early = || !ANSWERS.load(Relaxed);

    // Deny — close lock and exit with code 1
    deny.on_click(move |_| {
        if early() {
            return;
        }
        ipc::pipe_close(lock_pipe);
        process::exit(1);
    });

    // Allow — collect checked permissions, store, exit with 0 (or 2 on store failure)
    let active_groups_snap = active_groups;
    let switch_ids_snap = switch_ids;
    allow.on_click(move |_| {
        if early() {
            return;
        }
        let mut granted: u32 = 0;
        for i in 0..num_active {
            if ui::Control::from_id(switch_ids_snap[i]).get_state() != 0 {
                granted |= PERM_GROUPS[active_groups_snap[i]].mask;
            }
        }
        ipc::pipe_close(lock_pipe);
        if permissions::perm_decide(app_id_static, granted, declared_caps, 0) {
            process::exit(0);
        } else {
            process::exit(2);
        }
    });

    // Escape key — treated as deny
    win.on_key_down(move |ke| {
        if ke.keycode == ui::KEY_ESCAPE && !early() {
            ipc::pipe_close(lock_pipe);
            process::exit(1);
        }
    });

    // Enter refuses: a right is only given on purpose. An early Tab does not
    // count either.
    deny.focus();
    ui::set_timer(UNANSWERED_MS, move || {
        if !ANSWERS.swap(true, Relaxed) {
            deny.focus();
        }
    });

    anyos_std::println!("[permdialog] entering event loop");
    ui::run();

    // Unreachable: without a close button run() only exits via process::exit() in a callback
    cleanup(lock_pipe, 1);
}

/// Parse `"\x1F"`-delimited args into `(app_id, app_name, declared_caps,
/// earlier decision, bundle_path)`.
fn parse_args(args_str: &str) -> Option<(&str, &str, u32, Option<(u32, Option<u32>)>, &str)> {
    let mut offsets: [(usize, usize); 4] = [(0, 0); 4];
    let mut part_count = 0usize;
    let mut start = 0usize;
    let bytes = args_str.as_bytes();

    for i in 0..bytes.len() {
        if bytes[i] == 0x1F && part_count < 4 {
            offsets[part_count] = (start, i);
            part_count += 1;
            start = i + 1;
        }
    }
    if part_count < 4 && start <= bytes.len() {
        offsets[part_count] = (start, bytes.len());
        part_count += 1;
    }

    if part_count < 3 {
        return None;
    }

    let app_id = &args_str[offsets[0].0..offsets[0].1];
    let app_name = &args_str[offsets[1].0..offsets[1].1];
    let caps_hex = &args_str[offsets[2].0..offsets[2].1];
    let mut caps = caps_hex.split(',').map(parse_hex);
    let declared_caps = caps.next()?;
    let earlier = caps.next().map(|granted| (granted, caps.next()));

    let bundle = &args_str[offsets[3].0..offsets[3].1];

    Some((app_id, app_name, declared_caps, earlier, bundle))
}
